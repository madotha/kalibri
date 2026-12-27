//! Password sign-in: cookie, hash, enumeration-safe answers, CSRF, audit and logs.

use std::time::{Duration, Instant};

use axum::http::{Method, StatusCode, header};
use kalibri::web::router;
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::PgPool;

use crate::common::{
    CLIENT, COOKIE, CapturedLog, Hashing, PASSWORD, PUBLIC_URL, audit_actions, auth_app,
    auth_app_with, auth_state, create_user, create_user_with, credentials, get_as, login,
    login_call, me, request, try_login,
};

// ---------------------------------------------------------------- the answer

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn sign_in_sets_a_host_only_secure_strict_session_cookie(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let app = auth_app(pool.clone());
    let reply = try_login(&app, "alice", PASSWORD, CLIENT).await;
    reply.assert(StatusCode::OK);
    assert_eq!(reply.json["username"], "alice");
    assert_eq!(reply.json["must_change_password"], false);
    assert!(reply.json.get("password_hash").is_none());
    assert_eq!(reply.headers[header::CACHE_CONTROL], "no-store");

    let set = reply.set_cookie().unwrap();
    let token = reply.token().unwrap();
    assert_eq!(token.len(), 43, "32 random bytes, base64url");
    // 30 days: the absolute lifetime of a session.
    assert_eq!(
        set,
        format!("{COOKIE}={token}; Path=/; Max-Age=2592000; HttpOnly; SameSite=Strict; Secure")
    );
    me(&app, &token).await.assert(StatusCode::OK);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_plain_http_localhost_instance_uses_a_cookie_without_secure(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let app = auth_app_with(pool, &[("PUBLIC_URL", "http://localhost:8080")]);
    let reply = request(Method::POST, "/api/v1/auth/login")
        .json(&credentials("alice", PASSWORD))
        .send(&app)
        .await;
    reply.assert(StatusCode::OK);
    let set = reply.headers[header::SET_COOKIE].to_str().unwrap();
    assert!(set.starts_with("kalibri_session="), "{set}");
    assert!(
        set.ends_with("; Path=/; Max-Age=2592000; HttpOnly; SameSite=Strict"),
        "{set}"
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_database_holds_only_the_hash_of_the_token(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let app = auth_app(pool.clone());
    let token = login(&app, "alice", PASSWORD).await;
    let stored: Vec<Vec<u8>> = sqlx::query_scalar("SELECT token_hash FROM sessions")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(stored, [Sha256::digest(token.as_bytes()).to_vec()]);
    let dump: String = sqlx::query_scalar("SELECT string_agg(s::text, ' ') FROM sessions s")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!dump.contains(&token));
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn usernames_are_case_insensitive_at_sign_in(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let app = auth_app(pool);
    login(&app, " aLICE ", PASSWORD).await;
}

// ------------------------------------------------- the hash (real parameters)

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_hash_with_other_parameters_is_redone_with_gefuels_parameters(pool: PgPool) {
    use argon2::{Algorithm, Argon2, Params, PasswordHasher, Version};
    let old = Argon2::new(
        Algorithm::Argon2id,
        Version::V0x13,
        Params::new(19 * 1024, 2, 1, None).unwrap(),
    )
    .hash_password(PASSWORD.as_bytes())
    .unwrap()
    .to_string();
    let id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO users (username, display_name, password_hash) VALUES ('old', 'Old', $1)
         RETURNING id",
    )
    .bind(&old)
    .fetch_one(&pool)
    .await
    .unwrap();
    // The production hasher: Argon2id, 64 MiB, 3 passes, 1 lane.
    let app = router(auth_state(pool.clone(), &[], Hashing::Real).0);
    login(&app, "old", PASSWORD).await;
    let hash: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(
        hash.starts_with("$argon2id$v=19$m=65536,t=3,p=1$"),
        "{hash}"
    );
    // 16-byte salt (22 base64 characters), 32-byte output (43).
    let parts: Vec<&str> = hash.split('$').collect();
    assert_eq!((parts[4].len(), parts[5].len()), (22, 43));
    login(&app, "old", PASSWORD).await;
}

// -------------------------------------------------- enumeration-safe answers

async fn disabled_and_sso_users(pool: &PgPool, hashing: Hashing) {
    let disabled = create_user_with(pool, "dora", PASSWORD, hashing).await;
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1")
        .bind(disabled)
        .execute(pool)
        .await
        .unwrap();
    // Single sign-on only: no password at all.
    sqlx::query("INSERT INTO users (username, display_name) VALUES ('sso', 'SSO')")
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn unknown_user_and_wrong_password_get_the_same_answer(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    disabled_and_sso_users(&pool, Hashing::Cheap).await;
    let app = auth_app(pool.clone());

    let cases = [
        ("alice", "wrong password!"),
        ("nobody", "wrong password!"),
        ("dora", PASSWORD),
        ("sso", PASSWORD),
        ("not a username!", PASSWORD),
        ("", ""),
    ];
    let mut answers = Vec::new();
    for (index, (username, password)) in cases.iter().enumerate() {
        let ip = format!("192.0.2.{}", 100 + index);
        let reply = try_login(&app, username, password, &ip).await;
        let mut headers: Vec<_> = reply
            .headers
            .iter()
            .filter(|(name, _)| *name != "x-request-id")
            .map(|(name, value)| format!("{name}: {}", value.to_str().unwrap()))
            .collect();
        headers.sort();
        answers.push((reply.status, reply.body.clone(), headers));
    }
    for (index, answer) in answers.iter().enumerate().skip(1) {
        assert_eq!(answer, &answers[0], "{:?}", cases[index]);
    }
    assert_eq!(answers[0].0, StatusCode::UNAUTHORIZED);
    let body: serde_json::Value = serde_json::from_slice(&answers[0].1).unwrap();
    assert_eq!(body["code"], "invalid_credentials");
    assert!(
        !answers[0].2.iter().any(|h| h.starts_with("set-cookie")),
        "no cookie for a failed sign-in"
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn every_refused_sign_in_runs_exactly_one_hash(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    disabled_and_sso_users(&pool, Hashing::Cheap).await;
    let (state, _clock) = auth_state(pool.clone(), &[], Hashing::Cheap);
    let app = router(state.clone());
    // The dummy hash is made on first use (at startup in the real server).
    try_login(&app, "warm-up", "x", "198.51.100.1").await;

    let cases = [
        ("alice", "wrong password!"),
        ("nobody", "wrong password!"),
        ("dora", PASSWORD),
        ("sso", PASSWORD),
    ];
    for (index, (username, password)) in cases.iter().enumerate() {
        let ip = format!("198.51.100.{}", 10 + index);
        let runs = state.auth.hasher.argon2_runs();
        try_login(&app, username, password, &ip)
            .await
            .assert(StatusCode::UNAUTHORIZED);
        // An unknown or SSO-only user is checked against the dummy hash: one
        // Argon2id verification for every case, no more, no less.
        assert_eq!(
            state.auth.hasher.argon2_runs() - runs,
            1,
            "{username}: Argon2id verifications"
        );
    }
}

/// The clock's view of the test above, with real hashes. Slow and wall-clock
/// based, so it runs in the full check only.
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
#[ignore = "real Argon2 wall-clock timing: runs in ./dev ci --full"]
async fn unknown_disabled_and_sso_users_take_as_long_as_wrong_passwords(pool: PgPool) {
    // Real parameters: the point is the time a real hash takes.
    create_user_with(&pool, "alice", PASSWORD, Hashing::Real).await;
    disabled_and_sso_users(&pool, Hashing::Real).await;
    let (state, _clock) = auth_state(pool.clone(), &[], Hashing::Real);
    let app = router(state.clone());
    // The dummy hash is made on first use (at startup in the real server).
    try_login(&app, "warm-up", "x", "198.51.100.1").await;

    let cases = [
        ("alice", "wrong password!"),
        ("nobody", "wrong password!"),
        ("dora", PASSWORD),
        ("sso", PASSWORD),
    ];
    let mut took = [Duration::MAX; 4];
    for round in 0..3 {
        for (index, (username, password)) in cases.iter().enumerate() {
            let ip = format!("198.51.100.{}", 10 + round * 10 + index);
            let started = Instant::now();
            try_login(&app, username, password, &ip)
                .await
                .assert(StatusCode::UNAUTHORIZED);
            took[index] = took[index].min(started.elapsed());
        }
    }
    // Without the dummy hash an unknown or SSO-only user would answer in a few milliseconds instead of a hash's tens to hundreds.
    // The fastest of three rounds per case (load only ever slows a request down)
    // and a wide margin, so a busy machine cannot make this fail.
    let wrong = took[0];
    for (index, other) in took.iter().enumerate().skip(1) {
        let case = cases[index].0;
        assert!(*other * 10 > wrong, "{case}: {other:?} vs wrong {wrong:?}");
    }
}

// ---------------------------------------------------------------------- CSRF

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn cross_site_requests_with_the_cookie_are_refused(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let app = auth_app(pool.clone());
    let token = login(&app, "alice", PASSWORD).await;
    let attempts = [
        vec![("sec-fetch-site", "cross-site")],
        vec![("sec-fetch-site", "same-site")],
        vec![("sec-fetch-site", "none")],
        vec![("origin", "https://evil.example")],
        vec![("origin", "null")],
        vec![("origin", "http://kalibri.example.org")],
        // An old browser that sends neither header.
        vec![],
    ];
    for headers in attempts {
        let mut call = request(Method::POST, "/api/v1/auth/logout")
            .token(&token)
            .no_fetch_metadata();
        for (name, value) in &headers {
            call = call.header(name, value);
        }
        let reply = call.send(&app).await;
        reply.assert(StatusCode::FORBIDDEN);
        assert_eq!(reply.code(), "cross_site", "{headers:?}");
    }
    me(&app, &token).await.assert(StatusCode::OK);
    // The same origin, told by Origin alone, is accepted.
    request(Method::POST, "/api/v1/auth/logout")
        .token(&token)
        .no_fetch_metadata()
        .header("origin", PUBLIC_URL)
        .send(&app)
        .await
        .assert(StatusCode::NO_CONTENT);
    me(&app, &token).await.assert(StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_cross_site_sign_in_is_refused(pool: PgPool) {
    // Login CSRF: signing the victim in to the attacker's account.
    create_user(&pool, "mallory", PASSWORD).await;
    let app = auth_app(pool.clone());
    let reply = login_call("mallory", PASSWORD, CLIENT)
        .no_fetch_metadata()
        .header("sec-fetch-site", "cross-site")
        .send(&app)
        .await;
    reply.assert(StatusCode::FORBIDDEN);
    assert!(reply.set_cookie().is_none());
    // Accepted from the app's own origin.
    login_call("mallory", PASSWORD, CLIENT)
        .no_fetch_metadata()
        .header("origin", PUBLIC_URL)
        .send(&app)
        .await
        .assert(StatusCode::OK);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_origin_is_compared_parsed_not_as_text(pool: PgPool) {
    let app = auth_app_with(pool, &[("PUBLIC_URL", "HTTPS://Kalibri.Example.ORG:443/")]);
    // A browser without Fetch Metadata sends the normal form as Origin.
    for (origin, status) in [
        ("https://kalibri.example.org", StatusCode::UNAUTHORIZED),
        ("https://kalibri.example.org:8443", StatusCode::FORBIDDEN),
        ("http://kalibri.example.org", StatusCode::FORBIDDEN),
    ] {
        login_call("nobody", "x", CLIENT)
            .no_fetch_metadata()
            .header("origin", origin)
            .send(&app)
            .await
            .assert(status);
    }
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn bodies_must_be_json(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let app = auth_app(pool);
    let form = "username=alice&password=correct+horse+battery"; // repo-check: allow (test fixture)
    for content_type in [
        Some("application/x-www-form-urlencoded"),
        Some("text/plain"),
        Some("multipart/form-data; boundary=x"),
        None,
    ] {
        let reply = request(Method::POST, "/api/v1/auth/login")
            .raw_body(content_type, form)
            .header("content-length", &form.len().to_string())
            .send(&app)
            .await;
        reply.assert(StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert_eq!(reply.code(), "unsupported_media_type");
    }
    // JSON smuggled in as text/plain (a "simple" cross-site request) is refused too.
    let json = credentials("alice", PASSWORD).to_string();
    request(Method::POST, "/api/v1/auth/login")
        .raw_body(Some("text/plain"), &json)
        .send(&app)
        .await
        .assert(StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn no_cors_headers_are_ever_sent(pool: PgPool) {
    let app = auth_app(pool);
    let reply = request(Method::OPTIONS, "/api/v1/auth/login")
        .no_fetch_metadata()
        .header("origin", "https://evil.example")
        .header("access-control-request-method", "POST")
        .header("access-control-request-headers", "content-type")
        .send(&app)
        .await;
    assert!(reply.status.is_client_error());
    assert!(
        !reply
            .headers
            .keys()
            .any(|name| name.as_str().starts_with("access-control-"))
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn bad_bodies_get_codes_but_no_parser_messages(pool: PgPool) {
    let app = auth_app(pool);
    let reply = request(Method::POST, "/api/v1/auth/login")
        .raw_body(Some("application/json"), "{\"username\": \"<script>")
        .send(&app)
        .await;
    reply.assert(StatusCode::BAD_REQUEST);
    assert_eq!(reply.code(), "malformed_body");
    assert!(!reply.json.to_string().contains("script"));

    let reply = request(Method::POST, "/api/v1/auth/login")
        .json(&json!({"username": "a", "password": "b", "is_admin": true}))
        .send(&app)
        .await;
    reply.assert(StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        reply.json["errors"],
        json!([{"field": "body", "code": "invalid"}])
    );
    assert!(!reply.json.to_string().contains("is_admin"));

    // Bodies above 64 KiB are refused before they are read.
    let big = "x".repeat(70 * 1024);
    request(Method::POST, "/api/v1/auth/login")
        .json(&credentials("alice", &big))
        .send(&app)
        .await
        .assert(StatusCode::PAYLOAD_TOO_LARGE);
}

// -------------------------------------------------------- audit log and logs

/// Action, actor, address, target.
type AuditRow = (String, Option<uuid::Uuid>, Option<String>, Option<String>);

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn sign_in_sign_out_and_failures_are_audited_with_the_client_address(pool: PgPool) {
    let alice = create_user(&pool, "alice", PASSWORD).await;
    let app = auth_app(pool.clone());
    try_login(&app, "alice", "wrong password!", "203.0.113.7")
        .await
        .assert(StatusCode::UNAUTHORIZED);
    try_login(&app, "nobody", "wrong password!", "2001:db8:1:2::7")
        .await
        .assert(StatusCode::UNAUTHORIZED);
    let token = try_login(&app, "alice", PASSWORD, "198.51.100.7")
        .await
        .token()
        .unwrap();
    request(Method::POST, "/api/v1/auth/logout")
        .ip("198.51.100.7")
        .token(&token)
        .send(&app)
        .await
        .assert(StatusCode::NO_CONTENT);

    let rows: Vec<AuditRow> =
        sqlx::query_as("SELECT action, user_id, host(ip), target FROM audit_log ORDER BY at, id")
            .fetch_all(&pool)
            .await
            .unwrap();
    let session: uuid::Uuid = sqlx::query_scalar(
        "SELECT (regexp_replace(target, '^session:', ''))::uuid FROM audit_log
         WHERE action = 'login_succeeded'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let target = Some(format!("session:{session}"));
    assert_eq!(
        rows,
        [
            (
                "login_failed".into(),
                Some(alice),
                Some("203.0.113.7".into()),
                None
            ),
            (
                "login_failed".into(),
                None,
                Some("2001:db8:1:2::7".into()),
                None
            ),
            (
                "login_succeeded".into(),
                Some(alice),
                Some("198.51.100.7".into()),
                target.clone()
            ),
            (
                "logout".into(),
                Some(alice),
                Some("198.51.100.7".into()),
                target
            ),
        ]
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn audit_addresses_are_shortened_after_thirty_days(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let app = auth_app(pool.clone());
    try_login(&app, "alice", "wrong password!", "203.0.113.7").await;
    try_login(&app, "alice", "wrong password!", "2001:db8:1:2::7").await;
    try_login(&app, "alice", "wrong password!", "198.51.100.9").await;
    sqlx::query(
        "UPDATE audit_log SET at = at - interval '30 days 1 second'
         WHERE ip <> '198.51.100.9'::inet",
    )
    .execute(&pool)
    .await
    .unwrap();
    // The next entry shortens what has crossed the line.
    try_login(&app, "alice", "wrong password!", "198.51.100.10").await;
    let ips: Vec<String> = sqlx::query_scalar("SELECT abbrev(ip) FROM audit_log ORDER BY at, id")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(
        ips,
        [
            "203.0.113.0/24",
            "2001:db8:1::/48",
            "198.51.100.9",
            "198.51.100.10"
        ]
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn no_password_or_token_reaches_the_log_the_audit_log_or_an_answer(pool: PgPool) {
    let log = CapturedLog::start();
    create_user(&pool, "alice", PASSWORD).await;
    let app = auth_app(pool.clone());
    let wrong = "my secret guess";
    let typed_name = "typed-a-password-here";
    let mut bodies = Vec::new();
    bodies.push(try_login(&app, "alice", wrong, CLIENT).await.body);
    bodies.push(try_login(&app, typed_name, "x", CLIENT).await.body);
    let reply = try_login(&app, "alice", PASSWORD, CLIENT).await;
    let token = reply.token().unwrap();
    bodies.push(reply.body);
    bodies.push(me(&app, &token).await.body);
    bodies.push(get_as("/api/v1/me/sessions", &token).send(&app).await.body);
    bodies.push(
        request(Method::POST, "/api/v1/auth/logout")
            .token(&token)
            .send(&app)
            .await
            .body,
    );

    let text = log.text();
    // The capture works: the request lines and the sign-in are there.
    assert!(text.contains("/api/v1/auth/login"), "{text}");
    assert!(text.contains("credential check failed"), "{text}");
    let audit: String = sqlx::query_scalar("SELECT string_agg(a::text, ' ') FROM audit_log a")
        .fetch_one(&pool)
        .await
        .unwrap();
    let failures: String =
        sqlx::query_scalar("SELECT coalesce(string_agg(f::text, ' '), '') FROM login_failures f")
            .fetch_one(&pool)
            .await
            .unwrap();
    let hash_hex = Sha256::digest(token.as_bytes())
        .iter()
        .fold(String::new(), |mut hex, b| {
            use std::fmt::Write;
            write!(hex, "{b:02x}").unwrap();
            hex
        });
    for secret in [
        PASSWORD,
        wrong,
        typed_name,
        token.as_str(),
        hash_hex.as_str(),
    ] {
        assert!(!text.contains(secret), "{secret} in the log");
        assert!(!audit.contains(secret), "{secret} in the audit log");
        assert!(!failures.contains(secret), "{secret} in login_failures");
        for body in &bodies {
            let body = String::from_utf8_lossy(body);
            assert!(!body.contains(secret), "{secret} in an answer: {body}");
        }
    }
    assert_eq!(
        audit_actions(&pool).await,
        ["login_failed", "login_failed", "login_succeeded", "logout"]
    );
    let networks: String =
        sqlx::query_scalar("SELECT string_agg(n::text, ' ') FROM login_known_networks n")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        !networks.contains(CLIENT),
        "only a hash of the network: {networks}"
    );
}
