//! `kalibri admin ...`: break-glass commands for whoever controls the host,
//! ported from Gefuel. They run inside the container
//! (`docker compose exec app /app/kalibri admin ...`), connect with `DATABASE_URL`
//! and print nothing about other users, except `list-users`: the account
//! facts the admin user list shows, never a secret or an e-mail address.
//!
//! The data key commands (M1.1; `rotate-data-key` M1.5) also read the key file as the server does
//! (`DATA_KEY`, else `SECRETS_DIR/data_key`; never made here). They print no
//! key and no code.

use std::{
    fs,
    io::{BufRead, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::ExitCode,
    str::FromStr,
};

use kalibri_crypto::{DataKey, RecoveryCode, field};

use serde_json::json;
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use time::UtcOffset;

use crate::{
    auth::{
        PasswordLogin,
        password::{self, Hasher, Rejected},
        throttle::{totp_hash, user_hash, username_hash},
        username,
    },
    config::{self, SECRET_KEY_BYTES},
    db::{self, audit::Action, key_slots},
    error::ApiError,
    secret::Secret,
    secrets_dir::Source,
    sensitive,
};

pub const USAGE: &str = "\
Usage: kalibri admin <command>

Commands
  list-users
      Lists every account: username, display name, admin, disabled, sign-in
      methods and the day it was last active (UTC). Changes nothing.
  reset-password <user> [--password-stdin]
      Gives <user> a new password that must be changed at the next sign-in,
      ends all of their sessions and lifts their sign-in pauses. Without
      --password-stdin a random password is generated and shown here (never
      in the server log); with it, the first line of standard input is used.
  reset-totp <user>
      Removes the second factor (TOTP and recovery codes) of <user>, ends all
      of their sessions and lifts the pauses from wrong codes. While the
      instance requires a second factor, they set up a new one at the next
      sign-in. Also the way back after SECRET_KEY was changed or lost.
  enable-password-login
      Lets everyone use the password form again (instance setting
      password_login = all), for when it was limited to admins (break-glass)
      and nobody can get in through single sign-on.
  key-status
      Says whether the key file opens the data key and whether there is a
      recovery kit (made, confirmed). Changes nothing.
  recover-data-key
      Reads the recovery code from standard input (the kit file as it is, or
      the code typed on the first line) and wraps the data key for the current key file again
      (after a restore without secrets/data_key, or a new DATA_KEY). When the
      key file opens it already, only checks the code. The app needs no
      restart.
  rotate-key-file
      Writes a new secrets/data_key and wraps the data key for it; the stored
      values stay as they are. Not with DATA_KEY set in the environment: put
      the new value there, then use recover-data-key.
  rotate-data-key
      Makes a new data key and encrypts every sensitive field again with it,
      all in one transaction (nothing changes if anything fails). Only while
      the app is stopped: docker compose stop app, then
      docker compose run --rm --no-deps app admin rotate-data-key, then
      docker compose up -d. The recovery kit opens the old data key only, so
      it is removed: make a new one in the app (Übersicht → Sicherheit).
  replace-lost-data-key --confirm
      Only when neither the key file nor the recovery code opens the data key
      any more: makes a new one. The sensitive fields stored so far stay
      unreadable for good; the recovery kit is void (make a new one).
  demo-seed <user>
      Fills the inventory of <user> with invented demo data (items with
      accessories, a borrowed and a sold weapon, ammunition with numbered
      boxes and movements, shooting sessions; every serial number starts with
      DEMO-), to try the app or take screenshots. Refuses an inventory that
      holds anything already (items, ammunition, purchases, sessions or an
      import, also in the trash).
  help
      Shows this text.

Needs DATABASE_URL (set in the app container).";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    ListUsers,
    ResetPassword { user: String, from_stdin: bool },
    ResetTotp { user: String },
    EnablePasswordLogin,
    KeyStatus,
    RecoverDataKey,
    RotateKeyFile,
    RotateDataKey,
    ReplaceLostDataKey { confirmed: bool },
    DemoSeed { user: String },
    Help,
}

