//! First run (`concept/flows.md` 8): the `admin` account, the generated or
//! configured first password, the forced password change and the wizard's
//! endpoints. Ported from Gefuel; a later start never replaces the password.

use std::sync::Arc;

use axum::{
    Router,
    http::{Method, StatusCode},
};
use kalibri::{
    first_run::{self, Outcome},
    secret::Secret,
};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::common::{
    CLIENT, Call, Hashing, PASSWORD, audit_actions, auth_app, create_user, get_as, hasher,
    inventories_of, login, me, request, try_login,
};

const ENV_PASSWORD: &str = "the initial passphrase from env";
const NEW_PASSWORD: &str = "my own new long passphrase";

async fn start_with(pool: &PgPool, initial: Option<&str>, language: &str) -> Outcome {
    let initial = initial.map(|p| Secret::new(p.to_owned()));
    first_run::ensure_admin(pool, &hasher(Hashing::Cheap), initial.as_ref(), language)
        .await
        .unwrap()
}

async fn start(pool: &PgPool, initial: Option<&str>) -> Outcome {
    start_with(pool, initial, "de").await
}

/// A start that generated a password; returns it.
async fn start_generating(pool: &PgPool) -> String {
    match start(pool, None).await {
        Outcome::Generated { password } => password.expose().clone(),
        other => panic!("expected a generated password, got {other:?}"),
    }
}

