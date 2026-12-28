//! The data key and the recovery kit (M1.1, security-and-privacy 3): the kit
//! needs an admin and the step-up and is audited without a secret; a new kit
//! replaces the old one; without the key file the data key stays closed until
//! the recovery code opens it; the `kalibri admin` key commands.

use std::{
    io::Write,
    os::unix::fs::PermissionsExt,
    process::{Command, Stdio},
};

use axum::{
    Router,
    http::{Method, StatusCode},
};
use kalibri::{
    admin_cli::{self, Error, KeyState, Recovered},
    keys,
};
use kalibri_crypto::{DataKey, Place, RecoveryCode, field};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{
    common::{
        CapturedLog, DATA_KEY, DATA_KEY_BYTES, PASSWORD, Reply, SECRET_KEY, audit_actions,
        auth_app, auth_app_with, create_user, get_as, login, request,
    },
    first_run_log::database_url,
};

const KIT: &str = "/api/v1/admin/recovery-kit";
const CONFIRM: &str = "/api/v1/admin/recovery-kit/confirm";
/// Another key file than the tests' `DATA_KEY`.
const OTHER_KEY_FILE: &[u8; 32] = b"kalibri-TEST-another-key-file-1!";

/// A made-up age identity file; too short to look like a real key.
const IDENTITY: &str =
    "# created: 2026-12-28T00:00:00Z\n# public key: age1demo\nAGE-SECRET-KEY-1DEMO-NOT-A-KEY\n";