impl Command {
    /// The arguments after `admin`.
    pub fn parse(args: &[String]) -> Result<Self, String> {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        match args.as_slice() {
            ["list-users"] => Ok(Self::ListUsers),
            ["reset-password", user] if !user.starts_with('-') => Ok(Self::ResetPassword {
                user: (*user).to_owned(),
                from_stdin: false,
            }),
            ["reset-password", user, "--password-stdin"]
            | ["reset-password", "--password-stdin", user]
                if !user.starts_with('-') =>
            {
                Ok(Self::ResetPassword {
                    user: (*user).to_owned(),
                    from_stdin: true,
                })
            }
            ["reset-totp", user] if !user.starts_with('-') => Ok(Self::ResetTotp {
                user: (*user).to_owned(),
            }),
            ["enable-password-login"] => Ok(Self::EnablePasswordLogin),
            ["key-status"] => Ok(Self::KeyStatus),
            ["recover-data-key"] => Ok(Self::RecoverDataKey),
            ["rotate-key-file"] => Ok(Self::RotateKeyFile),
            ["rotate-data-key"] => Ok(Self::RotateDataKey),
            ["replace-lost-data-key"] => Ok(Self::ReplaceLostDataKey { confirmed: false }),
            ["replace-lost-data-key", "--confirm"] => {
                Ok(Self::ReplaceLostDataKey { confirmed: true })
            }
            ["demo-seed", user] if !user.starts_with('-') => Ok(Self::DemoSeed {
                user: (*user).to_owned(),
            }),
            [] | ["help" | "-h" | "--help"] => Ok(Self::Help),
            _ => Err(USAGE.to_owned()),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("there is no user {0:?}")]
    UnknownUser(String),
    #[error("the new password is refused: {}", describe(*.0))]
    Refused(Rejected),
    #[error("no password on standard input")]
    NoInput,
    #[error("database: {}", db::error_for_log(.0))]
    Database(#[from] sqlx::Error),
    #[error("password hashing: {0}")]
    Hashing(#[from] ApiError),
    #[error("DATA_KEY: {0}")]
    KeyFile(String),
    #[error("there is no data key yet: the app makes it at its first start")]
    NoDataKey,
    #[error(
        "the key file does not open the data key: put back secrets/data_key from the backup, \
         or use recover-data-key with the recovery code"
    )]
    KeyFileDoesNotOpen,
    #[error("the key file opens the data key: nothing is lost, nothing was changed")]
    DataKeyNotLost,
    #[error("there is no recovery kit: make one in the app (Übersicht → Sicherheit)")]
    NoRecoveryKit,
    #[error("no recovery code on standard input")]
    NoCode,
    #[error("this is not a recovery code (8 groups of 4 letters and digits)")]
    NotACode,
    #[error("the recovery code does not open the data key (a code of an older kit?)")]
    WrongCode,
    #[error(
        "DATA_KEY is set in the environment, not in a file: put a new value there \
         (openssl rand -base64 32) and run recover-data-key with the recovery code"
    )]
    KeyFromEnvironment,
    #[error(
        "replace-lost-data-key gives up every sensitive field stored so far; \
         run it again with --confirm if that is what you want"
    )]
    NotConfirmed,
    #[error("key file: {0}")]
    Io(String),
    #[error("{0}")]
    Demo(#[from] crate::demo::Error),
    #[error(
        "{0} other connection(s) to the database: stop the app first (docker compose stop app), \
         then run this with docker compose run --rm --no-deps app admin rotate-data-key"
    )]
    AppRunning(i64),
}

fn describe(rejected: Rejected) -> &'static str {
    match rejected {
        Rejected::TooShort => "fewer than 12 characters",
        Rejected::TooLong => "more than 128 characters",
        Rejected::TooCommon => "a common password",
        Rejected::SameAsUsername => "the same as the username",
    }
}

/// What `reset-password` did.
#[derive(Debug)]
pub struct Reset {
    /// The canonical username.
    pub username: String,
    /// The generated password (`None` when it came from standard input).
    pub generated: Option<Secret<String>>,
    pub sessions_ended: u64,
    pub disabled: bool,
}

/// `reset-password`: sets `new` (or a generated password), requires a change
/// at the next sign-in, ends every session, removes the user's sign-in
/// failures (pauses) and writes the audit log, all in one transaction.
pub async fn reset_password(
    pool: &PgPool,
    hasher: &Hasher,
    typed_user: &str,
    new: Option<Secret<String>>,
) -> Result<Reset, Error> {
    let name =
        username::canonical(typed_user).ok_or_else(|| Error::UnknownUser(typed_user.to_owned()))?;
    let user = db::users::find_for_login(pool, &name)
        .await?
        .ok_or_else(|| Error::UnknownUser(typed_user.to_owned()))?;
    let (password, generated) = if let Some(password) = new {
        password::check_new(password.expose(), &name).map_err(Error::Refused)?;
        (password, None)
    } else {
        let password = password::generate();
        (password.clone(), Some(password))
    };
    let hash = hasher.hash(password.expose()).await?;

    let mut tx = pool.begin().await?;
    db::users::reset_password(&mut *tx, user.id, &hash).await?;
    let sessions_ended = db::sessions::delete_all_of_user(&mut *tx, user.id).await?;
    db::login_failures::forget(&mut *tx, &[username_hash(&name), user_hash(user.id)]).await?;
    db::audit::record(
        &mut tx,
        None,
        Action::PasswordReset,
        Some(("user", user.id)),
        None,
        json!({ "via": "cli", "sessions_ended": sessions_ended }),
    )
    .await?;
    tx.commit().await?;
    Ok(Reset {
        username: name,
        generated,
        sessions_ended,
        disabled: user.disabled,
    })
}