async fn users(pool: &PgPool) -> Vec<(String, bool, bool)> {
    sqlx::query_as("SELECT username, is_admin, must_change_password FROM users ORDER BY username")
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn stored_hash(pool: &PgPool) -> String {
    sqlx::query_scalar("SELECT password_hash FROM users WHERE username = 'admin'")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn details_of(pool: &PgPool, action: &str) -> Value {
    sqlx::query_scalar("SELECT details FROM audit_log WHERE action = $1")
        .bind(action)
        .fetch_one(pool)
        .await
        .unwrap()
}

fn change_password(token: &str, current: &str, new: &str, username: Option<&str>) -> Call {
    let mut body = json!({ "current_password": current, "new_password": new });
    if let Some(name) = username {
        body["new_username"] = json!(name);
    }
    request(Method::POST, "/api/v1/me/password")
        .token(token)
        .json(&body)
}

fn send(method: Method, path: &str, token: &str, body: &Value) -> Call {
    request(method, path).token(token).json(body)
}

// ------------------------------------------------------------- admin creation

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_fresh_start_creates_exactly_one_admin_with_a_generated_password(pool: PgPool) {
    let password = start_generating(&pool).await;
    assert_eq!(password.chars().count(), 20);
    assert_eq!(users(&pool).await, [("admin".to_owned(), true, true)]);
    let admin: uuid::Uuid = sqlx::query_scalar("SELECT id FROM users")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(inventories_of(&pool, admin).await.len(), 1);
    let details = details_of(&pool, "first_run_admin_created").await;
    assert_eq!(
        details,
        json!({ "password": "generated", "default_language": "de" })
    );
    let hash = stored_hash(&pool).await;
    assert!(hash.starts_with("$argon2id$"), "never stored in plain text");
    assert!(!hash.contains(&password));

    let reply = try_login(&auth_app(pool.clone()), "admin", &password, CLIENT).await;
    reply.assert(StatusCode::OK);
    assert_eq!(reply.json["must_change_password"], true);
    assert_eq!(reply.json["is_admin"], true);
    assert_eq!(reply.json["setup_pending"], true);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_second_start_neither_creates_nor_resets_the_admin(pool: PgPool) {
    let password = start_generating(&pool).await;
    let hash = stored_hash(&pool).await;
    // With or without INITIAL_ADMIN_PASSWORD: the admin exists and keeps the password.
    for initial in [None, Some(ENV_PASSWORD)] {
        assert!(matches!(
            start(&pool, initial).await,
            Outcome::ChangePending
        ));
    }
    assert_eq!(users(&pool).await.len(), 1);
    assert_eq!(stored_hash(&pool).await, hash);
    let app = auth_app(pool.clone());
    try_login(&app, "admin", ENV_PASSWORD, CLIENT)
        .await
        .assert(StatusCode::UNAUTHORIZED);
    let token = login(&app, "admin", &password).await;

    // Once the password is the admin's own, a start has nothing to say.
    change_password(&token, &password, NEW_PASSWORD, None)
        .send(&app)
        .await
        .assert(StatusCode::NO_CONTENT);
    assert!(matches!(start(&pool, None).await, Outcome::Nothing));
    login(&app, "admin", NEW_PASSWORD).await;
    let created = audit_actions(&pool)
        .await
        .iter()
        .filter(|a| *a == "first_run_admin_created")
        .count();
    assert_eq!(created, 1);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn initial_admin_password_from_the_environment_is_used(pool: PgPool) {
    assert!(matches!(
        start(&pool, Some(ENV_PASSWORD)).await,
        Outcome::CreatedFromEnv
    ));
    assert_eq!(users(&pool).await, [("admin".to_owned(), true, true)]);
    assert!(!stored_hash(&pool).await.contains(ENV_PASSWORD));
    let reply = try_login(&auth_app(pool.clone()), "admin", ENV_PASSWORD, CLIENT).await;
    reply.assert(StatusCode::OK);
    assert_eq!(reply.json["must_change_password"], true);
    assert_eq!(
        details_of(&pool, "first_run_admin_created").await,
        json!({ "password": "environment", "default_language": "de" })
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_first_start_sets_the_default_language_and_later_ones_leave_it(pool: PgPool) {
    start_with(&pool, None, "en").await;
    let language = || async {
        sqlx::query_scalar::<_, String>("SELECT default_language FROM instance_settings")
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    assert_eq!(language().await, "en");
    start_with(&pool, None, "de").await;
    assert_eq!(language().await, "en", "the instance setting decides now");
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn concurrent_starts_create_exactly_one_admin(pool: PgPool) {
    let hasher = Arc::new(hasher(Hashing::Cheap));
    let mut starts = tokio::task::JoinSet::new();
    for _ in 0..6 {
        let pool = pool.clone();
        let hasher = Arc::clone(&hasher);
        starts.spawn(async move { first_run::ensure_admin(&pool, &hasher, None, "de").await });
    }
    let outcomes: Vec<Outcome> = starts
        .join_all()
        .await
        .into_iter()
        .map(Result::unwrap)
        .collect();
    let created = outcomes
        .iter()
        .filter(|o| matches!(o, Outcome::Generated { .. }))
        .count();
    let waited = outcomes
        .iter()
        .filter(|o| matches!(o, Outcome::ChangePending))
        .count();
    assert_eq!((created, waited), (1, 5), "{outcomes:?}");
    assert_eq!(users(&pool).await.len(), 1);
}

// ------------------------------------------------------------ the whole flow

/// Fresh database → `admin` must change the password → nothing but sign-out
/// and the password change → new password → the wizard → normal access.
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_whole_first_run_flow(pool: PgPool) {
    let password = start_generating(&pool).await;
    let app = auth_app(pool.clone());
    let token = login(&app, "admin", &password).await;
    // A second device of the same admin, signed in with the first password.
    let other = login(&app, "admin", &password).await;

    for (method, path) in [
        (Method::GET, "/api/v1/me"),
        (Method::GET, "/api/v1/me/sessions"),
        (Method::POST, "/api/v1/me/sessions/end-others"),
        (Method::GET, "/api/v1/admin/instance"),
        (Method::PUT, "/api/v1/admin/instance"),
        (Method::POST, "/api/v1/admin/setup/complete"),
    ] {
        let reply = send(method.clone(), path, &token, &json!({}))
            .send(&app)
            .await;
        reply.assert(StatusCode::FORBIDDEN);
        assert_eq!(reply.code(), "password_change_required", "{method} {path}");
    }

    let reply = change_password(&token, &password, NEW_PASSWORD, None)
        .send(&app)
        .await;
    reply.assert(StatusCode::NO_CONTENT);
    let renewed = reply.token().unwrap();
    for old in [&token, &other] {
        me(&app, old).await.assert(StatusCode::UNAUTHORIZED);
    }
    try_login(&app, "admin", &password, CLIENT)
        .await
        .assert(StatusCode::UNAUTHORIZED);
    let account = me(&app, &renewed).await;
    account.assert(StatusCode::OK);
    assert_eq!(account.json["must_change_password"], false);
    assert_eq!(account.json["setup_pending"], true);

    // The wizard.
    let before = get_as("/api/v1/admin/instance", &renewed).send(&app).await;
    before.assert(StatusCode::OK);
    assert_eq!(
        before.json,
        json!({
            "instance_name": "Kalibri",
            "default_language": "de",
            "setup_completed_at": null,
            "require_second_factor": true,
            "second_factor_off_by_environment": true,
            "oidc_enabled": false,
            "oidc_name": null,
            "password_login": "all"
        })
    );
    let saved = send(
        Method::PUT,
        "/api/v1/admin/instance",
        &renewed,
        &json!({ "instance_name": " Kalibri Muster ", "default_language": "en" }),
    )
    .send(&app)
    .await;
    saved.assert(StatusCode::OK);
    assert_eq!(saved.json["instance_name"], "Kalibri Muster");
    assert_eq!(saved.json["default_language"], "en");
    assert_eq!(saved.json["setup_completed_at"], Value::Null);

    // The wizard cannot be finished before the recovery kit is made and confirmed.
    let complete = || {
        send(
            Method::POST,
            "/api/v1/admin/setup/complete",
            &renewed,
            &json!({}),
        )
    };
    let early = complete().send(&app).await;
    early.assert(StatusCode::CONFLICT);
    assert_eq!(early.code(), "recovery_kit_unconfirmed");
    send(
        Method::POST,
        "/api/v1/admin/recovery-kit",
        &renewed,
        &json!({}),
    )
    .send(&app)
    .await
    .assert(StatusCode::CREATED);
    let unconfirmed = complete().send(&app).await;
    assert_eq!(unconfirmed.code(), "recovery_kit_unconfirmed");
    send(
        Method::POST,
        "/api/v1/admin/recovery-kit/confirm",
        &renewed,
        &json!({}),
    )
    .send(&app)
    .await
    .assert(StatusCode::OK);

    let done = send(
        Method::POST,
        "/api/v1/admin/setup/complete",
        &renewed,
        &json!({}),
    )
    .send(&app)
    .await;
    done.assert(StatusCode::OK);
    let completed_at = done.json["setup_completed_at"].as_str().unwrap().to_owned();
    let account = me(&app, &renewed).await;
    assert_eq!(account.json["setup_pending"], false);
    get_as("/api/v1/me/sessions", &renewed)
        .send(&app)
        .await
        .assert(StatusCode::OK);
    // Again: nothing changes.
    let again = send(
        Method::POST,
        "/api/v1/admin/setup/complete",
        &renewed,
        &json!({}),
    )
    .send(&app)
    .await;
    assert_eq!(again.json["setup_completed_at"], completed_at.as_str());

    let actions = audit_actions(&pool).await;
    assert_eq!(
        actions,
        [
            "first_run_admin_created",
            "login_succeeded",
            "login_succeeded",
            "password_changed",
            // The first password, tried once more above.
            "login_failed",
            "instance_settings_changed",
            "data_key_created",
            "recovery_kit_created",
            "recovery_kit_confirmed",
            "setup_completed",
        ]
    );
    assert_eq!(
        details_of(&pool, "password_changed").await,
        json!({ "forced": true, "other_sessions_ended": 1 })
    );
    assert_eq!(
        details_of(&pool, "instance_settings_changed").await,
        json!({ "instance_name": "Kalibri Muster", "default_language": "en" })
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_session_that_must_change_its_password_may_sign_out(pool: PgPool) {
    let password = start_generating(&pool).await;
    let app = auth_app(pool.clone());
    let token = login(&app, "admin", &password).await;
    request(Method::POST, "/api/v1/auth/logout")
        .token(&token)
        .send(&app)
        .await
        .assert(StatusCode::NO_CONTENT);
    me(&app, &token).await.assert(StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_admin_may_pick_another_username_with_the_new_password(pool: PgPool) {
    let password = start_generating(&pool).await;
    create_user(&pool, "taken", PASSWORD).await;
    let app = auth_app(pool.clone());
    let token = login(&app, "admin", &password).await;

    for (name, new, field, code) in [
        ("not valid!", NEW_PASSWORD, "new_username", "invalid"),
        ("Taken", NEW_PASSWORD, "new_username", "taken"),
        ("Max.Muster", "max.muster", "new_password", "too_short"),
        (
            "a-passphrase-name",
            "a-passphrase-name",
            "new_password",
            "same_as_username",
        ),
    ] {
        let reply = change_password(&token, &password, new, Some(name))
            .send(&app)
            .await;
        reply.assert(StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            reply.json["errors"],
            json!([{ "field": field, "code": code }]),
            "{name}"
        );
    }

    let reply = change_password(&token, &password, NEW_PASSWORD, Some(" Max.Muster "))
        .send(&app)
        .await;
    reply.assert(StatusCode::NO_CONTENT);
    let account = me(&app, &reply.token().unwrap()).await;
    assert_eq!(account.json["username"], "max.muster");
    assert_eq!(account.json["is_admin"], true);
    try_login(&app, "admin", NEW_PASSWORD, CLIENT)
        .await
        .assert(StatusCode::UNAUTHORIZED);
    login(&app, "MAX.muster", NEW_PASSWORD).await;
    assert_eq!(
        details_of(&pool, "username_changed").await,
        json!({ "from": "admin", "to": "max.muster" })
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn other_users_cannot_change_their_username(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let app = auth_app(pool.clone());
    let token = login(&app, "alice", PASSWORD).await;
    let reply = change_password(&token, PASSWORD, NEW_PASSWORD, Some("bob"))
        .send(&app)
        .await;
    reply.assert(StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        reply.json["errors"],
        json!([{ "field": "new_username", "code": "not_allowed" }])
    );
    // An empty name is no change.
    change_password(&token, PASSWORD, NEW_PASSWORD, Some(""))
        .send(&app)
        .await
        .assert(StatusCode::NO_CONTENT);
}

// ------------------------------------------------------------------- wizard

/// The admin after the forced change; returns the session token.
async fn finished_password_step(pool: &PgPool, app: &Router) -> String {
    let password = start_generating(pool).await;
    let token = login(app, "admin", &password).await;
    let reply = change_password(&token, &password, NEW_PASSWORD, None)
        .send(app)
        .await;
    reply.assert(StatusCode::NO_CONTENT);
    reply.token().unwrap()
}

/// The access test with a second user: the wizard's routes are the admin's.
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_wizard_endpoints_are_for_admins_only(pool: PgPool) {
    let app = auth_app(pool.clone());
    finished_password_step(&pool, &app).await;
    create_user(&pool, "alice", PASSWORD).await;
    let alice = login(&app, "alice", PASSWORD).await;
    let body = json!({ "instance_name": "Mine", "default_language": "en" });
    for (method, path) in [
        (Method::GET, "/api/v1/admin/instance"),
        (Method::PUT, "/api/v1/admin/instance"),
        (Method::POST, "/api/v1/admin/setup/complete"),
        (Method::GET, "/api/v1/admin/recovery-kit"),
        (Method::POST, "/api/v1/admin/recovery-kit"),
        (Method::POST, "/api/v1/admin/recovery-kit/confirm"),
    ] {
        let as_alice = send(method.clone(), path, &alice, &body).send(&app).await;
        as_alice.assert(StatusCode::FORBIDDEN);
        assert_eq!(as_alice.code(), "forbidden");
        request(method.clone(), path)
            .json(&body)
            .send(&app)
            .await
            .assert(StatusCode::UNAUTHORIZED);
    }
    let account = me(&app, &alice).await;
    assert_eq!(
        account.json["setup_pending"], false,
        "only admins see the wizard"
    );
    let (name, completed): (String, Option<time::OffsetDateTime>) =
        sqlx::query_as("SELECT instance_name, setup_completed_at FROM instance_settings")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(name, "Kalibri");
    assert!(completed.is_none());
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn instance_settings_are_validated(pool: PgPool) {
    let app = auth_app(pool.clone());
    let token = finished_password_step(&pool, &app).await;
    let put = |body: Value| send(Method::PUT, "/api/v1/admin/instance", &token, &body);
    let settings =
        |name: &str, language: &str| json!({ "instance_name": name, "default_language": language });

    let reply = put(settings("  ", "fr")).send(&app).await;
    reply.assert(StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        reply.json["errors"],
        json!([
            { "field": "instance_name", "code": "required" },
            { "field": "default_language", "code": "unsupported" },
        ]),
        "every problem at once"
    );
    for (body, field, code) in [
        (
            settings(&"x".repeat(101), "de"),
            "instance_name",
            "too_long",
        ),
        (settings("Tab\there", "de"), "instance_name", "invalid"),
        (settings("Ad\u{202e}min", "de"), "instance_name", "invalid"),
        (settings("Ok", ""), "default_language", "unsupported"),
        (settings("Ok", "DE"), "default_language", "unsupported"),
    ] {
        let reply = put(body).send(&app).await;
        reply.assert(StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            reply.json["errors"],
            json!([{ "field": field, "code": code }])
        );
    }
    // Unknown and missing fields are refused too.
    put(json!({ "instance_name": "Ok" }))
        .send(&app)
        .await
        .assert(StatusCode::UNPROCESSABLE_ENTITY);
    let mut extra = settings("Ok", "de");
    extra["setup_completed_at"] = json!("2026-12-27T00:00:00Z");
    put(extra)
        .send(&app)
        .await
        .assert(StatusCode::UNPROCESSABLE_ENTITY);

    let name = "x".repeat(100);
    let reply = put(settings(&format!(" {name} "), "de")).send(&app).await;
    reply.assert(StatusCode::OK);
    assert_eq!(reply.json["instance_name"], name.as_str());
    assert!(
        !audit_actions(&pool)
            .await
            .contains(&"setup_completed".to_owned())
    );
}
