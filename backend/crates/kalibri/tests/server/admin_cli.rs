//! `kalibri admin ...`, ported from Gefuel: the commands as library calls (with
//! the cheap test hasher), and the binary itself against the test database (it
//! hashes with the real parameters).

use std::{
    io::Write,
    process::{Command, Stdio},
};

use axum::http::StatusCode;
use kalibri::{
    admin_cli::{self, Error},
    secret::Secret,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    common::{CLIENT, Hashing, PASSWORD, auth_app, create_user, hasher, login, me, try_login},
    first_run_log::database_url,
};

const RESET_TO: &str = "an operator chosen passphrase";

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn reset_password_ends_sessions_lifts_pauses_and_audits(pool: PgPool) {
    let id = create_user(&pool, "alice", PASSWORD).await;
    let bob = create_user(&pool, "bob", PASSWORD).await;
    let app = auth_app(pool.clone());
    let phone = login(&app, "alice", PASSWORD).await;
    let laptop = login(&app, "alice", PASSWORD).await;
    let bobs = login(&app, "bob", PASSWORD).await;
    // Paused after wrong guesses from another network.
    for _ in 0..5 {
        try_login(&app, "alice", "a wrong guess", "203.0.113.9")
            .await
            .assert(StatusCode::UNAUTHORIZED);
    }
    try_login(&app, "alice", PASSWORD, "203.0.113.9")
        .await
        .assert(StatusCode::TOO_MANY_REQUESTS);

    let reset = admin_cli::reset_password(&pool, &hasher(Hashing::Cheap), "Alice", None)
        .await
        .unwrap();
    assert_eq!(reset.username, "alice");
    assert_eq!(reset.sessions_ended, 2);
    let generated = reset.generated.unwrap().expose().clone();
    assert_eq!(generated.chars().count(), 20);

    for token in [&phone, &laptop] {
        me(&app, token).await.assert(StatusCode::UNAUTHORIZED);
    }
    // Bob is not touched.
    me(&app, &bobs).await.assert(StatusCode::OK);
    try_login(&app, "alice", PASSWORD, CLIENT)
        .await
        .assert(StatusCode::UNAUTHORIZED);
    // The pause is lifted, and the new password must be changed.
    let reply = try_login(&app, "alice", &generated, "203.0.113.9").await;
    reply.assert(StatusCode::OK);
    assert_eq!(reply.json["must_change_password"], true);

    let (actor, target, details): (Option<Uuid>, Option<String>, Value) = sqlx::query_as(
        "SELECT user_id, target, details FROM audit_log WHERE action = 'password_reset'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((actor, target), (None, Some(format!("user:{id}"))));
    assert_eq!(details, json!({ "via": "cli", "sessions_ended": 2 }));
    assert!(!details.to_string().contains(&generated));
    assert_ne!(id, bob);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn reset_password_takes_a_given_password_under_the_rules(pool: PgPool) {
    create_user(&pool, "bob", PASSWORD).await;
    let hasher = hasher(Hashing::Cheap);
    let given = |p: &str| Some(Secret::new(p.to_owned()));
    for (password, expected) in [
        ("short", "fewer than 12 characters"),
        ("password1234", "a common password"),
    ] {
        let error = admin_cli::reset_password(&pool, &hasher, "bob", given(password))
            .await
            .unwrap_err();
        assert!(matches!(error, Error::Refused(_)));
        assert!(error.to_string().contains(expected), "{error}");
    }
    let reset = admin_cli::reset_password(&pool, &hasher, "bob", given(RESET_TO))
        .await
        .unwrap();
    assert!(reset.generated.is_none());
    login(&auth_app(pool.clone()), "bob", RESET_TO).await;

    for unknown in ["nobody", "not a name!"] {
        assert!(matches!(
            admin_cli::reset_password(&pool, &hasher, unknown, None).await,
            Err(Error::UnknownUser(_))
        ));
    }
}

fn kalibri_admin(pool: &PgPool, args: &[&str], stdin: &str) -> (bool, String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_kalibri"))
        .arg("admin")
        .args(args)
        .env_clear()
        .env("DATABASE_URL", database_url(pool))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_binary_resets_one_user_and_tells_nothing_about_others(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    create_user(&pool, "carol-the-admin", PASSWORD).await;
    let app = auth_app(pool.clone());
    let session = login(&app, "alice", PASSWORD).await;

    let (ok, stdout, stderr) = kalibri_admin(&pool, &["reset-password", "alice"], "");
    assert!(ok, "{stderr}");
    let generated = stdout
        .lines()
        .find_map(|line| {
            line.strip_prefix("New password (shown only here, not in the server log): ")
        })
        .expect("the generated password is shown")
        .to_owned();
    assert!(stdout.contains("1 session(s) ended"), "{stdout}");
    assert!(!stdout.contains("carol") && !stderr.contains("carol"));
    me(&app, &session).await.assert(StatusCode::UNAUTHORIZED);
    login(&app, "alice", &generated).await;

    let (ok, stdout, stderr) = kalibri_admin(
        &pool,
        &["reset-password", "alice", "--password-stdin"],
        &format!("{RESET_TO}\n"),
    );
    assert!(ok, "{stderr}");
    assert!(!stdout.contains(RESET_TO), "a given password is not echoed");
    login(&app, "alice", RESET_TO).await;

    let (ok, _, stderr) = kalibri_admin(&pool, &["reset-password", "nobody"], "");
    assert!(!ok);
    assert!(stderr.contains("there is no user \"nobody\""), "{stderr}");
    assert!(!stderr.contains("carol"));

    let (ok, stdout, _) = kalibri_admin(&pool, &["help"], "");
    assert!(ok);
    assert!(stdout.contains("reset-password <user>"), "{stdout}");

    let (ok, _, stderr) = kalibri_admin(&pool, &["delete-everything"], "");
    assert!(!ok);
    assert!(stderr.contains("Usage: kalibri admin"));
}

#[test]
fn the_binary_needs_a_database_url_and_never_prints_it() {
    let output = Command::new(env!("CARGO_BIN_EXE_kalibri"))
        .args(["admin", "reset-password", "alice"])
        .env_clear()
        .env("DATABASE_URL", "mysql://user:s3cret@host/db")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("DATABASE_URL"), "{stderr}");
    assert!(!stderr.contains("s3cret"));
}

/// Wrong-code reservations and failures counted for the user's TOTP.
async fn code_failures(pool: &PgPool, user: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM login_failures \
         WHERE username_hash = sha256(convert_to('totp:' || $1::text, 'UTF8'))",
    )
    .bind(user)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn reset_totp_removes_the_factor_ends_sessions_lifts_pauses_and_audits(pool: PgPool) {
    use crate::second_factor::{Enrolled, app_with, enrol, password_step, wrong_code};

    let alice = create_user(&pool, "alice", PASSWORD).await;
    create_user(&pool, "bob", PASSWORD).await;
    let (app, clock) = app_with(&pool, &[("REQUIRE_SECOND_FACTOR", "")]);
    let session = login(&app, "alice", PASSWORD).await;
    let Enrolled { secret, .. } = enrol(&app, &clock, &session).await;
    let bob = login(&app, "bob", PASSWORD).await;
    let pending = password_step(&app, "alice").await;
    let wrong = crate::common::request(axum::http::Method::POST, "/api/v1/auth/totp")
        .token(&pending)
        .json(&json!({ "code": wrong_code(&secret, &clock) }))
        .send(&app)
        .await;
    wrong.assert(StatusCode::UNPROCESSABLE_ENTITY);
    assert!(code_failures(&pool, alice).await > 0);

    let (ok, stdout, stderr) = kalibri_admin(&pool, &["reset-totp", "Alice"], "");
    assert!(ok, "{stderr}");
    assert!(stdout.contains("2 session(s) ended"), "{stdout}");
    assert!(!stdout.contains("bob") && !stderr.contains("bob"));
    assert_eq!(code_failures(&pool, alice).await, 0);
    me(&app, &session).await.assert(StatusCode::UNAUTHORIZED);
    me(&app, &bob).await.assert(StatusCode::OK);
    let audit: Vec<(String, Value)> =
        sqlx::query_as("SELECT action, details FROM audit_log WHERE action = 'totp_reset'")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].1["via"], "cli");

    // The password alone signs in again; the required factor is set up anew.
    let reply = try_login(&app, "alice", PASSWORD, CLIENT).await;
    reply.assert(StatusCode::OK);
    let account = me(&app, &reply.token().unwrap()).await;
    assert_eq!(account.json["second_factor_enabled"], false);
    assert_eq!(account.json["second_factor_setup_required"], true);

    // Nothing to remove: said so, no audit entry, still exit 0.
    let (ok, stdout, _) = kalibri_admin(&pool, &["reset-totp", "bob"], "");
    assert!(ok);
    assert!(stdout.contains("has no second factor"), "{stdout}");
    let (ok, _, stderr) = kalibri_admin(&pool, &["reset-totp", "nobody"], "");
    assert!(!ok);
    assert!(stderr.contains("there is no user \"nobody\""), "{stderr}");
    let (_, stdout, _) = kalibri_admin(&pool, &["help"], "");
    assert!(stdout.contains("reset-totp <user>"), "{stdout}");
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn list_users_shows_every_account_and_no_secret(pool: PgPool) {
    let admin = create_user(&pool, "anna", PASSWORD).await;
    let off = create_user(&pool, "ben", PASSWORD).await;
    let sso = create_user(&pool, "cleo", PASSWORD).await;
    let session = login(&auth_app(pool.clone()), "anna", PASSWORD).await;
    for sql in [
        "UPDATE users SET is_admin = true, email = 'anna@example.org', display_name = 'Anna Demo',
             last_active_at = '2026-03-04 23:30:00+00' WHERE id = $1",
        "INSERT INTO totp_credentials (user_id, secret_enc, confirmed_at)
         VALUES ($1, decode(repeat('ab', 42), 'hex'), now())",
    ] {
        sqlx::query(sql).bind(admin).execute(&pool).await.unwrap();
    }
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1")
        .bind(off)
        .execute(&pool)
        .await
        .unwrap();
    for sql in [
        "UPDATE users SET password_hash = NULL WHERE id = $1",
        "INSERT INTO auth_identities (user_id, issuer, subject, display_label)
         VALUES ($1, 'https://id.example.org', 'subject-1234', 'cleo@example.org')",
    ] {
        sqlx::query(sql).bind(sso).execute(&pool).await.unwrap();
    }
    let hash: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(admin)
        .fetch_one(&pool)
        .await
        .unwrap();

    let (ok, stdout, stderr) = kalibri_admin(&pool, &["list-users"], "");
    assert!(ok, "{stderr}");
    // The whole output: nothing but these facts.
    assert_eq!(
        stdout,
        "\"anna\"  display name: \"Anna Demo\"  admin: yes  disabled: no  \
         sign-in: password, second factor  last active: 2026-03-04\n\
         \"ben\"  display name: \"ben\"  admin: no  disabled: yes  \
         sign-in: password  last active: never\n\
         \"cleo\"  display name: \"cleo\"  admin: no  disabled: no  \
         sign-in: provider linked  last active: never\n"
    );
    let database = database_url(&pool);
    for secret in [hash.as_str(), &session, &database, "argon2", "example.org"] {
        assert!(!stdout.contains(secret) && !stderr.contains(secret));
    }
    let (_, stdout, _) = kalibri_admin(&pool, &["help"], "");
    assert!(stdout.contains("list-users"), "{stdout}");
}