async fn admin(pool: &PgPool, app: &Router) -> String {
    let id = create_user(pool, "admin", PASSWORD).await;
    sqlx::query("UPDATE users SET is_admin = true WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    login(app, "admin", PASSWORD).await
}

async fn post(app: &Router, path: &str, token: &str) -> Reply {
    request(Method::POST, path)
        .token(token)
        .json(&json!({}))
        .send(app)
        .await
}

async fn status(app: &Router, token: &str) -> Value {
    let reply = get_as(KIT, token).send(app).await;
    reply.assert(StatusCode::OK);
    reply.json
}

async fn slot(pool: &PgPool, kind: &str) -> Option<Vec<u8>> {
    sqlx::query_scalar("SELECT wrapped_key FROM key_slots WHERE kind = $1")
        .bind(kind)
        .fetch_optional(pool)
        .await
        .unwrap()
}

async fn details(pool: &PgPool, action: &str) -> Vec<Value> {
    sqlx::query_scalar("SELECT details FROM audit_log WHERE action = $1 ORDER BY at, id")
        .bind(action)
        .fetch_all(pool)
        .await
        .unwrap()
}

/// The data key behind the `file` slot, opened with the tests' key file.
async fn data_key(pool: &PgPool) -> DataKey {
    let wrapped = slot(pool, "file").await.expect("a file slot");
    field::unwrap_with_key_file(&wrapped, DATA_KEY_BYTES).expect("the key file opens it")
}

/// The same data key: one opens what the other sealed.
fn same_key(a: &DataKey, b: &DataKey) -> bool {
    let place = Place {
        table: "items",
        column: "serial_number_enc",
        row: [1; 16],
        inventory: [2; 16],
    };
    let sealed = a.field_keys().encrypt(&place, "DEMO-0001");
    b.field_keys().decrypt(&place, &sealed).is_some()
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_kit_needs_the_step_up_and_is_audited_without_a_secret(pool: PgPool) {
    let app = auth_app(pool.clone());
    let token = admin(&pool, &app).await;
    sqlx::query("UPDATE sessions SET authenticated_at = now() - interval '11 minutes'")
        .execute(&pool)
        .await
        .unwrap();
    let refused = post(&app, KIT, &token).await;
    refused.assert(StatusCode::FORBIDDEN);
    assert_eq!(refused.code(), "step_up_required");
    assert!(slot(&pool, "recovery").await.is_none());
    // Reading the state needs no step-up and holds no secret.
    assert_eq!(
        status(&app, &token).await,
        json!({
            "data_key_available": true,
            "created_at": null,
            "confirmed_at": null,
            "backup_identity_on_server": false
        })
    );

    request(Method::POST, "/api/v1/me/step-up")
        .token(&token)
        .json(&json!({ "password": PASSWORD }))
        .send(&app)
        .await
        .assert(StatusCode::NO_CONTENT);
    let log = CapturedLog::start();
    let kit = post(&app, KIT, &token).await;
    kit.assert(StatusCode::CREATED);
    let code = kit.json["recovery_code"].as_str().unwrap().to_owned();
    assert_eq!(code.len(), 39, "{code}");
    assert_eq!(kit.json["backup_identity"], Value::Null);
    assert_eq!(kit.json["instance_name"], "Kalibri");
    assert_eq!(kit.json["public_url"], crate::common::PUBLIC_URL);
    assert_eq!(kit.headers["cache-control"], "no-store");

    // The code opens the recovery slot, which holds the data key of the file slot.
    let wrapped = slot(&pool, "recovery").await.unwrap();
    let opened =
        field::unwrap_with_recovery_code(&wrapped, &RecoveryCode::parse(&code).unwrap()).unwrap();
    assert!(same_key(&opened, &data_key(&pool).await));

    // Stored, logged and audited nowhere in clear.
    let state = status(&app, &token).await;
    assert!(state["created_at"].is_string());
    assert_eq!(state["confirmed_at"], Value::Null);
    let compact = code.replace('-', "");
    assert!(!log.text().contains(&code) && !log.text().contains(&compact));
    let everything: Vec<String> =
        sqlx::query_scalar("SELECT concat_ws(' ', action, target, details::text) FROM audit_log")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert!(
        everything
            .iter()
            .all(|row| !row.contains(&compact) && !row.contains(&code))
    );
    let slots: Vec<String> = sqlx::query_scalar(
        "SELECT concat_ws(' ', kind, encode(wrapped_key, 'escape'), params::text) FROM key_slots",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(slots.iter().all(|row| !row.contains(&compact)));
    assert_eq!(
        details(&pool, "recovery_kit_created").await,
        [json!({ "backup_key_included": false, "replaced": false })]
    );
    assert_eq!(details(&pool, "data_key_created").await, [json!({})]);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_new_kit_replaces_the_old_one_and_is_confirmed_again(pool: PgPool) {
    let app = auth_app(pool.clone());
    let token = admin(&pool, &app).await;
    let missing = post(&app, CONFIRM, &token).await;
    missing.assert(StatusCode::CONFLICT);
    assert_eq!(missing.code(), "recovery_kit_missing");

    let first = post(&app, KIT, &token).await.json["recovery_code"]
        .as_str()
        .unwrap()
        .to_owned();
    let confirmed = post(&app, CONFIRM, &token).await;
    confirmed.assert(StatusCode::OK);
    let at = confirmed.json["confirmed_at"].as_str().unwrap().to_owned();
    // Again: nothing changes, one audit entry.
    let again = post(&app, CONFIRM, &token).await;
    assert_eq!(again.json["confirmed_at"], at.as_str());
    assert_eq!(details(&pool, "recovery_kit_confirmed").await.len(), 1);

    let second = post(&app, KIT, &token).await.json["recovery_code"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(first, second);
    assert_eq!(status(&app, &token).await["confirmed_at"], Value::Null);
    let wrapped = slot(&pool, "recovery").await.unwrap();
    let parse = |code: &str| RecoveryCode::parse(code).unwrap();
    assert!(field::unwrap_with_recovery_code(&wrapped, &parse(&first)).is_none());
    assert!(field::unwrap_with_recovery_code(&wrapped, &parse(&second)).is_some());
    assert_eq!(
        details(&pool, "recovery_kit_created").await,
        [
            json!({ "backup_key_included": false, "replaced": false }),
            json!({ "backup_key_included": false, "replaced": true })
        ]
    );
    // One data key, made once.
    assert_eq!(details(&pool, "data_key_created").await.len(), 1);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM key_slots")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 2);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_kit_carries_the_backup_key_while_its_file_is_on_the_server(pool: PgPool) {
    let dir = TempDir::new();
    let path = dir.path().to_str().unwrap().to_owned();
    std::fs::write(dir.path().join("backup_identity"), IDENTITY).unwrap();
    let app = auth_app_with(pool.clone(), &[("SECRETS_DIR", path.as_str())]);
    let token = admin(&pool, &app).await;
    assert_eq!(
        status(&app, &token).await["backup_identity_on_server"],
        true
    );
    let kit = post(&app, KIT, &token).await;
    kit.assert(StatusCode::CREATED);
    assert_eq!(kit.json["backup_identity"], IDENTITY);

    // Deleted from the server once stored, as the kit asks.
    std::fs::remove_file(dir.path().join("backup_identity")).unwrap();
    assert_eq!(
        status(&app, &token).await["backup_identity_on_server"],
        false
    );
    let kit = post(&app, KIT, &token).await;
    assert_eq!(kit.json["backup_identity"], Value::Null);
    assert_eq!(
        details(&pool, "recovery_kit_created").await,
        [
            json!({ "backup_key_included": true, "replaced": false }),
            json!({ "backup_key_included": false, "replaced": true })
        ]
    );
    // The key file came from DATA_KEY: nothing was written to the folder.
    assert!(!dir.path().join("data_key").exists());
}

/// A restore without `secrets/data_key`: the slots are back, the key file is
/// another. The app runs, the data key stays closed, no kit can be made; the
/// recovery code opens it again without a restart.
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn without_the_key_file_the_data_key_stays_closed_until_the_recovery_code(pool: PgPool) {
    let before = DataKey::generate();
    let code = RecoveryCode::generate();
    sqlx::query("INSERT INTO key_slots (kind, wrapped_key) VALUES ('file', $1), ('recovery', $2)")
        .bind(field::wrap_with_key_file(&before, OTHER_KEY_FILE))
        .bind(field::wrap_with_recovery_code(&before, &code))
        .execute(&pool)
        .await
        .unwrap();
    let app = auth_app(pool.clone());
    let token = admin(&pool, &app).await;
    assert_eq!(status(&app, &token).await["data_key_available"], false);
    let refused = post(&app, KIT, &token).await;
    refused.assert(StatusCode::CONFLICT);
    assert_eq!(refused.code(), "data_key_unavailable");
    // No new data key pushes the old one aside.
    assert_eq!(
        details(&pool, "data_key_created").await,
        Vec::<Value>::new()
    );
    assert_eq!(
        admin_cli::key_state(&pool, DATA_KEY_BYTES).await.unwrap(),
        KeyState::DoesNotOpen
    );

    assert!(matches!(
        admin_cli::recover_data_key(&pool, DATA_KEY_BYTES, &RecoveryCode::generate()).await,
        Err(Error::WrongCode)
    ));
    assert_eq!(
        admin_cli::recover_data_key(&pool, DATA_KEY_BYTES, &code)
            .await
            .unwrap(),
        Recovered::Rewrapped
    );
    assert!(same_key(&before, &data_key(&pool).await));
    // The running app opens it at the next use.
    assert_eq!(status(&app, &token).await["data_key_available"], true);
    post(&app, KIT, &token).await.assert(StatusCode::CREATED);
    let wrapped = slot(&pool, "recovery").await.unwrap();
    assert!(
        field::unwrap_with_recovery_code(&wrapped, &code).is_none(),
        "a new kit replaced it"
    );
    assert_eq!(
        details(&pool, "data_key_recovered").await,
        [json!({ "via": "cli" })]
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_recovery_code_is_checked_without_a_change_when_the_key_file_opens(pool: PgPool) {
    let data_key = keys::open_or_create(&pool, DATA_KEY_BYTES).await.unwrap();
    let code = RecoveryCode::generate();
    sqlx::query("INSERT INTO key_slots (kind, wrapped_key) VALUES ('recovery', $1)")
        .bind(field::wrap_with_recovery_code(&data_key, &code))
        .execute(&pool)
        .await
        .unwrap();
    let file_before = slot(&pool, "file").await;
    assert_eq!(
        admin_cli::recover_data_key(&pool, DATA_KEY_BYTES, &code)
            .await
            .unwrap(),
        Recovered::CodeChecked
    );
    assert_eq!(slot(&pool, "file").await, file_before);
    assert_eq!(
        details(&pool, "data_key_recovered").await,
        Vec::<Value>::new()
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_data_key_is_made_once_also_by_instances_starting_together(pool: PgPool) {
    let (a, b, c) = tokio::join!(
        keys::open_or_create(&pool, DATA_KEY_BYTES),
        keys::open_or_create(&pool, DATA_KEY_BYTES),
        keys::open_or_create(&pool, DATA_KEY_BYTES),
    );
    let (a, b, c) = (a.unwrap(), b.unwrap(), c.unwrap());
    assert!(same_key(&a, &b) && same_key(&b, &c));
    assert_eq!(details(&pool, "data_key_created").await.len(), 1);
    // Another key file: closed, and no second data key.
    assert!(matches!(
        keys::open_or_create(&pool, OTHER_KEY_FILE).await,
        Err(keys::KeyError::Unavailable)
    ));
    // Only a recovery slot left (made by hand): no new data key either.
    sqlx::query("DELETE FROM key_slots WHERE kind = 'file'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO key_slots (kind, wrapped_key) VALUES ('recovery', $1)")
        .bind(field::wrap_with_recovery_code(
            &a,
            &RecoveryCode::generate(),
        ))
        .execute(&pool)
        .await
        .unwrap();
    assert!(matches!(
        keys::open_or_create(&pool, DATA_KEY_BYTES).await,
        Err(keys::KeyError::Unavailable)
    ));
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn rotating_the_key_file_rewraps_the_same_data_key(pool: PgPool) {
    let dir = TempDir::new();
    let path = dir.path().join("data_key");
    std::fs::write(&path, format!("{DATA_KEY}\n")).unwrap();
    let before = keys::open_or_create(&pool, DATA_KEY_BYTES).await.unwrap();

    admin_cli::rotate_key_file(&pool, DATA_KEY_BYTES, &path)
        .await
        .unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert_ne!(text.trim(), DATA_KEY);
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert!(!dir.path().join("data_key.new").exists());
    let new_key: [u8; 32] = base64_decode(text.trim()).try_into().unwrap();
    let wrapped = slot(&pool, "file").await.unwrap();
    assert!(field::unwrap_with_key_file(&wrapped, DATA_KEY_BYTES).is_none());
    assert!(same_key(
        &before,
        &field::unwrap_with_key_file(&wrapped, &new_key).unwrap()
    ));
    assert_eq!(
        details(&pool, "key_file_rotated").await,
        [json!({ "via": "cli" })]
    );

    // The old key file opens nothing any more: refused, and no file is left behind.
    assert!(matches!(
        admin_cli::rotate_key_file(&pool, DATA_KEY_BYTES, &path).await,
        Err(Error::KeyFileDoesNotOpen)
    ));
    assert!(!dir.path().join("data_key.new").exists());
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_lost_data_key_is_replaced_only_when_it_is_lost(pool: PgPool) {
    let old = keys::open_or_create(&pool, OTHER_KEY_FILE).await.unwrap();
    sqlx::query(
        "INSERT INTO key_slots (kind, wrapped_key, confirmed_at) VALUES ('recovery', $1, now())",
    )
    .bind(field::wrap_with_recovery_code(
        &old,
        &RecoveryCode::generate(),
    ))
    .execute(&pool)
    .await
    .unwrap();
    // The key file that opens it: nothing is lost, nothing changes.
    assert!(matches!(
        admin_cli::replace_lost_data_key(&pool, OTHER_KEY_FILE).await,
        Err(Error::DataKeyNotLost)
    ));
    assert_eq!(details(&pool, "data_key_replaced").await.len(), 0);

    assert_eq!(
        admin_cli::replace_lost_data_key(&pool, DATA_KEY_BYTES)
            .await
            .unwrap(),
        2
    );
    let new = data_key(&pool).await;
    assert!(!same_key(&old, &new));
    assert!(
        slot(&pool, "recovery").await.is_none(),
        "the old kit is void"
    );
    assert_eq!(
        details(&pool, "data_key_replaced").await,
        [json!({ "via": "cli", "slots_removed": 2 })]
    );
    // The wizard's check sees no confirmed kit any more.
    let app = auth_app(pool.clone());
    let token = admin(&pool, &app).await;
    let state = status(&app, &token).await;
    assert_eq!(state["data_key_available"], true);
    assert_eq!(state["created_at"], Value::Null);
}

/// The binary, as the wiki tells the operator to run it: no key and no code on
/// the terminal, the code from standard input.
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_binary_reports_and_recovers_the_data_key(pool: PgPool) {
    let data_key = DataKey::generate();
    let code = RecoveryCode::generate();
    sqlx::query("INSERT INTO key_slots (kind, wrapped_key) VALUES ('file', $1), ('recovery', $2)")
        .bind(field::wrap_with_key_file(&data_key, OTHER_KEY_FILE))
        .bind(field::wrap_with_recovery_code(&data_key, &code))
        .execute(&pool)
        .await
        .unwrap();
    let run = |args: &[&str], stdin: &str| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_kalibri"))
            .arg("admin")
            .args(args)
            .env_clear()
            .env("DATABASE_URL", database_url(&pool))
            .env("SECRET_KEY", SECRET_KEY)
            .env("DATA_KEY", DATA_KEY)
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
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(!text.contains(DATA_KEY), "{text}");
        assert!(!text.contains(code.to_text().as_str()), "{text}");
        (output.status.success(), text)
    };

    let (ok, text) = run(&["key-status"], "");
    assert!(ok, "{text}");
    assert!(text.contains("DOES NOT open"), "{text}");
    assert!(text.contains("environment variable DATA_KEY"), "{text}");
    assert!(text.contains("Recovery kit: made"), "{text}");
    assert!(text.contains("not confirmed yet"), "{text}");

    let (ok, text) = run(
        &["recover-data-key"],
        "ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ-ZZZZ\n",
    );
    assert!(!ok);
    assert!(text.contains("does not open the data key"), "{text}");
    let (ok, text) = run(&["recover-data-key"], "");
    assert!(!ok);
    assert!(text.contains("no recovery code"), "{text}");

    let typed = format!("{}\n", code.to_text().to_lowercase());
    let (ok, text) = run(&["recover-data-key"], &typed);
    assert!(ok, "{text}");
    assert!(text.contains("opened the data key"), "{text}");
    let (ok, text) = run(&["key-status"], "");
    assert!(ok && text.contains("Data key: opens"), "{text}");
    // The kit file as it is, as the wiki says (`... recover-data-key < recovery-kit-....txt`).
    let kit = format!(
        "# Kalibri: Wiederherstellungs-Kit\n#\n# {} {}\n# ...\nAGE-SECRET-KEY-1DEMO-NOT-A-KEY\n",
        admin_cli::RECOVERY_KEY_MARKER,
        code.to_text().as_str()
    );
    let (ok, text) = run(&["recover-data-key"], &kit);
    assert!(ok && text.contains("The recovery code is right"), "{text}");

    // With the key in the environment there is no file to rotate.
    let (ok, text) = run(&["rotate-key-file"], "");
    assert!(!ok);
    assert!(
        text.contains("DATA_KEY is set in the environment"),
        "{text}"
    );
    // Without --confirm nothing is replaced.
    let (ok, text) = run(&["replace-lost-data-key"], "");
    assert!(!ok);
    assert!(text.contains("--confirm"), "{text}");
    let (ok, text) = run(&["replace-lost-data-key", "--confirm"], "");
    assert!(!ok);
    assert!(text.contains("nothing is lost"), "{text}");
    assert_eq!(
        audit_actions(&pool).await,
        ["data_key_recovered"],
        "only the recovery changed something"
    );
}

fn base64_decode(text: &str) -> Vec<u8> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(text)
        .unwrap()
}

/// A new, empty directory for one test; removed when dropped.
struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new() -> Self {
        let mut random = [0_u8; 8];
        rand::fill(&mut random);
        let path =
            std::env::temp_dir().join(format!("kalibri-kit-{:016x}", u64::from_le_bytes(random)));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