/// `reset-totp`: removes the user's TOTP and recovery codes, ends their
/// sessions, lifts the pauses from wrong codes and writes the audit log, in
/// one transaction. Returns the canonical username, whether there was a
/// second factor to remove and how many sessions ended.
pub async fn reset_totp(pool: &PgPool, typed_user: &str) -> Result<(String, bool, u64), Error> {
    let name =
        username::canonical(typed_user).ok_or_else(|| Error::UnknownUser(typed_user.to_owned()))?;
    let id = db::users::id_by_username(pool, &name)
        .await?
        .ok_or_else(|| Error::UnknownUser(typed_user.to_owned()))?;
    let mut tx = pool.begin().await?;
    let removed = db::totp::remove(&mut tx, id).await?;
    db::login_failures::forget(&mut *tx, &[totp_hash(id)]).await?;
    let mut sessions_ended = 0;
    if removed {
        // Whoever has the lost phone may have a session too.
        sessions_ended = db::sessions::delete_all_of_user(&mut *tx, id).await?;
        db::audit::record(
            &mut tx,
            None,
            Action::TotpReset,
            Some(("user", id)),
            None,
            json!({ "via": "cli", "sessions_ended": sessions_ended }),
        )
        .await?;
    }
    tx.commit().await?;
    Ok((name, removed, sessions_ended))
}

/// `enable-password-login`: sets `password_login` to `all` and writes the
/// audit log. Returns whether it was limited before.
pub async fn enable_password_login(pool: &PgPool) -> Result<bool, Error> {
    let mut tx = pool.begin().await?;
    let before = db::instance::password_login_for_update(&mut *tx).await?;
    let changed = before != PasswordLogin::All.as_str();
    if changed {
        db::instance::set_password_login(&mut *tx, PasswordLogin::All.as_str()).await?;
        db::audit::record(
            &mut tx,
            None,
            Action::PasswordLoginChanged,
            None,
            None,
            json!({ "to": PasswordLogin::All.as_str(), "via": "cli" }),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(changed)
}

/// Where the data key stands, for `key-status`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyState {
    /// No slot yet: the app makes the data key at its first start.
    None,
    Opens,
    DoesNotOpen,
}

/// Whether the key file opens the data key.
pub async fn key_state(
    pool: &PgPool,
    key_file: &[u8; SECRET_KEY_BYTES],
) -> Result<KeyState, Error> {
    Ok(match key_slots::wrapped(pool, key_slots::FILE).await? {
        None => KeyState::None,
        Some(wrapped) if field::unwrap_with_key_file(&wrapped, key_file).is_some() => {
            KeyState::Opens
        }
        Some(_) => KeyState::DoesNotOpen,
    })
}

/// `key-status`: the data key and the recovery kit, without a key or a code.
pub async fn key_status(
    pool: &PgPool,
    key_file: &[u8; SECRET_KEY_BYTES],
    source: &Source,
    out: &mut impl Write,
) -> Result<(), Error> {
    let line = match key_state(pool, key_file).await? {
        KeyState::None => "no data key yet (the app makes it at its first start)".to_owned(),
        KeyState::Opens => format!("opens with the key file ({source})"),
        KeyState::DoesNotOpen => format!(
            "DOES NOT open with the key file ({source}): the sensitive fields cannot be read; \
             use recover-data-key with the recovery code"
        ),
    };
    let _ = writeln!(out, "Data key: {line}");
    let kit = match key_slots::recovery(pool).await? {
        None => "none; make one in the app (Übersicht → Sicherheit)".to_owned(),
        Some(slot) => format!(
            "made {} (UTC), {}",
            slot.created_at.to_offset(UtcOffset::UTC).date(),
            match slot.confirmed_at {
                Some(at) => format!("confirmed {}", at.to_offset(UtcOffset::UTC).date()),
                None => "not confirmed yet".to_owned(),
            }
        ),
    };
    let _ = writeln!(out, "Recovery kit: {kit}");
    Ok(())
}

/// What `recover-data-key` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recovered {
    /// The `file` slot now opens with the key file.
    Rewrapped,
    /// The key file opened it already; the code is right, nothing changed.
    CodeChecked,
}

/// `recover-data-key`: opens the `recovery` slot with `code` and wraps the
/// data key for `key_file` (audited). Changes nothing when the key file
/// opens the data key already.
pub async fn recover_data_key(
    pool: &PgPool,
    key_file: &[u8; SECRET_KEY_BYTES],
    code: &RecoveryCode,
) -> Result<Recovered, Error> {
    let wrapped = key_slots::wrapped(pool, key_slots::RECOVERY)
        .await?
        .ok_or(Error::NoRecoveryKit)?;
    let data_key = field::unwrap_with_recovery_code(&wrapped, code).ok_or(Error::WrongCode)?;
    if key_state(pool, key_file).await? == KeyState::Opens {
        return Ok(Recovered::CodeChecked);
    }
    let mut tx = pool.begin().await?;
    key_slots::put(
        &mut *tx,
        key_slots::FILE,
        &field::wrap_with_key_file(&data_key, key_file),
    )
    .await?;
    db::audit::record(
        &mut tx,
        None,
        Action::DataKeyRecovered,
        None,
        None,
        json!({ "via": "cli" }),
    )
    .await?;
    tx.commit().await?;
    Ok(Recovered::Rewrapped)
}

