//! Rate limits and sign-in pauses: per client network and per account; the
//! client address from `TRUSTED_PROXIES` only.

use std::time::Duration;

use axum::{
    Router,
    http::{Method, StatusCode},
};
use kalibri::{auth::throttle, web::router};
use sqlx::PgPool;
use time::OffsetDateTime;

use crate::common::{
    Hashing, PASSWORD, Reply, audit_actions, auth_app, auth_app_with, auth_state, burst, count,
    create_user, get_as, login_call, request, try_login,
};

// ----------------------------------------------------------- request limits

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn sign_in_is_limited_to_ten_per_minute_per_ip_and_released_after(pool: PgPool) {
    let (state, clock) = auth_state(pool.clone(), &[], Hashing::Cheap);
    let app = router(state);
    let calls = (0..13)
        .map(|n| login_call(&format!("user{n}"), "x", "203.0.113.5"))
        .collect();
    let replies = burst(&app, calls).await;
    assert_eq!(count(&replies, StatusCode::UNAUTHORIZED), 10);
    assert_eq!(count(&replies, StatusCode::TOO_MANY_REQUESTS), 3);
    // Audited, but at most once a minute per network.
    let actions = audit_actions(&pool).await;
    assert_eq!(
        actions.iter().filter(|a| *a == "auth_rate_limited").count(),
        1
    );
    let limited = replies
        .iter()
        .find(|r| r.status == StatusCode::TOO_MANY_REQUESTS)
        .unwrap();
    assert_eq!(limited.code(), "too_many_requests");
    // The limiters' clock stands still: the next request is due in 6 seconds.
    assert_eq!(limited.retry_after(), 6);
    // Another client is not affected.
    try_login(&app, "user12", "x", "203.0.113.6")
        .await
        .assert(StatusCode::UNAUTHORIZED);
    // Released: one more after 6 seconds, not before.
    clock.advance(Duration::from_millis(5_999));
    try_login(&app, "user13", "x", "203.0.113.5")
        .await
        .assert(StatusCode::TOO_MANY_REQUESTS);
    clock.advance(Duration::from_millis(1));
    try_login(&app, "user13", "x", "203.0.113.5")
        .await
        .assert(StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn ipv6_clients_are_limited_per_64(pool: PgPool) {
    let app = auth_app(pool);
    // Eleven addresses of one /64 count as one client.
    let calls = (0..11)
        .map(|n| {
            login_call(
                &format!("nobody{n}"),
                "x",
                &format!("2001:db8:7:7::{:x}", n + 1),
            )
        })
        .collect();
    let replies = burst(&app, calls).await;
    assert_eq!(count(&replies, StatusCode::TOO_MANY_REQUESTS), 1);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_spoofed_forwarded_for_header_does_not_escape_the_limit(pool: PgPool) {
    // No trusted proxies: X-Forwarded-For is ignored, whatever it says.
    let app = auth_app(pool);
    let calls = (0..11)
        .map(|n| {
            login_call(&format!("nobody{n}"), "x", "203.0.113.9")
                .header("x-forwarded-for", &format!("198.51.100.{n}"))
        })
        .collect();
    let replies = burst(&app, calls).await;
    assert_eq!(count(&replies, StatusCode::TOO_MANY_REQUESTS), 1);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn behind_a_trusted_proxy_the_forwarded_client_counts(pool: PgPool) {
    let app = auth_app_with(pool.clone(), &[("TRUSTED_PROXIES", "203.0.113.0/24")]);
    // Ten clients behind the proxy, one request each, plus eleven from one client
    // (whose fake left-most entry is ignored: the proxy appended the real one).
    let mut calls: Vec<_> = (0..10)
        .map(|n| {
            login_call(&format!("a{n}"), "x", "203.0.113.1")
                .header("x-forwarded-for", &format!("198.51.100.{}", 10 + n))
        })
        .collect();
    calls.extend((0..11).map(|n| {
        login_call(&format!("b{n}"), "x", "203.0.113.1")
            .header("x-forwarded-for", &format!("192.0.2.{n}, 198.51.100.1"))
    }));
    let replies = burst(&app, calls).await;
    assert_eq!(count(&replies[..10], StatusCode::UNAUTHORIZED), 10);
    assert_eq!(count(&replies[10..], StatusCode::UNAUTHORIZED), 10);
    assert_eq!(count(&replies[10..], StatusCode::TOO_MANY_REQUESTS), 1);
    // The audit log has the client's address, not the proxy's.
    let proxy_seen: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE ip <<= '203.0.113.0/24'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(proxy_seen, 0);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn sign_in_is_limited_per_ipv6_48_and_overall(pool: PgPool) {
    let app = auth_app(pool.clone());
    // 31 networks (/64) of one /48: 30 per minute.
    let calls = (0..31)
        .map(|n| {
            login_call(
                &format!("nobody{n}"),
                "x",
                &format!("2001:db8:5:{:x}::1", n + 1),
            )
        })
        .collect();
    let replies = burst(&app, calls).await;
    assert_eq!(count(&replies, StatusCode::TOO_MANY_REQUESTS), 1);

    // 60 per minute overall, from 61 networks.
    let app = auth_app(pool);
    let calls = (0..61)
        .map(|n| {
            login_call(
                &format!("other{n}"),
                "x",
                &format!("198.51.{}.{}", n / 200, n % 200 + 1),
            )
        })
        .collect();
    let replies = burst(&app, calls).await;
    assert_eq!(count(&replies, StatusCode::TOO_MANY_REQUESTS), 1);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn everything_else_is_limited_to_300_per_minute(pool: PgPool) {
    let (state, clock) = auth_state(pool, &[], Hashing::Cheap);
    let app = router(state);
    let health = || request(Method::GET, "/api/v1/health").ip("203.0.113.40");
    let replies = burst(&app, (0..301).map(|_| health()).collect()).await;
    assert_eq!(count(&replies, StatusCode::OK), 300);
    let limited = replies
        .iter()
        .find(|r| r.status == StatusCode::TOO_MANY_REQUESTS)
        .unwrap();
    assert_eq!(limited.code(), "too_many_requests");
    assert_eq!(limited.retry_after(), 1);
    // Another client is not affected.
    request(Method::GET, "/api/v1/health")
        .ip("203.0.113.41")
        .send(&app)
        .await
        .assert(StatusCode::OK);
    // The budget refills at 300 per minute: one request after 200 ms, not before.
    clock.advance(Duration::from_millis(199));
    health()
        .send(&app)
        .await
        .assert(StatusCode::TOO_MANY_REQUESTS);
    clock.advance(Duration::from_millis(1));
    health().send(&app).await.assert(StatusCode::OK);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn random_cookies_do_not_buy_a_fresh_request_budget(pool: PgPool) {
    let app = auth_app(pool);
    // A different made-up session token on every request: still one client.
    let calls = (0..320)
        .map(|n| get_as("/api/v1/health", &format!("{n:0>43}")).ip("203.0.113.42"))
        .collect();
    let replies = burst(&app, calls).await;
    assert_eq!(count(&replies, StatusCode::OK), 300);
    assert_eq!(count(&replies, StatusCode::TOO_MANY_REQUESTS), 20);
}

// ------------------------------------------------------------------- pauses

/// Moves recorded failures into the past.
async fn age_failures(pool: &PgPool, by: &str) {
    sqlx::query("UPDATE login_failures SET at = at - $1::text::interval")
        .bind(by)
        .execute(pool)
        .await
        .unwrap();
}

/// When the newest failure was recorded, by the database's clock (the one the
/// pauses are computed with).
async fn last_failure(pool: &PgPool) -> OffsetDateTime {
    sqlx::query_scalar("SELECT max(at) FROM login_failures")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Checks the `Retry-After` of a pause of `minutes` that began with the failure
/// at `started` (read with [`last_failure`] before the refused request): between
/// what is left of it now and the whole pause, both by the database's clock.
async fn assert_pause_left(pool: &PgPool, reply: &Reply, started: OffsetDateTime, minutes: i64) {
    reply.assert(StatusCode::TOO_MANY_REQUESTS);
    let now: OffsetDateTime = sqlx::query_scalar("SELECT now()")
        .fetch_one(pool)
        .await
        .unwrap();
    let pause = time::Duration::minutes(minutes);
    let whole = u64::try_from(pause.whole_seconds()).unwrap();
    let least = throttle::retry_after(started + pause, now);
    let got = reply.retry_after();
    assert!(
        (least..=whole).contains(&got),
        "Retry-After {got}, expected {least}..={whole} for a pause of {minutes} min"
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn five_failures_pause_the_account_for_that_ip_only(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let app = auth_app(pool.clone());
    for _ in 0..5 {
        try_login(&app, "alice", "wrong password!", "203.0.113.20")
            .await
            .assert(StatusCode::UNAUTHORIZED);
    }
    // Paused even with the right password.
    let started = last_failure(&pool).await;
    let reply = try_login(&app, "alice", PASSWORD, "203.0.113.20").await;
    assert_pause_left(&pool, &reply, started, 1).await;
    assert_eq!(reply.code(), "too_many_requests");
    // The owner, elsewhere, can still sign in.
    try_login(&app, "alice", PASSWORD, "203.0.113.21")
        .await
        .assert(StatusCode::OK);

    let actions = audit_actions(&pool).await;
    assert_eq!(actions.iter().filter(|a| *a == "login_failed").count(), 5);
    assert_eq!(actions.iter().filter(|a| *a == "login_paused").count(), 1);
    assert_eq!(
        actions
            .iter()
            .filter(|a| *a == "auth_refused_paused")
            .count(),
        1
    );
    assert!(actions.contains(&"login_succeeded".to_owned()));
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_pause_doubles_up_to_fifteen_minutes_and_releases(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    // A fresh app (as after a restart) for every attempt: the per-IP request limit
    // (10 per minute, in memory) must not get in the way; the pauses live in the
    // database and survive.
    let attempt = |password: &'static str| {
        let app: Router = auth_app(pool.clone());
        async move { try_login(&app, "alice", password, "203.0.113.77").await }
    };
    for _ in 0..5 {
        attempt("wrong password!")
            .await
            .assert(StatusCode::UNAUTHORIZED);
    }
    for expected_minutes in [1, 2, 4, 8, 15, 15] {
        let started = last_failure(&pool).await;
        let reply = attempt("wrong password!").await;
        assert_pause_left(&pool, &reply, started, expected_minutes).await;
        // Wait the pause out (in the database), then fail once more.
        age_failures(&pool, &format!("{expected_minutes} minutes")).await;
        attempt("wrong password!")
            .await
            .assert(StatusCode::UNAUTHORIZED);
    }
    // A pause never stops a correct sign-in for good, and a success resets the count.
    age_failures(&pool, "15 minutes").await;
    attempt(PASSWORD).await.assert(StatusCode::OK);
    attempt("wrong password!")
        .await
        .assert(StatusCode::UNAUTHORIZED);
    attempt(PASSWORD).await.assert(StatusCode::OK);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn twenty_failures_in_an_hour_pause_the_account_everywhere(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let app = auth_app(pool.clone());
    // Four IPs, five failures each (each IP then has its own pause, too).
    for ip in 1..=4 {
        for _ in 0..5 {
            try_login(&app, "alice", "wrong password!", &format!("203.0.113.{ip}"))
                .await
                .assert(StatusCode::UNAUTHORIZED);
        }
    }
    let started = last_failure(&pool).await;
    let reply = try_login(&app, "alice", PASSWORD, "203.0.113.50").await;
    assert_pause_left(&pool, &reply, started, 15).await;
    let paused: serde_json::Value = sqlx::query_scalar(
        "SELECT details FROM audit_log WHERE action = 'login_paused' ORDER BY at DESC, id DESC
         LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(paused["scope"], "account");

    // The pause ends; a correct sign-in works again.
    age_failures(&pool, "15 minutes").await;
    try_login(&app, "alice", PASSWORD, "203.0.113.50")
        .await
        .assert(StatusCode::OK);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn unknown_usernames_are_paused_like_real_ones(pool: PgPool) {
    // Otherwise the pause would tell an attacker which accounts exist.
    create_user(&pool, "alice", PASSWORD).await;
    let app = auth_app(pool);
    let mut answers = Vec::new();
    for (username, ip) in [("alice", "203.0.113.30"), ("nobody", "203.0.113.31")] {
        let mut statuses = Vec::new();
        for _ in 0..6 {
            let reply = try_login(&app, username, "wrong password!", ip).await;
            statuses.push((reply.status, reply.code().to_owned()));
        }
        answers.push(statuses);
    }
    assert_eq!(answers[0], answers[1]);
    assert_eq!(answers[0][5].0, StatusCode::TOO_MANY_REQUESTS);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn an_attacker_cannot_lock_the_owner_out_of_a_known_network(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    create_user(&pool, "mallory", PASSWORD).await;
    let app = auth_app(pool.clone());
    // The owner has signed in from home before; mallory from her own network.
    try_login(&app, "alice", PASSWORD, "198.51.100.7")
        .await
        .assert(StatusCode::OK);
    try_login(&app, "mallory", PASSWORD, "203.0.113.1")
        .await
        .assert(StatusCode::OK);
    // Twenty failures from four networks (one of them mallory's): the account-wide pause.
    for ip in 1..=4 {
        for _ in 0..5 {
            try_login(&app, "alice", "wrong password!", &format!("203.0.113.{ip}"))
                .await
                .assert(StatusCode::UNAUTHORIZED);
        }
    }
    // A network without a sign-in of alice is paused (a network known for
    // another account does not count) ...
    try_login(&app, "alice", PASSWORD, "203.0.113.50")
        .await
        .assert(StatusCode::TOO_MANY_REQUESTS);
    // ... the owner at home is not.
    try_login(&app, "alice", PASSWORD, "198.51.100.7")
        .await
        .assert(StatusCode::OK);
    // The per-network pause still applies to a known network.
    for _ in 0..5 {
        try_login(&app, "alice", "wrong password!", "198.51.100.7")
            .await
            .assert(StatusCode::UNAUTHORIZED);
    }
    try_login(&app, "alice", PASSWORD, "198.51.100.7")
        .await
        .assert(StatusCode::TOO_MANY_REQUESTS);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn concurrent_wrong_passwords_are_all_counted(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let app = auth_app(pool.clone());
    // Ten at once from one network: the attempts are reserved one after the
    // other, so exactly five get a password check and the rest wait out the pause.
    let calls = (0..10)
        .map(|_| login_call("alice", "wrong password!", "203.0.113.60"))
        .collect();
    let replies = burst(&app, calls).await;
    assert_eq!(count(&replies, StatusCode::UNAUTHORIZED), 5);
    assert_eq!(count(&replies, StatusCode::TOO_MANY_REQUESTS), 5);
    let actions = audit_actions(&pool).await;
    assert_eq!(actions.iter().filter(|a| *a == "login_failed").count(), 5);
    // Five refusals during the pause, audited once (at most once a minute).
    assert_eq!(
        actions
            .iter()
            .filter(|a| *a == "auth_refused_paused")
            .count(),
        1
    );
}
