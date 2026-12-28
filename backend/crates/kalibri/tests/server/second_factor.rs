//! Second factor and step-up (M0.11): TOTP enrolment, the code step of the
//! sign-in with replay protection and pauses, recovery codes, the forced
//! set-up while the instance requires a second factor, step-up within 10
//! minutes, and that no secret reaches a log line or another answer. The TOTP
//! clock and the age of a sign-in are set by the test, never waited for.

use axum::{
    Router,
    http::{Method, StatusCode},
};
use kalibri::{
    auth::{
        throttle::LimiterClock,
        totp::{self, STEP_SECONDS, TotpClock},
    },
    web::{AppState, router},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::common::{
    CLIENT, CapturedLog, Hashing, PASSWORD, Reply, audit_actions, auth_state, create_user, get_as,
    login, me, request, try_login,
};

/// An app and its TOTP clock. `extra` as for `auth_state`.
pub(crate) fn app_with(pool: &PgPool, extra: &[(&str, &str)]) -> (Router, TotpClock) {
    let (app, clock, _limits) = app_with_limits(pool, extra);
    (app, clock)
}

/// The same with the clock of the rate limits: password and code steps share
/// the sign-in limit of 10 a minute per network.
fn app_with_limits(pool: &PgPool, extra: &[(&str, &str)]) -> (Router, TotpClock, LimiterClock) {
    let (state, limits): (AppState, _) = auth_state(pool.clone(), extra, Hashing::Cheap);
    let clock = state.auth.totp_clock.clone();
    (router(state), clock, limits)
}

/// A minute later for the rate limits (not for the pauses, which count in the database).
fn next_minute(limits: &LimiterClock) {
    limits.advance(std::time::Duration::from_secs(60));
}

/// Second factor not required (the tests of the code step itself).
fn app(pool: &PgPool) -> (Router, TotpClock) {
    app_with(pool, &[])
}

/// The instance setting decides (on by default).
fn app_requiring(pool: &PgPool) -> (Router, TotpClock) {
    app_with(pool, &[("REQUIRE_SECOND_FACTOR", "")])
}

fn post(path: &str, token: &str, body: &Value) -> crate::common::Call {
    request(Method::POST, path).token(token).json(body)
}

/// The code an authenticator app shows now, `ahead` steps later.
fn code(secret: &str, clock: &TotpClock, ahead: u64) -> String {
    totp::code_for_base32(secret, clock.step() + ahead).unwrap()
}

/// A six-digit code that the authenticator accepts at no step of the window
/// around now (a fixed "000000" would be right one time in a few hundred
/// thousand).
pub(crate) fn wrong_code(secret: &str, clock: &TotpClock) -> String {
    let now = clock.step();
    let valid: Vec<String> = (now - 1..=now + 1)
        .map(|step| totp::code_for_base32(secret, step).unwrap())
        .collect();
    (0..4)
        .map(|n: u32| format!("{n:06}"))
        .find(|candidate| !valid.contains(candidate))
        .unwrap()
}

/// What an enrolment shows once.
pub(crate) struct Enrolled {
    pub(crate) secret: String,
    pub(crate) recovery: Vec<String>,
}

/// Sets up TOTP in the session `token` (fresh: just signed in).
pub(crate) async fn enrol(app: &Router, clock: &TotpClock, token: &str) -> Enrolled {
    let setup = post("/api/v1/me/totp/setup", token, &json!({}))
        .send(app)
        .await;
    setup.assert(StatusCode::OK);
    let secret = setup.json["secret"].as_str().unwrap().to_owned();
    let confirmed = post(
        "/api/v1/me/totp/confirm",
        token,
        &json!({ "code": code(&secret, clock, 0) }),
    )
    .send(app)
    .await;
    confirmed.assert(StatusCode::OK);
    let recovery = confirmed.json["recovery_codes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|code| code.as_str().unwrap().to_owned())
        .collect();
    // The code of the confirmation is used up: the next sign-in takes a later one.
    clock.advance(STEP_SECONDS);
    Enrolled { secret, recovery }
}

/// The password step; returns the token of the session waiting for the code.
pub(crate) async fn password_step(app: &Router, username: &str) -> String {
    let reply = try_login(app, username, PASSWORD, CLIENT).await;
    reply.assert(StatusCode::ACCEPTED);
    assert_eq!(reply.json, json!({ "second_factor": "totp" }));
    let cookie = reply.set_cookie().unwrap();
    assert!(cookie.contains("Max-Age=300"), "{cookie}");
    reply.token().unwrap()
}

async fn code_step(app: &Router, pending: &str, typed: &str) -> Reply {
    post("/api/v1/auth/totp", pending, &json!({ "code": typed }))
        .send(app)
        .await
}

/// A full sign-in with password and code; returns the session token.
async fn login_with_code(app: &Router, clock: &TotpClock, username: &str, secret: &str) -> String {
    let pending = password_step(app, username).await;
    let reply = code_step(app, &pending, &code(secret, clock, 0)).await;
    reply.assert(StatusCode::OK);
    clock.advance(STEP_SECONDS);
    reply.token().unwrap()
}

/// Makes the last sign-in or step-up of every session of the user this old.
async fn age_sign_in(pool: &PgPool, user: Uuid, minutes: i32) {
    sqlx::query(
        "UPDATE sessions SET authenticated_at = now() - make_interval(mins => $2) WHERE user_id = $1",
    )
    .bind(user)
    .bind(minutes)
    .execute(pool)
    .await
    .unwrap();
}

async fn audit_count(pool: &PgPool, action: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = $1")
        .bind(action)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn enrolment_shows_the_secret_once_and_starts_with_a_confirmed_code(pool: PgPool) {
    let alice = create_user(&pool, "alice", PASSWORD).await;
    let (app, clock) = app(&pool);
    let token = login(&app, "alice", PASSWORD).await;
    let laptop = login(&app, "alice", PASSWORD).await;

    let status = get_as("/api/v1/me/totp", &token).send(&app).await;
    status.assert(StatusCode::OK);
    assert_eq!(
        status.json,
        json!({ "enabled": false, "recovery_codes_left": 0, "required": false })
    );

    let setup = post("/api/v1/me/totp/setup", &token, &json!({}))
        .send(&app)
        .await;
    setup.assert(StatusCode::OK);
    let secret = setup.json["secret"].as_str().unwrap().to_owned();
    assert_eq!(secret.len(), 32);
    let uri = setup.json["otpauth_uri"].as_str().unwrap();
    assert!(
        uri.starts_with("otpauth://totp/Kalibri:alice?secret="),
        "{uri}"
    );
    let rows = setup.json["qr_rows"].as_array().unwrap();
    assert!(rows.len() >= 21);
    // Not on yet: the sign-in still takes the password alone.
    try_login(&app, "alice", PASSWORD, CLIENT)
        .await
        .assert(StatusCode::OK);

    // A wrong code and a code of another secret are refused.
    let wrong = post(
        "/api/v1/me/totp/confirm",
        &token,
        &json!({ "code": wrong_code(&secret, &clock) }),
    )
    .send(&app)
    .await;
    wrong.assert(StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        wrong.json["errors"][0],
        json!({"field": "code", "code": "incorrect"})
    );

    let confirmed = post(
        "/api/v1/me/totp/confirm",
        &token,
        &json!({ "code": code(&secret, &clock, 0) }),
    )
    .send(&app)
    .await;
    confirmed.assert(StatusCode::OK);
    let recovery = confirmed.json["recovery_codes"].as_array().unwrap();
    assert_eq!(recovery.len(), 10);
    assert!(
        recovery
            .iter()
            .all(|code| code.as_str().unwrap().len() == 14)
    );

    // On now; the other sessions ended, this one stays.
    me(&app, &laptop).await.assert(StatusCode::UNAUTHORIZED);
    let account = me(&app, &token).await;
    account.assert(StatusCode::OK);
    assert_eq!(account.json["second_factor_enabled"], true);
    let status = get_as("/api/v1/me/totp", &token).send(&app).await;
    assert_eq!(status.json["enabled"], true);
    assert_eq!(status.json["recovery_codes_left"], 10);
    // A second set-up is refused while one is on.
    let again = post("/api/v1/me/totp/setup", &token, &json!({}))
        .send(&app)
        .await;
    again.assert(StatusCode::CONFLICT);
    assert_eq!(again.code(), "totp_already_enabled");

    // Stored sealed: neither the secret nor a recovery code is in the database.
    let stored: Vec<u8> =
        sqlx::query_scalar("SELECT secret_enc FROM totp_credentials WHERE user_id = $1")
            .bind(alice)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored[0], 1);
    let dump: String = sqlx::query_scalar(
        "SELECT concat_ws(' ', encode(t.secret_enc, 'escape'), encode(t.secret_enc, 'hex'),
                (SELECT string_agg(encode(code_hash, 'escape'), ' ') FROM totp_recovery_codes))
         FROM totp_credentials t",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!dump.contains(&secret));
    for code in recovery {
        let code = code.as_str().unwrap();
        assert!(!dump.contains(code) && !dump.contains(&code.replace('-', "")));
    }
    assert_eq!(audit_count(&pool, "totp_enabled").await, 1);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_sign_in_needs_the_code_and_a_code_works_once(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let (app, clock) = app(&pool);
    let token = login(&app, "alice", PASSWORD).await;
    let Enrolled { secret, .. } = enrol(&app, &clock, &token).await;

    let pending = password_step(&app, "alice").await;
    // The waiting session is no session anywhere else.
    me(&app, &pending).await.assert(StatusCode::UNAUTHORIZED);
    let typed = code(&secret, &clock, 0);
    let signed_in = code_step(&app, &pending, &typed).await;
    signed_in.assert(StatusCode::OK);
    assert_eq!(signed_in.json["username"], "alice");
    assert_eq!(signed_in.json["failed_code_attempts"], 0);
    assert_eq!(signed_in.json["recovery_codes_left"], 10);
    let session = signed_in.token().unwrap();
    assert_ne!(session, pending, "a new session ID after the code");
    me(&app, &session).await.assert(StatusCode::OK);
    // The password step is used up.
    code_step(&app, &pending, &typed)
        .await
        .assert(StatusCode::UNAUTHORIZED);

    // Replay: the same code in the next sign-in, within its 30 seconds.
    let pending = password_step(&app, "alice").await;
    let replay = code_step(&app, &pending, &typed).await;
    replay.assert(StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(replay.json["errors"][0]["code"], "incorrect");
    // An older code after a newer one was used: refused too.
    let older = totp::code_for_base32(&secret, clock.step() - 1).unwrap();
    if older != typed {
        code_step(&app, &pending, &older)
            .await
            .assert(StatusCode::UNPROCESSABLE_ENTITY);
    }
    // The next step's code works (one step of clock skew ahead).
    code_step(&app, &pending, &code(&secret, &clock, 1))
        .await
        .assert(StatusCode::OK);
    // A code from two steps ahead is too far.
    clock.advance(STEP_SECONDS * 2);
    let pending = password_step(&app, "alice").await;
    let far = code(&secret, &clock, 2);
    if far != code(&secret, &clock, 0) && far != code(&secret, &clock, 1) {
        code_step(&app, &pending, &far)
            .await
            .assert(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let actions = audit_actions(&pool).await;
    assert!(actions.iter().any(|a| a == "login_totp_required"));
    assert!(actions.iter().any(|a| a == "totp_failed"));
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn wrong_codes_end_the_password_step_and_pause_the_code(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let (app, clock, limits) = app_with_limits(&pool, &[]);
    let token = login(&app, "alice", PASSWORD).await;
    let Enrolled { secret, .. } = enrol(&app, &clock, &token).await;

    // Three wrong codes end the password step.
    let pending = password_step(&app, "alice").await;
    for _ in 0..2 {
        code_step(&app, &pending, &wrong_code(&secret, &clock))
            .await
            .assert(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let third = code_step(&app, &pending, &wrong_code(&secret, &clock)).await;
    third.assert(StatusCode::UNAUTHORIZED);
    assert_eq!(third.code(), "totp_attempts_used_up");
    assert_eq!(third.token().as_deref(), Some(""), "the cookie is removed");
    code_step(&app, &pending, &code(&secret, &clock, 0))
        .await
        .assert(StatusCode::UNAUTHORIZED);

    next_minute(&limits);
    // Two more (five in a row from this network): the code step is paused,
    // even for the right code, although the password is right.
    let pending = password_step(&app, "alice").await;
    for _ in 0..2 {
        code_step(&app, &pending, &wrong_code(&secret, &clock))
            .await
            .assert(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let paused = code_step(&app, &pending, &code(&secret, &clock, 0)).await;
    paused.assert(StatusCode::TOO_MANY_REQUESTS);
    assert!(paused.retry_after() >= 1);
    assert_eq!(audit_count(&pool, "totp_failed").await, 5);
    assert!(audit_count(&pool, "login_paused").await >= 1);
    // The count shows at the next sign-in once the pause is over.
    sqlx::query("UPDATE login_failures SET at = at - interval '2 minutes'")
        .execute(&pool)
        .await
        .unwrap();
    next_minute(&limits);
    let pending = password_step(&app, "alice").await;
    let signed_in = code_step(&app, &pending, &code(&secret, &clock, 0)).await;
    signed_in.assert(StatusCode::OK);
    assert_eq!(signed_in.json["failed_code_attempts"], 5);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_recovery_code_works_once_and_also_when_codes_are_locked(pool: PgPool) {
    let alice = create_user(&pool, "alice", PASSWORD).await;
    let (app, clock) = app(&pool);
    let token = login(&app, "alice", PASSWORD).await;
    let Enrolled { secret, recovery } = enrol(&app, &clock, &token).await;

    let pending = password_step(&app, "alice").await;
    // Typed in upper case without hyphens: the same code.
    let typed = recovery[0].replace('-', "").to_uppercase();
    let signed_in = code_step(&app, &pending, &typed).await;
    signed_in.assert(StatusCode::OK);
    assert_eq!(signed_in.json["recovery_codes_left"], 9);
    let pending = password_step(&app, "alice").await;
    code_step(&app, &pending, &recovery[0])
        .await
        .assert(StatusCode::UNPROCESSABLE_ENTITY);

    // After 100 wrong codes TOTP codes are refused; a recovery code still works
    // and opens them again.
    sqlx::query("UPDATE totp_credentials SET failed_codes = 100 WHERE user_id = $1")
        .bind(alice)
        .execute(&pool)
        .await
        .unwrap();
    let locked = code_step(&app, &pending, &code(&secret, &clock, 0)).await;
    locked.assert(StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(locked.json["errors"][0]["code"], "locked");
    let signed_in = code_step(&app, &pending, &recovery[1]).await;
    signed_in.assert(StatusCode::OK);
    assert_eq!(signed_in.json["failed_code_attempts"], 100);
    login_with_code(&app, &clock, "alice", &secret).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn sign_out_ends_a_waiting_password_step(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let (app, clock) = app(&pool);
    let token = login(&app, "alice", PASSWORD).await;
    let Enrolled { secret, .. } = enrol(&app, &clock, &token).await;
    let pending = password_step(&app, "alice").await;
    post("/api/v1/auth/logout", &pending, &json!({}))
        .send(&app)
        .await
        .assert(StatusCode::NO_CONTENT);
    code_step(&app, &pending, &code(&secret, &clock, 0))
        .await
        .assert(StatusCode::UNAUTHORIZED);
    // A waiting step older than 5 minutes is over, too.
    let pending = password_step(&app, "alice").await;
    sqlx::query("UPDATE sessions SET created_at = now() - interval '5 minutes' WHERE state = 'totp_pending'")
        .execute(&pool)
        .await
        .unwrap();
    code_step(&app, &pending, &code(&secret, &clock, 0))
        .await
        .assert(StatusCode::UNAUTHORIZED);
    // A signed-in session has no step waiting.
    let signed_in = post("/api/v1/auth/totp", &token, &json!({ "code": "123456" }))
        .send(&app)
        .await;
    signed_in.assert(StatusCode::CONFLICT);
    assert_eq!(signed_in.code(), "already_signed_in");
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn while_required_a_password_account_must_set_up_its_second_factor_first(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let (app, clock) = app_requiring(&pool);
    let reply = try_login(&app, "alice", PASSWORD, CLIENT).await;
    reply.assert(StatusCode::OK);
    assert_eq!(reply.json["second_factor_setup_required"], true);
    let token = reply.token().unwrap();
    let refused = get_as("/api/v1/me/sessions", &token).send(&app).await;
    refused.assert(StatusCode::FORBIDDEN);
    assert_eq!(refused.code(), "second_factor_required");
    let status = get_as("/api/v1/me/totp", &token).send(&app).await;
    assert_eq!(status.json["required"], true);

    let Enrolled { secret, .. } = enrol(&app, &clock, &token).await;
    let account = me(&app, &token).await;
    assert_eq!(account.json["second_factor_setup_required"], false);
    get_as("/api/v1/me/sessions", &token)
        .send(&app)
        .await
        .assert(StatusCode::OK);
    // From now on the sign-in takes the code.
    login_with_code(&app, &clock, "alice", &secret).await;

    // Switching it off (after a step-up) leads straight to a new set-up.
    post("/api/v1/me/totp/disable", &token, &json!({}))
        .send(&app)
        .await
        .assert(StatusCode::NO_CONTENT);
    let account = me(&app, &token).await;
    assert_eq!(account.json["second_factor_setup_required"], true);
    get_as("/api/v1/me/sessions", &token)
        .send(&app)
        .await
        .assert(StatusCode::FORBIDDEN);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn require_second_factor_off_or_the_setting_off_forces_nothing(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    // REQUIRE_SECOND_FACTOR=off, the setting on (its default).
    let (off, _) = app_with(&pool, &[("REQUIRE_SECOND_FACTOR", "off")]);
    let reply = try_login(&off, "alice", PASSWORD, CLIENT).await;
    assert_eq!(reply.json["second_factor_setup_required"], false);
    get_as("/api/v1/me/sessions", &reply.token().unwrap())
        .send(&off)
        .await
        .assert(StatusCode::OK);
    // No variable, the setting off.
    sqlx::query("UPDATE instance_settings SET require_second_factor = false")
        .execute(&pool)
        .await
        .unwrap();
    let (setting_off, _) = app_requiring(&pool);
    let token = login(&setting_off, "alice", PASSWORD).await;
    get_as("/api/v1/me/sessions", &token)
        .send(&setting_off)
        .await
        .assert(StatusCode::OK);
    let status = get_as("/api/v1/me/totp", &token).send(&setting_off).await;
    assert_eq!(status.json["required"], false);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn step_up_is_needed_after_ten_minutes_and_takes_password_and_code(pool: PgPool) {
    let alice = create_user(&pool, "alice", PASSWORD).await;
    let (app, clock) = app(&pool);
    let token = login(&app, "alice", PASSWORD).await;
    let Enrolled { secret, .. } = enrol(&app, &clock, &token).await;
    let token = login_with_code(&app, &clock, "alice", &secret).await;

    // 9 minutes after the sign-in: still fresh.
    age_sign_in(&pool, alice, 9).await;
    let renewed = post("/api/v1/me/totp/recovery-codes", &token, &json!({}))
        .send(&app)
        .await;
    renewed.assert(StatusCode::OK);
    // 10 minutes: not any more.
    age_sign_in(&pool, alice, 10).await;
    for path in [
        "/api/v1/me/totp/disable",
        "/api/v1/me/totp/recovery-codes",
        "/api/v1/me/totp/setup",
    ] {
        let refused = post(path, &token, &json!({})).send(&app).await;
        refused.assert(StatusCode::FORBIDDEN);
        assert_eq!(refused.code(), "step_up_required", "{path}");
    }

    // The password alone is not enough for an account with a second factor.
    let missing = post(
        "/api/v1/me/step-up",
        &token,
        &json!({ "password": PASSWORD }),
    )
    .send(&app)
    .await;
    missing.assert(StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        missing.json["errors"][0],
        json!({"field": "code", "code": "required"})
    );
    let wrong_password = post(
        "/api/v1/me/step-up",
        &token,
        &json!({ "password": "not the password", "code": code(&secret, &clock, 0) }),
    )
    .send(&app)
    .await;
    wrong_password.assert(StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(wrong_password.json["errors"][0]["field"], "password");
    let refused_code = post(
        "/api/v1/me/step-up",
        &token,
        &json!({ "password": PASSWORD, "code": wrong_code(&secret, &clock) }),
    )
    .send(&app)
    .await;
    refused_code.assert(StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused_code.json["errors"][0]["field"], "code");
    post("/api/v1/me/totp/disable", &token, &json!({}))
        .send(&app)
        .await
        .assert(StatusCode::FORBIDDEN);

    post(
        "/api/v1/me/step-up",
        &token,
        &json!({ "password": PASSWORD, "code": code(&secret, &clock, 0) }),
    )
    .send(&app)
    .await
    .assert(StatusCode::NO_CONTENT);
    // That code is used up; the laptop signs in with the next one.
    clock.advance(STEP_SECONDS);
    let laptop = login_with_code(&app, &clock, "alice", &secret).await;
    post("/api/v1/me/totp/disable", &token, &json!({}))
        .send(&app)
        .await
        .assert(StatusCode::NO_CONTENT);
    // Off: the other session ended, the sign-in takes the password alone again.
    me(&app, &laptop).await.assert(StatusCode::UNAUTHORIZED);
    try_login(&app, "alice", PASSWORD, CLIENT)
        .await
        .assert(StatusCode::OK);
    let actions = audit_actions(&pool).await;
    for action in [
        "step_up",
        "totp_disabled",
        "totp_recovery_codes_renewed",
        "password_check_failed",
        "totp_failed",
    ] {
        assert!(actions.iter().any(|a| a == action), "{action}: {actions:?}");
    }
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn new_recovery_codes_replace_the_old_ones(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let (app, clock) = app(&pool);
    let token = login(&app, "alice", PASSWORD).await;
    let Enrolled { recovery: old, .. } = enrol(&app, &clock, &token).await;
    let renewed = post("/api/v1/me/totp/recovery-codes", &token, &json!({}))
        .send(&app)
        .await;
    renewed.assert(StatusCode::OK);
    let new: Vec<String> = renewed.json["recovery_codes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(new.len(), 10);
    assert!(new.iter().all(|code| !old.contains(code)));
    let pending = password_step(&app, "alice").await;
    code_step(&app, &pending, &old[0])
        .await
        .assert(StatusCode::UNPROCESSABLE_ENTITY);
    code_step(&app, &pending, &new[0])
        .await
        .assert(StatusCode::OK);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_password_change_is_no_step_up_for_an_account_with_a_second_factor(pool: PgPool) {
    let alice = create_user(&pool, "alice", PASSWORD).await;
    let (app, clock) = app(&pool);
    let token = login(&app, "alice", PASSWORD).await;
    let Enrolled { secret, .. } = enrol(&app, &clock, &token).await;
    let token = login_with_code(&app, &clock, "alice", &secret).await;
    age_sign_in(&pool, alice, 30).await;
    let changed = post(
        "/api/v1/me/password",
        &token,
        &json!({ "current_password": PASSWORD, "new_password": "another long passphrase" }),
    )
    .send(&app)
    .await;
    changed.assert(StatusCode::NO_CONTENT);
    let token = changed.token().unwrap();
    let refused = post("/api/v1/me/totp/disable", &token, &json!({}))
        .send(&app)
        .await;
    refused.assert(StatusCode::FORBIDDEN);
    assert_eq!(refused.code(), "step_up_required");
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_switch_needs_an_admin_and_a_step_up_and_is_audited(pool: PgPool) {
    let admin = create_user(&pool, "admin", PASSWORD).await;
    create_user(&pool, "bob", PASSWORD).await;
    sqlx::query("UPDATE users SET is_admin = true WHERE id = $1")
        .bind(admin)
        .execute(&pool)
        .await
        .unwrap();
    let (app, clock) = app_requiring(&pool);
    let token = login(&app, "admin", PASSWORD).await;
    let Enrolled { secret, .. } = enrol(&app, &clock, &token).await;
    let token = login_with_code(&app, &clock, "admin", &secret).await;
    let settings = get_as("/api/v1/admin/instance", &token).send(&app).await;
    assert_eq!(settings.json["require_second_factor"], true);
    assert_eq!(settings.json["second_factor_off_by_environment"], false);

    let switch = |token: &str, on: bool| {
        request(Method::PUT, "/api/v1/admin/instance/second-factor")
            .token(token)
            .json(&json!({ "require_second_factor": on }))
    };
    // Bob, forced to set up his own, cannot reach it; nor without a step-up.
    let bob = login(&app, "bob", PASSWORD).await;
    switch(&bob, false)
        .send(&app)
        .await
        .assert(StatusCode::FORBIDDEN);
    age_sign_in(&pool, admin, 11).await;
    let stale = switch(&token, false).send(&app).await;
    stale.assert(StatusCode::FORBIDDEN);
    assert_eq!(stale.code(), "step_up_required");
    age_sign_in(&pool, admin, 1).await;
    let off = switch(&token, false).send(&app).await;
    off.assert(StatusCode::OK);
    assert_eq!(off.json["require_second_factor"], false);
    // Bob is free now.
    get_as("/api/v1/me/sessions", &bob)
        .send(&app)
        .await
        .assert(StatusCode::OK);
    let details: Value = sqlx::query_scalar(
        "SELECT details FROM audit_log WHERE action = 'instance_settings_changed'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(details, json!({ "require_second_factor": false }));
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_first_run_sets_up_the_second_factor_before_the_wizard(pool: PgPool) {
    use kalibri::first_run::{self, Outcome};

    let (app, clock) = app_requiring(&pool);
    let Outcome::Generated { password } =
        first_run::ensure_admin(&pool, &crate::common::hasher(Hashing::Cheap), None, "de")
            .await
            .unwrap()
    else {
        panic!("a generated password")
    };
    let first = try_login(&app, "admin", password.expose(), CLIENT).await;
    let first_token = first.token().unwrap();
    let changed = post(
        "/api/v1/me/password",
        &first_token,
        &json!({ "current_password": password.expose(), "new_password": "the owners own passphrase" }),
    )
    .send(&app)
    .await;
    changed.assert(StatusCode::NO_CONTENT);
    let token = changed.token().unwrap();
    let account = me(&app, &token).await;
    assert_eq!(account.json["setup_pending"], true);
    assert_eq!(account.json["second_factor_setup_required"], true);
    // The wizard's other steps wait for the second factor.
    get_as("/api/v1/admin/instance", &token)
        .send(&app)
        .await
        .assert(StatusCode::FORBIDDEN);
    enrol(&app, &clock, &token).await;
    get_as("/api/v1/admin/instance", &token)
        .send(&app)
        .await
        .assert(StatusCode::OK);
    post("/api/v1/admin/recovery-kit", &token, &json!({}))
        .send(&app)
        .await
        .assert(StatusCode::CREATED);
    post("/api/v1/admin/recovery-kit/confirm", &token, &json!({}))
        .send(&app)
        .await
        .assert(StatusCode::OK);
    post("/api/v1/admin/setup/complete", &token, &json!({}))
        .send(&app)
        .await
        .assert(StatusCode::OK);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn no_secret_or_code_reaches_a_log_line_or_another_answer(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let (app, clock) = app(&pool);
    let log = CapturedLog::start();
    let token = login(&app, "alice", PASSWORD).await;
    let Enrolled { secret, recovery } = enrol(&app, &clock, &token).await;
    let typed = code(&secret, &clock, 0);
    let pending = password_step(&app, "alice").await;
    code_step(&app, &pending, &wrong_code(&secret, &clock)).await;
    let session = code_step(&app, &pending, &typed).await.token().unwrap();
    let pending = password_step(&app, "alice").await;
    code_step(&app, &pending, &recovery[3])
        .await
        .assert(StatusCode::OK);
    let text = log.text();
    drop(log);
    assert!(text.contains("login"), "the log was captured: {text}");
    let mut answers = String::new();
    for path in ["/api/v1/me", "/api/v1/me/totp", "/api/v1/me/sessions"] {
        let reply = get_as(path, &session).send(&app).await;
        reply.assert(StatusCode::OK);
        answers.push_str(&reply.json.to_string());
    }
    for leaked in [&secret, &typed].into_iter().chain(recovery.iter()) {
        assert!(!text.contains(leaked.as_str()), "{leaked} in the log");
        assert!(!answers.contains(leaked.as_str()), "{leaked} in an answer");
    }
    assert!(!text.contains(&secret.to_lowercase()));
    let audit: String = sqlx::query_scalar("SELECT string_agg(details::text, ' ') FROM audit_log")
        .fetch_one(&pool)
        .await
        .unwrap();
    for leaked in [&secret, &typed].into_iter().chain(recovery.iter()) {
        assert!(
            !audit.contains(leaked.as_str()),
            "{leaked} in the audit log"
        );
    }
}

/// The routes act on the caller's own second factor only; there is no ID to
/// point at someone else's.
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_second_user_cannot_touch_the_first_users_second_factor(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    create_user(&pool, "bob", PASSWORD).await;
    let (app, clock, limits) = app_with_limits(&pool, &[]);
    let alice = login(&app, "alice", PASSWORD).await;
    let Enrolled { secret, recovery } = enrol(&app, &clock, &alice).await;
    let bob = login(&app, "bob", PASSWORD).await;

    let status = get_as("/api/v1/me/totp", &bob).send(&app).await;
    assert_eq!(status.json["enabled"], false);
    for path in ["/api/v1/me/totp/disable", "/api/v1/me/totp/recovery-codes"] {
        let reply = post(path, &bob, &json!({})).send(&app).await;
        reply.assert(StatusCode::CONFLICT);
        assert_eq!(reply.code(), "totp_not_enabled", "{path}");
    }
    // Bob's own enrolment is his; Alice's codes are no step-up for him.
    enrol(&app, &clock, &bob).await;
    let reply = post(
        "/api/v1/me/step-up",
        &bob,
        &json!({ "password": PASSWORD, "code": recovery[0] }),
    )
    .send(&app)
    .await;
    reply.assert(StatusCode::UNPROCESSABLE_ENTITY);
    // Alice's enrolment stays as it was.
    next_minute(&limits);
    let pending = password_step(&app, "alice").await;
    code_step(&app, &pending, &recovery[0])
        .await
        .assert(StatusCode::OK);
    login_with_code(&app, &clock, "alice", &secret).await;
    // Bob's waiting password step cannot finish with Alice's code.
    let pending = password_step(&app, "bob").await;
    code_step(&app, &pending, &code(&secret, &clock, 0))
        .await
        .assert(StatusCode::UNPROCESSABLE_ENTITY);
}