/// `rotate-key-file`: writes a new key file at `path` and wraps the data key
/// for it, in this order: the new file next to the old one
/// (`data_key.new`, mode 0600), the slot in the database (audited), then the
/// new file in place of the old. If the last step fails, the message names the
/// file to move by hand; the recovery code opens the data key in any case.
pub async fn rotate_key_file(
    pool: &PgPool,
    key_file: &[u8; SECRET_KEY_BYTES],
    path: &Path,
) -> Result<(), Error> {
    let wrapped = key_slots::wrapped(pool, key_slots::FILE)
        .await?
        .ok_or(Error::NoDataKey)?;
    let data_key =
        field::unwrap_with_key_file(&wrapped, key_file).ok_or(Error::KeyFileDoesNotOpen)?;
    let text = kalibri_crypto::Zeroizing::new(config::generate_secret_key());
    let new_key = config::parse_secret_key(&text).expect("a generated key parses");
    let staged = staged_path(path);
    write_new_key_file(&staged, &text)?;
    let committed = async {
        let mut tx = pool.begin().await?;
        key_slots::put(
            &mut *tx,
            key_slots::FILE,
            &field::wrap_with_key_file(&data_key, &new_key),
        )
        .await?;
        db::audit::record(
            &mut tx,
            None,
            Action::KeyFileRotated,
            None,
            None,
            json!({ "via": "cli" }),
        )
        .await?;
        tx.commit().await
    }
    .await;
    if let Err(error) = committed {
        let _ = fs::remove_file(&staged);
        return Err(error.into());
    }
    fs::rename(&staged, path).map_err(|error| {
        Error::Io(format!(
            "the data key is wrapped for the new key file {}, but it could not replace {} ({error}): \
             move it there by hand before the app starts again",
            staged.display(),
            path.display()
        ))
    })
}

fn staged_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".new");
    path.with_file_name(name)
}

/// Mode 0600 from the start; a leftover from an earlier failed run is replaced.
fn write_new_key_file(path: &Path, text: &str) -> Result<(), Error> {
    let fail =
        |error: std::io::Error| Error::Io(format!("cannot write {}: {error}", path.display()));
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(fail(error)),
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map_err(fail)?;
    file.write_all(text.as_bytes())
        .and_then(|()| file.write_all(b"\n"))
        .and_then(|()| file.sync_all())
        .map_err(|error| {
            let _ = fs::remove_file(path);
            fail(error)
        })
}

/// What `rotate-data-key` did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rotated {
    /// Values encrypted again under the new data key.
    pub values: u64,
    /// Values that did not open with the old data key either; they stay as they were
    /// (unreadable), a serial number without its hash.
    pub unreadable: u64,
    /// Whether a recovery slot went (it held the old data key).
    pub recovery_kit_removed: bool,
}

/// `rotate-data-key`: a new data key; every value of [`sensitive::DATA_KEY_COLUMNS`]
/// encrypted again under it (in the same place), the serial numbers' hashes made again, the
/// `file` slot wrapped for the same key file, the `recovery` slot removed (it holds the old
/// data key), audited, all in one transaction: a failure changes nothing.
///
/// Offline only: the running app keeps the data key it opened and would write values the new
/// key cannot open. Refused while any other client is connected to the database; the tables
/// stay locked until the end, so an app starting meanwhile waits and then opens the new key.
pub async fn rotate_data_key(
    pool: &PgPool,
    key_file: &[u8; SECRET_KEY_BYTES],
) -> Result<Rotated, Error> {
    let mut tx = pool.begin().await?;
    let others = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM pg_stat_activity
           WHERE datname = current_database() AND pid <> pg_backend_pid()
             AND backend_type = 'client backend'"#
    )
    .fetch_one(&mut *tx)
    .await?;
    if others > 0 {
        return Err(Error::AppRunning(others));
    }
    sqlx::query!("LOCK TABLE key_slots IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *tx)
        .await?;
    let mut tables: Vec<&str> = sensitive::DATA_KEY_COLUMNS
        .iter()
        .map(|column| column.table)
        .collect();
    tables.dedup();
    for table in tables {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "LOCK TABLE {table} IN ACCESS EXCLUSIVE MODE"
        )))
        .execute(&mut *tx)
        .await?;
    }
    let wrapped = key_slots::wrapped(&mut *tx, key_slots::FILE)
        .await?
        .ok_or(Error::NoDataKey)?;
    let old = field::unwrap_with_key_file(&wrapped, key_file)
        .ok_or(Error::KeyFileDoesNotOpen)?
        .field_keys();
    let new_key = DataKey::generate();
    let new = new_key.field_keys();
    let mut rotated = Rotated::default();
    for &column in sensitive::DATA_KEY_COLUMNS {
        let (table, name) = (column.table, column.column);
        let rows: Vec<(uuid::Uuid, uuid::Uuid, Vec<u8>)> =
            sqlx::query_as(sqlx::AssertSqlSafe(format!(
                "SELECT id, inventory_id, {name} FROM {table} WHERE {name} IS NOT NULL ORDER BY id"
            )))
            .fetch_all(&mut *tx)
            .await?;
        for (row, inventory, stored) in rows {
            let place = column.place(row, inventory);
            let opened = old.decrypt(&place, &stored);
            let index = match (&opened, column.index) {
                (Some(value), Some(index)) => Some((index, new.serial_index(value).map(Vec::from))),
                (None, Some(index)) => Some((index, None)),
                (_, None) => None,
            };
            if let Some(value) = &opened {
                sqlx::query(sqlx::AssertSqlSafe(format!(
                    "UPDATE {table} SET {name} = $1 WHERE id = $2"
                )))
                .bind(new.encrypt(&place, value))
                .bind(row)
                .execute(&mut *tx)
                .await?;
                rotated.values += 1;
            } else {
                rotated.unreadable += 1;
            }
            if let Some((index, hash)) = index {
                sqlx::query(sqlx::AssertSqlSafe(format!(
                    "UPDATE {table} SET {index} = $1 WHERE id = $2"
                )))
                .bind(hash)
                .bind(row)
                .execute(&mut *tx)
                .await?;
            }
        }
    }
    key_slots::put(
        &mut *tx,
        key_slots::FILE,
        &field::wrap_with_key_file(&new_key, key_file),
    )
    .await?;
    rotated.recovery_kit_removed = key_slots::delete(&mut *tx, key_slots::RECOVERY).await?;
    db::audit::record(
        &mut tx,
        None,
        Action::DataKeyRotated,
        None,
        None,
        json!({
            "via": "cli",
            "values": rotated.values,
            "unreadable": rotated.unreadable,
            "recovery_kit_removed": rotated.recovery_kit_removed,
        }),
    )
    .await?;
    tx.commit().await?;
    Ok(rotated)
}

