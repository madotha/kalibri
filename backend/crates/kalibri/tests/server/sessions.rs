//! Sessions: lifetimes, cookies that lead nowhere, sign-out and the session list.

use axum::http::{Method, StatusCode};
use sqlx::PgPool;

use crate::common::{
    COOKIE, PASSWORD, audit_actions, auth_app, create_user, credentials, get_as, login, me, request,
};

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn without_a_session_the_account_routes_answer_401(pool: PgPool) {
    let app = auth_app(pool);
    for (method, path) in [
        (Method::GET, "/api/v1/me"),
        (Method::GET, "/api/v1/me/sessions"),
        (Method::POST, "/api/v1/me/sessions/end-others"),
        (
            Method::DELETE,
            "/api/v1/me/sessions/01900000-0000-7000-8000-000000000000",
        ),
        (Method::POST, "/api/v1/auth/logout"),
    ] {
        let reply = request(method.clone(), path).send(&app).await;
        reply.assert(StatusCode::UNAUTHORIZED);
        assert_eq!(reply.code(), "unauthorized", "{method} {path}");
    }
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn an_unknown_or_malformed_cookie_is_no_session_and_is_removed(pool: PgPool) {
    let app = auth_app(pool);
    for token in [
        "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        "short",
        "'; DROP TABLE",
    ] {
        let reply = me(&app, token).await;
        reply.assert(StatusCode::UNAUTHORIZED);
        assert_eq!(
            reply.set_cookie().unwrap(),
            format!("{COOKIE}=; Path=/; Max-Age=0; HttpOnly; SameSite=Strict; Secure")
        );
    }
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn two_session_cookies_count_as_none(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let app = auth_app(pool);
    let token = login(&app, "alice", PASSWORD).await;
    // A second cookie with our name (cookie tossing): neither is used.
    get_as("/api/v1/me", &token)
        .header(
            "cookie",
            &format!("{COOKIE}=BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB"),
        )
        .send(&app)
        .await
        .assert(StatusCode::UNAUTHORIZED);
}

async fn lifetimes(pool: &PgPool) -> (i64, i64) {
    sqlx::query_as(
        "SELECT extract(epoch FROM idle_expires_at - created_at)::bigint,
                extract(epoch FROM absolute_expires_at - created_at)::bigint FROM sessions",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn sessions_end_after_seven_idle_days(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let app = auth_app(pool.clone());
    let token = login(&app, "alice", PASSWORD).await;
    assert_eq!(lifetimes(&pool).await, (7 * 86_400, 30 * 86_400));

    sqlx::query("UPDATE sessions SET idle_expires_at = now() + interval '1 minute'")
        .execute(&pool)
        .await
        .unwrap();
    me(&app, &token).await.assert(StatusCode::OK);
    sqlx::query("UPDATE sessions SET idle_expires_at = now() - interval '1 second'")
        .execute(&pool)
        .await
        .unwrap();
    let reply = me(&app, &token).await;
    reply.assert(StatusCode::UNAUTHORIZED);
    assert_eq!(reply.token().as_deref(), Some(""), "the cookie is removed");
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn use_extends_the_idle_time_but_never_past_thirty_days(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let app = auth_app(pool.clone());
    let token = login(&app, "alice", PASSWORD).await;

    sqlx::query(
        "UPDATE sessions SET last_seen_at = now() - interval '2 days',
                             idle_expires_at = now() + interval '1 hour'",
    )
    .execute(&pool)
    .await
    .unwrap();
    me(&app, &token).await.assert(StatusCode::OK);
    let seconds: i64 = sqlx::query_scalar(
        "SELECT extract(epoch FROM idle_expires_at - now())::bigint FROM sessions",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        (7 * 86_400 - 60..=7 * 86_400).contains(&seconds),
        "extended to 7 days from now: {seconds}"
    );

    sqlx::query(
        "UPDATE sessions SET last_seen_at = now() - interval '2 days',
                             absolute_expires_at = now() + interval '1 day'",
    )
    .execute(&pool)
    .await
    .unwrap();
    me(&app, &token).await.assert(StatusCode::OK);
    let capped: bool =
        sqlx::query_scalar("SELECT idle_expires_at = absolute_expires_at FROM sessions")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(capped);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn sessions_end_after_thirty_days_even_when_used(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let app = auth_app(pool.clone());
    let token = login(&app, "alice", PASSWORD).await;
    sqlx::query("UPDATE sessions SET absolute_expires_at = now() - interval '1 second'")
        .execute(&pool)
        .await
        .unwrap();
    me(&app, &token).await.assert(StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_disabled_user_loses_their_sessions(pool: PgPool) {
    let id = create_user(&pool, "alice", PASSWORD).await;
    let app = auth_app(pool.clone());
    let token = login(&app, "alice", PASSWORD).await;
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    me(&app, &token).await.assert(StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn sign_in_always_starts_a_new_session_and_never_adopts_a_planted_one(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let app = auth_app(pool.clone());
    let first = login(&app, "alice", PASSWORD).await;
    // Signing in again from the same browser replaces its session.
    let second = request(Method::POST, "/api/v1/auth/login")
        .token(&first)
        .json(&credentials("alice", PASSWORD))
        .send(&app)
        .await
        .token()
        .unwrap();
    assert_ne!(first, second);
    me(&app, &first).await.assert(StatusCode::UNAUTHORIZED);
    me(&app, &second).await.assert(StatusCode::OK);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);

    // An attacker sets a cookie value of their choice before the victim signs in.
    let planted = "PLANTEDPLANTEDPLANTEDPLANTEDPLANTEDPLANTED0";
    let reply = request(Method::POST, "/api/v1/auth/login")
        .token(planted)
        .json(&credentials("alice", PASSWORD))
        .send(&app)
        .await;
    reply.assert(StatusCode::OK);
    assert_ne!(reply.token().unwrap(), planted);
    me(&app, planted).await.assert(StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn sign_out_ends_the_session_and_removes_the_cookie(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let app = auth_app(pool.clone());
    let token = login(&app, "alice", PASSWORD).await;
    let other = login(&app, "alice", PASSWORD).await;
    let reply = request(Method::POST, "/api/v1/auth/logout")
        .token(&token)
        .send(&app)
        .await;
    reply.assert(StatusCode::NO_CONTENT);
    assert_eq!(
        reply.set_cookie().unwrap(),
        format!("{COOKIE}=; Path=/; Max-Age=0; HttpOnly; SameSite=Strict; Secure")
    );
    me(&app, &token).await.assert(StatusCode::UNAUTHORIZED);
    // The same token again is no session any more.
    request(Method::POST, "/api/v1/auth/logout")
        .token(&token)
        .send(&app)
        .await
        .assert(StatusCode::UNAUTHORIZED);
    // Only this session ended.
    me(&app, &other).await.assert(StatusCode::OK);
    assert_eq!(
        audit_actions(&pool).await,
        ["login_succeeded", "login_succeeded", "logout"]
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn users_list_and_end_only_their_own_sessions(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    create_user(&pool, "bob", PASSWORD).await;
    let app = auth_app(pool.clone());
    let phone = request(Method::POST, "/api/v1/auth/login")
        .header("user-agent", "Phone <b>browser</b>")
        .json(&credentials("alice", PASSWORD))
        .send(&app)
        .await
        .token()
        .unwrap();
    let laptop = login(&app, "alice", PASSWORD).await;
    let bob = login(&app, "bob", PASSWORD).await;

    let list = get_as("/api/v1/me/sessions", &laptop).send(&app).await;
    list.assert(StatusCode::OK);
    let sessions = list.json.as_array().unwrap();
    assert_eq!(sessions.len(), 2, "only alice's own sessions");
    let current: Vec<bool> = sessions.iter().map(|s| s["current"] == true).collect();
    assert_eq!(current.iter().filter(|c| **c).count(), 1);
    let phone_entry = sessions
        .iter()
        .find(|s| s["user_agent"] == "Phone bbrowser/b")
        .expect("user agent kept, cleaned");
    assert_eq!(phone_entry["auth_method"], "password");
    assert!(phone_entry.get("token_hash").is_none());
    let phone_id = phone_entry["id"].as_str().unwrap().to_owned();

    // Bob's list holds only his session.
    let bobs = get_as("/api/v1/me/sessions", &bob).send(&app).await;
    assert_eq!(bobs.json.as_array().unwrap().len(), 1);
    assert_ne!(bobs.json[0]["id"], phone_entry["id"]);

    // Bob cannot end alice's sessions: 404, like an unknown ID.
    request(Method::DELETE, &format!("/api/v1/me/sessions/{phone_id}"))
        .token(&bob)
        .send(&app)
        .await
        .assert(StatusCode::NOT_FOUND);
    me(&app, &phone).await.assert(StatusCode::OK);
    request(Method::DELETE, "/api/v1/me/sessions/not-a-uuid")
        .token(&laptop)
        .send(&app)
        .await
        .assert(StatusCode::NOT_FOUND);

    let reply = request(Method::DELETE, &format!("/api/v1/me/sessions/{phone_id}"))
        .token(&laptop)
        .send(&app)
        .await;
    reply.assert(StatusCode::NO_CONTENT);
    assert!(
        reply.set_cookie().is_none(),
        "another session: this cookie stays"
    );
    me(&app, &phone).await.assert(StatusCode::UNAUTHORIZED);
    me(&app, &laptop).await.assert(StatusCode::OK);
    me(&app, &bob).await.assert(StatusCode::OK);
    assert!(
        audit_actions(&pool)
            .await
            .contains(&"session_revoked".to_owned())
    );

    // Ending the current session from the list also removes its cookie.
    let laptop_id = get_as("/api/v1/me/sessions", &laptop).send(&app).await.json[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let reply = request(Method::DELETE, &format!("/api/v1/me/sessions/{laptop_id}"))
        .token(&laptop)
        .send(&app)
        .await;
    reply.assert(StatusCode::NO_CONTENT);
    assert_eq!(reply.token().as_deref(), Some(""));
    me(&app, &laptop).await.assert(StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn ending_all_other_sessions_keeps_this_one_and_other_users(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    create_user(&pool, "bob", PASSWORD).await;
    let app = auth_app(pool.clone());
    let phone = login(&app, "alice", PASSWORD).await;
    let tablet = login(&app, "alice", PASSWORD).await;
    let laptop = login(&app, "alice", PASSWORD).await;
    let bob = login(&app, "bob", PASSWORD).await;

    let reply = request(Method::POST, "/api/v1/me/sessions/end-others")
        .token(&laptop)
        .send(&app)
        .await;
    reply.assert(StatusCode::OK);
    assert_eq!(reply.json, serde_json::json!({ "ended": 2 }));
    me(&app, &phone).await.assert(StatusCode::UNAUTHORIZED);
    me(&app, &tablet).await.assert(StatusCode::UNAUTHORIZED);
    me(&app, &laptop).await.assert(StatusCode::OK);
    me(&app, &bob).await.assert(StatusCode::OK);
    let details: serde_json::Value =
        sqlx::query_scalar("SELECT details FROM audit_log WHERE action = 'other_sessions_revoked'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(details, serde_json::json!({ "ended": 2 }));
}
