//! `POST /me/password`: the rules for a new password, the end of every other
//! session, wrong current passwords paused like sign-ins, and the session that
//! ends after ten of them. Ported from Gefuel.

use axum::{
    Router,
    http::{Method, StatusCode},
};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::common::{
    CLIENT, Call, Hashing, PASSWORD, audit_actions, auth_app, auth_state, create_user, login, me,
    request, try_login,
};

const NEW_PASSWORD: &str = "a new long passphrase";

pub fn change(token: &str, current: &str, new: &str) -> Call {
    request(Method::POST, "/api/v1/me/password")
        .token(token)
        .json(&json!({ "current_password": current, "new_password": new }))
}

async fn session_count(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn new_passwords_follow_the_rules_before_any_password_is_checked(pool: PgPool) {
    create_user(&pool, "alice-in-wonderland", PASSWORD).await;
    let (state, _clock) = auth_state(pool.clone(), &[], Hashing::Cheap);
    let app = kalibri::web::router(state.clone());
    let token = login(&app, "alice-in-wonderland", PASSWORD).await;
    let long = "x".repeat(129);
    let runs = state.auth.hasher.argon2_runs();
    for (new, code) in [
        ("elevenchars", "too_short"),
        (long.as_str(), "too_long"),
        ("Password1234", "too_common"),
        ("Alice-In-Wonderland", "same_as_username"),
        (PASSWORD, "unchanged"),
    ] {
        let reply = change(&token, PASSWORD, new).send(&app).await;
        reply.assert(StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            reply.json["errors"],
            json!([{ "field": "new_password", "code": code }]),
            "{new}"
        );
    }
    // No password was checked or hashed, nothing counted towards a pause.
    assert_eq!(state.auth.hasher.argon2_runs(), runs);
    let failures: i64 = sqlx::query_scalar("SELECT count(*) FROM login_failures")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(failures, 0);

    let reply = change(&token, "not my password", NEW_PASSWORD)
        .send(&app)
        .await;
    reply.assert(StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        reply.json["errors"],
        json!([{ "field": "current_password", "code": "incorrect" }])
    );
    // Missing fields are refused like any bad body.
    request(Method::POST, "/api/v1/me/password")
        .token(&token)
        .json(&json!({ "new_password": NEW_PASSWORD }))
        .send(&app)
        .await
        .assert(StatusCode::UNPROCESSABLE_ENTITY);
    // Nothing changed: the old password and the session still work.
    me(&app, &token).await.assert(StatusCode::OK);
    login(&app, "alice-in-wonderland", PASSWORD).await;
}

/// The access test with a second user: Alice's change touches only Alice.
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_password_change_ends_all_own_sessions_and_rotates_the_current_one(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    create_user(&pool, "bob", PASSWORD).await;
    let app = auth_app(pool.clone());
    let phone = login(&app, "alice", PASSWORD).await;
    let laptop = login(&app, "alice", PASSWORD).await;
    let bob = login(&app, "bob", PASSWORD).await;

    let reply = change(&phone, PASSWORD, NEW_PASSWORD).send(&app).await;
    reply.assert(StatusCode::NO_CONTENT);
    let renewed = reply.token().unwrap();
    assert_ne!(renewed, phone);
    me(&app, &phone).await.assert(StatusCode::UNAUTHORIZED);
    me(&app, &laptop).await.assert(StatusCode::UNAUTHORIZED);
    let mine = me(&app, &renewed).await;
    mine.assert(StatusCode::OK);
    assert_eq!(mine.json["username"], "alice");
    try_login(&app, "alice", PASSWORD, CLIENT)
        .await
        .assert(StatusCode::UNAUTHORIZED);
    login(&app, "alice", NEW_PASSWORD).await;

    // Bob keeps his session and his password.
    let his = me(&app, &bob).await;
    his.assert(StatusCode::OK);
    assert_eq!(his.json["username"], "bob");
    login(&app, "bob", PASSWORD).await;

    let details: Value =
        sqlx::query_scalar("SELECT details FROM audit_log WHERE action = 'password_changed'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        details,
        json!({ "forced": false, "other_sessions_ended": 1 })
    );
}

/// Moves recorded failures into the past (the pauses are waited out).
async fn age_failures(pool: &PgPool) {
    sqlx::query("UPDATE login_failures SET at = at - interval '1 hour'")
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn wrong_current_passwords_are_paused_like_sign_ins(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let app = auth_app(pool.clone());
    let token = login(&app, "alice", PASSWORD).await;
    for _ in 0..5 {
        let reply = change(&token, "a wrong guess", NEW_PASSWORD)
            .send(&app)
            .await;
        reply.assert(StatusCode::UNPROCESSABLE_ENTITY);
    }
    // Paused, even with the right password.
    let reply = change(&token, PASSWORD, NEW_PASSWORD).send(&app).await;
    reply.assert(StatusCode::TOO_MANY_REQUESTS);
    assert!((1..=60).contains(&reply.retry_after()));

    let actions = audit_actions(&pool).await;
    let count = |name: &str| actions.iter().filter(|a| *a == name).count();
    assert_eq!(count("password_change_failed"), 5);
    assert_eq!(count("login_paused"), 1);
    // The sign-in of the same user is a separate count.
    try_login(&app, "alice", PASSWORD, "203.0.113.70")
        .await
        .assert(StatusCode::OK);
    // Waited out, the right password works and the count starts again.
    age_failures(&pool).await;
    change(&token, PASSWORD, NEW_PASSWORD)
        .send(&app)
        .await
        .assert(StatusCode::NO_CONTENT);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn ten_wrong_current_passwords_end_the_session(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let token = login(&auth_app(pool.clone()), "alice", PASSWORD).await;
    for attempt in 1..=10 {
        // A fresh app (the request limits are in memory) and the pauses waited out.
        let app: Router = auth_app(pool.clone());
        age_failures(&pool).await;
        let reply = change(&token, "a wrong guess", NEW_PASSWORD)
            .send(&app)
            .await;
        if attempt < 10 {
            reply.assert(StatusCode::UNPROCESSABLE_ENTITY);
        } else {
            reply.assert(StatusCode::UNAUTHORIZED);
            assert_eq!(reply.token().as_deref(), Some(""), "the cookie is removed");
        }
    }
    assert_eq!(session_count(&pool).await, 0);
    let ended: Value =
        sqlx::query_scalar("SELECT details FROM audit_log WHERE action = 'session_ended'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(ended["reason"], "password_failures");
}