/// `replace-lost-data-key --confirm`: only when the key file does not open the
/// data key (or there is no `file` slot): removes every slot and makes a new
/// data key with a `file` slot, audited. Returns how many slots went.
pub async fn replace_lost_data_key(
    pool: &PgPool,
    key_file: &[u8; SECRET_KEY_BYTES],
) -> Result<u64, Error> {
    let mut tx = pool.begin().await?;
    // One at a time, and never while the app makes the first key.
    sqlx::query!("LOCK TABLE key_slots IN EXCLUSIVE MODE")
        .execute(&mut *tx)
        .await?;
    if let Some(wrapped) = key_slots::wrapped(&mut *tx, key_slots::FILE).await?
        && field::unwrap_with_key_file(&wrapped, key_file).is_some()
    {
        return Err(Error::DataKeyNotLost);
    }
    let removed = key_slots::delete_all(&mut *tx).await?;
    let data_key = DataKey::generate();
    key_slots::put(
        &mut *tx,
        key_slots::FILE,
        &field::wrap_with_key_file(&data_key, key_file),
    )
    .await?;
    db::audit::record(
        &mut tx,
        None,
        Action::DataKeyReplaced,
        None,
        None,
        json!({ "via": "cli", "slots_removed": removed }),
    )
    .await?;
    tx.commit().await?;
    Ok(removed)
}

/// `demo-seed`: opens the data key with the key file (the serial numbers and the lender are
/// sealed as the app does) and fills the user's empty inventory ([`crate::demo::seed`]).
pub async fn demo_seed(
    pool: &PgPool,
    key_file: &[u8; SECRET_KEY_BYTES],
    typed_user: &str,
) -> Result<crate::demo::Seeded, Error> {
    let wrapped = key_slots::wrapped(pool, key_slots::FILE)
        .await?
        .ok_or(Error::NoDataKey)?;
    let keys = field::unwrap_with_key_file(&wrapped, key_file)
        .ok_or(Error::KeyFileDoesNotOpen)?
        .field_keys();
    Ok(crate::demo::seed(pool, &keys, typed_user).await?)
}

/// `list-users`: one line per account, in username order. Reads only what the
/// admin user list reads, so no hash, token, address or e-mail can get in.
pub async fn list_users(pool: &PgPool, out: &mut impl Write) -> Result<(), Error> {
    let users = db::users::list_for_admin(pool, None, i64::MAX).await?;
    if users.is_empty() {
        let _ = writeln!(out, "There are no accounts yet.");
    }
    for user in users {
        let mut methods = Vec::new();
        if user.has_password {
            methods.push("password");
        }
        if user.totp_enabled {
            methods.push("second factor");
        }
        if user.single_sign_on > 0 {
            methods.push("provider linked");
        }
        let methods = if methods.is_empty() {
            "none".to_owned()
        } else {
            methods.join(", ")
        };
        let last_active = user.last_active_at.map_or_else(
            || "never".to_owned(),
            |at| at.to_offset(UtcOffset::UTC).date().to_string(),
        );
        // {:?} quotes the names and keeps control characters off the terminal.
        let _ = writeln!(
            out,
            "{:?}  display name: {:?}  admin: {}  disabled: {}  sign-in: {methods}  last active: {last_active}",
            user.username,
            user.display_name,
            yes_no(user.is_admin),
            yes_no(user.disabled_at.is_some()),
        );
    }
    Ok(())
}

fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

/// Runs a command with `hasher` and writes what it did to `out`. `input` is
/// standard input (for `--password-stdin`).
pub async fn run(
    pool: &PgPool,
    hasher: &Hasher,
    command: &Command,
    input: &mut impl BufRead,
    out: &mut impl Write,
) -> Result<(), Error> {
    match command {
        Command::Help => {
            let _ = writeln!(out, "{USAGE}");
        }
        Command::ListUsers => list_users(pool, out).await?,
        Command::ResetTotp { user } => {
            let (username, removed, sessions_ended) = reset_totp(pool, user).await?;
            print_totp_reset(out, &username, removed, sessions_ended);
        }
        Command::EnablePasswordLogin => {
            let _ = if enable_password_login(pool).await? {
                writeln!(
                    out,
                    "The password form is open to everyone again (it was limited to admins)."
                )
            } else {
                writeln!(
                    out,
                    "The password form was already open to everyone. Nothing changed."
                )
            };
        }
        Command::KeyStatus => {
            let (key_file, source) = read_key_file()?;
            key_status(pool, key_file.expose(), &source, out).await?;
        }
        Command::RecoverDataKey => {
            let (key_file, _) = read_key_file()?;
            let code = read_code(input)?;
            print_recovered(out, recover_data_key(pool, key_file.expose(), &code).await?);
        }
        Command::RotateKeyFile => {
            let (key_file, source) = read_key_file()?;
            let Source::File(path) = source else {
                return Err(Error::KeyFromEnvironment);
            };
            rotate_key_file(pool, key_file.expose(), &path).await?;
            let _ = writeln!(
                out,
                "Wrote a new key file to {} and wrapped the data key for it; the old key file no \
                 longer opens it. Replace the copy in your backups. The recovery kit stays valid.",
                path.display()
            );
        }
        Command::RotateDataKey => {
            let (key_file, _) = read_key_file()?;
            print_rotated(out, rotate_data_key(pool, key_file.expose()).await?);
        }
        Command::ReplaceLostDataKey { confirmed } => {
            if !confirmed {
                return Err(Error::NotConfirmed);
            }
            let (key_file, _) = read_key_file()?;
            let removed = replace_lost_data_key(pool, key_file.expose()).await?;
            let _ = writeln!(
                out,
                "Made a new data key ({removed} old slot(s) removed). Sensitive fields stored before \
                 cannot be read any more; type them again. The old recovery kit is void: make a new \
                 one in the app (Übersicht → Sicherheit)."
            );
        }
        Command::DemoSeed { user } => {
            let (key_file, _) = read_key_file()?;
            print_seeded(out, user, demo_seed(pool, key_file.expose(), user).await?);
        }
        Command::ResetPassword { user, from_stdin } => {
            let new = if *from_stdin {
                Some(read_password(input)?)
            } else {
                None
            };
            let reset = reset_password(pool, hasher, user, new).await?;
            let _ = writeln!(
                out,
                "The password of {:?} was reset; {} session(s) ended, sign-in pauses lifted.\n\
                 It must be changed at the next sign-in.",
                reset.username, reset.sessions_ended
            );
            if let Some(password) = &reset.generated {
                let _ = writeln!(
                    out,
                    "New password (shown only here, not in the server log): {}",
                    password.expose()
                );
            }
            if reset.disabled {
                let _ = writeln!(
                    out,
                    "Note: this account is disabled and cannot sign in until an admin enables it."
                );
            }
        }
    }
    Ok(())
}

fn print_seeded(out: &mut impl Write, user: &str, seeded: crate::demo::Seeded) {
    let _ = writeln!(
        out,
        "Filled the inventory of {user:?} with demo data: {} item(s), {} product(s), {} box(es), \
         {} movement(s), {} session(s). Every value is invented; serial numbers start with {}.",
        seeded.items,
        seeded.products,
        seeded.boxes,
        seeded.movements,
        seeded.sessions,
        crate::demo::SERIAL_PREFIX,
    );
}

fn print_recovered(out: &mut impl Write, recovered: Recovered) {
    let _ = match recovered {
        Recovered::Rewrapped => writeln!(
            out,
            "The recovery code opened the data key; it is wrapped for the current key file \
             again. The sensitive fields can be read (the app needs no restart).\n\
             Keep the key file with the backups."
        ),
        Recovered::CodeChecked => writeln!(
            out,
            "The recovery code is right. The key file opened the data key already: nothing changed."
        ),
    };
}

fn print_rotated(out: &mut impl Write, rotated: Rotated) {
    let _ = writeln!(
        out,
        "Made a new data key and encrypted {} sensitive value(s) again with it; the key \
         file stays as it is.",
        rotated.values
    );
    if rotated.unreadable > 0 {
        let _ = writeln!(
            out,
            "{} value(s) could not be read with the old data key either; they stay \
             unreadable and can be typed again.",
            rotated.unreadable
        );
    }
    if rotated.recovery_kit_removed {
        let _ = writeln!(
            out,
            "The recovery kit opened the old data key only and was removed: make a new one \
             in the app (Übersicht → Sicherheit) and destroy the old one."
        );
    }
    let _ = writeln!(out, "Start the app again: docker compose up -d");
}

fn print_totp_reset(out: &mut impl Write, username: &str, removed: bool, sessions_ended: u64) {
    if removed {
        let _ = writeln!(
            out,
            "The second factor of {username:?} was removed; {sessions_ended} session(s) ended, \
             pauses from wrong codes lifted.\n\
             They sign in with the password and set up a new one."
        );
    } else {
        let _ = writeln!(
            out,
            "{username:?} has no second factor to remove; pauses from wrong codes lifted."
        );
    }
}

/// The key file as the server reads it, from this process's environment.
fn read_key_file() -> Result<(Secret<[u8; SECRET_KEY_BYTES]>, Source), Error> {
    let get = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
    let secrets_dir = get("SECRETS_DIR").map_or_else(
        || PathBuf::from(config::DEFAULT_SECRETS_DIR),
        |dir| PathBuf::from(dir.trim()),
    );
    config::read_data_key(&get, &secrets_dir).map_err(Error::KeyFile)
}

/// The line of the kit file that holds the recovery code (the web app writes it).
pub const RECOVERY_KEY_MARKER: &str = "kalibri-recovery-key:";
/// The most standard input that is read (a kit file is a few kilobytes).
const INPUT_MAX: u64 = 64 * 1024;

/// The recovery code from standard input: the whole kit file (the line
/// `# kalibri-recovery-key: …`), or the code typed as the first line.
fn read_code(input: &mut impl BufRead) -> Result<RecoveryCode, Error> {
    let mut text = kalibri_crypto::Zeroizing::new(String::new());
    input
        .take(INPUT_MAX)
        .read_to_string(&mut text)
        .map_err(|_| Error::NoCode)?;
    let marked = text.lines().find_map(|line| {
        line.trim_start_matches(['#', ' ', '\t'])
            .strip_prefix(RECOVERY_KEY_MARKER)
    });
    let line = match marked {
        Some(code) => code,
        None => text
            .lines()
            .find(|line| !line.trim().is_empty())
            .ok_or(Error::NoCode)?,
    };
    RecoveryCode::parse(line).ok_or(Error::NotACode)
}

fn read_password(input: &mut impl BufRead) -> Result<Secret<String>, Error> {
    let mut line = String::new();
    input.read_line(&mut line).map_err(|_| Error::NoInput)?;
    let password = line.trim_end_matches(['\r', '\n']);
    if password.is_empty() {
        return Err(Error::NoInput);
    }
    Ok(Secret::new(password.to_owned()))
}

/// `kalibri admin ...` from the command line: parses, connects, runs.
pub async fn main(args: &[String]) -> ExitCode {
    let command = match Command::parse(args) {
        Ok(command) => command,
        Err(usage) => {
            eprintln!("{usage}");
            return ExitCode::from(2);
        }
    };
    if command == Command::Help {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let pool = match connect().await {
        Ok(pool) => pool,
        Err(message) => {
            eprintln!("kalibri admin: {message}");
            return ExitCode::FAILURE;
        }
    };
    let result = run(
        &pool,
        &Hasher::default(),
        &command,
        &mut std::io::stdin().lock(),
        &mut std::io::stdout(),
    )
    .await;
    pool.close().await;
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("kalibri admin: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Only `DATABASE_URL` is needed (and never printed); its password may come
/// from `DATABASE_PASSWORD` or `SECRETS_DIR/db_password`, as for the server.
async fn connect() -> Result<PgPool, String> {
    let get = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
    let secrets_dir = get("SECRETS_DIR").map_or_else(
        || std::path::PathBuf::from(crate::config::DEFAULT_SECRETS_DIR),
        |dir| std::path::PathBuf::from(dir.trim()),
    );
    let (url, _) = crate::config::read_database_url(&get, &secrets_dir)
        .map_err(|message| format!("DATABASE_URL: {message}"))?;
    let options = PgConnectOptions::from_str(url.expose())
        .map_err(|_| "DATABASE_URL is not a valid URL".to_owned())?;
    PgPoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .map_err(|error| {
            format!(
                "cannot connect to the database: {}",
                db::error_for_log(&error)
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|a| (*a).to_owned()).collect()
    }

    #[test]
    fn parsing() {
        assert_eq!(
            Command::parse(&args(&["reset-password", "admin"])),
            Ok(Command::ResetPassword {
                user: "admin".into(),
                from_stdin: false
            })
        );
        assert_eq!(
            Command::parse(&args(&["reset-password", "--password-stdin", "bob"])),
            Ok(Command::ResetPassword {
                user: "bob".into(),
                from_stdin: true
            })
        );
        assert_eq!(
            Command::parse(&args(&["reset-password", "bob", "--password-stdin"])),
            Ok(Command::ResetPassword {
                user: "bob".into(),
                from_stdin: true
            })
        );
        assert_eq!(Command::parse(&args(&[])), Ok(Command::Help));
        assert_eq!(Command::parse(&args(&["--help"])), Ok(Command::Help));
        assert!(Command::parse(&args(&["reset-password"])).is_err());
        assert!(Command::parse(&args(&["reset-password", "--password-stdin"])).is_err());
        assert_eq!(
            Command::parse(&args(&["reset-totp", "bob"])),
            Ok(Command::ResetTotp { user: "bob".into() })
        );
        assert!(Command::parse(&args(&["reset-totp"])).is_err());
        assert!(Command::parse(&args(&["reset-totp", "--all"])).is_err());
        assert_eq!(
            Command::parse(&args(&["enable-password-login"])),
            Ok(Command::EnablePasswordLogin)
        );
        assert!(Command::parse(&args(&["enable-password-login", "bob"])).is_err());
        assert_eq!(
            Command::parse(&args(&["list-users"])),
            Ok(Command::ListUsers)
        );
        assert!(Command::parse(&args(&["list-users", "bob"])).is_err());
        assert!(Command::parse(&args(&["drop-everything"])).is_err());
        assert_eq!(
            Command::parse(&args(&["key-status"])),
            Ok(Command::KeyStatus)
        );
        assert_eq!(
            Command::parse(&args(&["recover-data-key"])),
            Ok(Command::RecoverDataKey)
        );
        assert!(Command::parse(&args(&["recover-data-key", "ABCD"])).is_err());
        assert_eq!(
            Command::parse(&args(&["rotate-key-file"])),
            Ok(Command::RotateKeyFile)
        );
        assert_eq!(
            Command::parse(&args(&["rotate-data-key"])),
            Ok(Command::RotateDataKey)
        );
        assert!(Command::parse(&args(&["rotate-data-key", "--confirm"])).is_err());
        assert_eq!(
            Command::parse(&args(&["replace-lost-data-key"])),
            Ok(Command::ReplaceLostDataKey { confirmed: false })
        );
        assert_eq!(
            Command::parse(&args(&["replace-lost-data-key", "--confirm"])),
            Ok(Command::ReplaceLostDataKey { confirmed: true })
        );
        assert!(Command::parse(&args(&["replace-lost-data-key", "--yes"])).is_err());
        assert_eq!(
            Command::parse(&args(&["demo-seed", "alice"])),
            Ok(Command::DemoSeed {
                user: "alice".into()
            })
        );
        assert!(Command::parse(&args(&["demo-seed"])).is_err());
        assert!(Command::parse(&args(&["demo-seed", "--all"])).is_err());
    }

    #[test]
    fn the_recovery_code_is_one_line_and_never_echoed() {
        let code = RecoveryCode::generate();
        let text = code.to_text();
        let typed = format!("\n{}\nsecond line\n", text.as_str());
        assert_eq!(
            read_code(&mut typed.as_bytes()).unwrap().to_text().as_str(),
            text.as_str()
        );
        // The kit file as the web app writes it: comments, the marked line, the backup key.
        let kit = format!(
            "# Kalibri: recovery kit\n#\n# 1. Recovery key\n# {RECOVERY_KEY_MARKER} {}\n# more\nAGE-SECRET-KEY-1DEMO-NOT-A-KEY\n",
            text.as_str()
        );
        assert_eq!(
            read_code(&mut kit.as_bytes()).unwrap().to_text().as_str(),
            text.as_str()
        );
        assert!(matches!(
            read_code(&mut "\n \n".as_bytes()),
            Err(Error::NoCode)
        ));
        let wrong = read_code(&mut "ABCD-EFGH\n".as_bytes()).unwrap_err();
        assert!(matches!(wrong, Error::NotACode));
        assert!(!wrong.to_string().contains("ABCD"));
    }

    #[test]
    fn a_new_key_file_is_staged_next_to_the_old_one_with_mode_0600() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::secrets_dir::tests::TempDir::new("cli-key-file");
        let path = dir.0.join("data_key");
        let staged = staged_path(&path);
        assert_eq!(staged, dir.0.join("data_key.new"));
        fs::write(&staged, "left over from a failed run").unwrap();
        write_new_key_file(&staged, "bmV3").unwrap();
        assert_eq!(fs::read_to_string(&staged).unwrap(), "bmV3\n");
        assert_eq!(
            fs::metadata(&staged).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn stdin_password_is_one_line() {
        let mut input = "a long new passphrase\nsecond line\n".as_bytes();
        assert_eq!(
            read_password(&mut input).unwrap().expose(),
            "a long new passphrase"
        );
        assert!(matches!(
            read_password(&mut "\n".as_bytes()),
            Err(Error::NoInput)
        ));
    }
}
