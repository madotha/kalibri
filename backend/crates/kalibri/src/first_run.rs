//! First run: the `admin` account of a fresh instance (`concept/flows.md` 8,
//! `concept/security-and-privacy.md` 4.1), ported from Gefuel.
//!
//! At every start, in one transaction under an advisory lock (so several
//! instances starting together create exactly one admin): when `users` is
//! empty, create `admin` as instance admin with `must_change_password`. The
//! password is `INITIAL_ADMIN_PASSWORD`, or 20 random characters printed once
//! (see [`print_outcome`]). The instance's default language becomes
//! `DEFAULT_LANGUAGE`.
//!
//! Unlike Gefuel, a later start never replaces the password: the account
//! exists, and a lost log line is fixed with `kalibri admin reset-password`
//! on the host (the start says so while the first password is not changed).
//!
//! There is no setup endpoint without a sign-in: the wizard is the normal app,
//! for a signed-in admin.

use std::io::Write;

use serde_json::json;
use sqlx::PgPool;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{
    auth::password::{self, Hasher},
    config::LogFormat,
    db::{self, audit::Action},
    error::ApiError,
    secret::Secret,
};

/// The name of the first user. The password step lets the admin pick another one.
pub const ADMIN_USERNAME: &str = "admin";
pub const ADMIN_DISPLAY_NAME: &str = "Admin";

/// The marker at the start of the one log line that holds a secret.
pub const MARKER: &str = "KALIBRI FIRST RUN";

/// Key of the advisory lock that serialises first-run checks (ASCII "kalibri1").
const LOCK_KEY: i64 = 0x6b61_6c69_6272_6931;

/// What the first-run check did.
#[derive(Debug)]
pub enum Outcome {
    /// The instance already has users; every admin has a password of their own.
    Nothing,
    /// The instance already has users, and an admin still has to replace the
    /// first (or a reset) password.
    ChangePending,
    /// Created `admin` with `INITIAL_ADMIN_PASSWORD`.
    CreatedFromEnv,
    /// Created `admin` with this generated password, to be printed once.
    Generated { password: Secret<String> },
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database: {}", db::error_for_log(.0))]
    Database(#[from] sqlx::Error),
    #[error("password hashing: {0}")]
    Hashing(#[from] ApiError),
}

/// The first-run check; see the module documentation. `initial` is
/// `INITIAL_ADMIN_PASSWORD`, `language` is `DEFAULT_LANGUAGE`.
pub async fn ensure_admin(
    pool: &PgPool,
    hasher: &Hasher,
    initial: Option<&Secret<String>>,
    language: &str,
) -> Result<Outcome, Error> {
    let mut tx = pool.begin().await?;
    sqlx::query!("SELECT pg_advisory_xact_lock($1)", LOCK_KEY)
        .execute(&mut *tx)
        .await?;

    if db::users::count(&mut *tx).await? > 0 {
        let pending = db::users::admin_must_change_password(&mut *tx).await?;
        tx.commit().await?;
        return Ok(if pending {
            Outcome::ChangePending
        } else {
            Outcome::Nothing
        });
    }

    let (password, outcome) = if let Some(password) = initial {
        (password.clone(), Outcome::CreatedFromEnv)
    } else {
        let password = password::generate();
        (password.clone(), Outcome::Generated { password })
    };
    let hash = hasher.hash(password.expose()).await?;
    let generated = matches!(outcome, Outcome::Generated { .. });
    let id =
        db::users::create_first_admin(&mut *tx, ADMIN_USERNAME, ADMIN_DISPLAY_NAME, &hash).await?;
    db::instance::set_default_language(&mut *tx, language).await?;
    db::audit::record(
        &mut tx,
        None,
        Action::FirstRunAdminCreated,
        Some(("user", id)),
        None,
        json!({
            "password": if generated { "generated" } else { "environment" },
            "default_language": language,
        }),
    )
    .await?;
    tx.commit().await?;
    Ok(outcome)
}

/// Reports the outcome. A generated password is written straight to stdout as
/// one line marked [`MARKER`], in the configured log format, *not* through
/// `tracing`: no log level can hide it, and no log layer gets a copy. This is
/// the only place the server ever prints a secret.
pub fn print_outcome(outcome: &Outcome, format: LogFormat, env_password_set: bool) {
    match outcome {
        Outcome::Generated { password } => {
            let line = password_line(password, format, OffsetDateTime::now_utc());
            let mut stdout = std::io::stdout().lock();
            let _ = writeln!(stdout, "{line}");
            let _ = stdout.flush();
        }
        Outcome::CreatedFromEnv => tracing::warn!(
            "first run: created the account \"{ADMIN_USERNAME}\" with the password from \
             INITIAL_ADMIN_PASSWORD; it must be changed at the first sign-in"
        ),
        Outcome::ChangePending => tracing::warn!(
            "an admin has not yet replaced the first password (printed once at the first start, \
             in the line marked \"{MARKER}\"). Lost it: run `/app/kalibri admin reset-password <username>` \
             in the app container"
        ),
        Outcome::Nothing => {}
    }
    if env_password_set && !matches!(outcome, Outcome::CreatedFromEnv) {
        tracing::info!(
            "INITIAL_ADMIN_PASSWORD is ignored: this instance already has users. Remove it from the environment"
        );
    }
}

/// The marked line: plain text, or one JSON object like the other log lines.
#[must_use]
pub fn password_line(password: &Secret<String>, format: LogFormat, now: OffsetDateTime) -> String {
    let message = format!(
        "{MARKER}: sign in as \"{ADMIN_USERNAME}\" with the password {} . It is shown only in this line \
         and must be changed at the first sign-in. Lost it: run `/app/kalibri admin reset-password {ADMIN_USERNAME}` \
         in the app container.",
        password.expose()
    );
    let timestamp = now.format(&Rfc3339).unwrap_or_default();
    match format {
        LogFormat::Text => format!("{timestamp}  WARN {message}"),
        // The field order of the other JSON log lines (timestamp, level, fields).
        LogFormat::Json => format!(
            r#"{{"timestamp":{},"level":"WARN","fields":{{"message":{}}}}}"#,
            json!(timestamp),
            json!(message)
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_is_marked_and_holds_the_password_once() {
        let password = Secret::new("AbcdEfghJkmnPqrsTuvw".to_owned());
        let now = OffsetDateTime::UNIX_EPOCH;
        let text = password_line(&password, LogFormat::Text, now);
        assert!(
            text.starts_with("1970-01-01T00:00:00Z  WARN KALIBRI FIRST RUN: sign in as \"admin\" with the password AbcdEfghJkmnPqrsTuvw ."),
            "{text}"
        );
        assert_eq!(text.matches("AbcdEfghJkmnPqrsTuvw").count(), 1);

        let json: serde_json::Value =
            serde_json::from_str(&password_line(&password, LogFormat::Json, now)).unwrap();
        assert_eq!(json["level"], "WARN");
        let message = json["fields"]["message"].as_str().unwrap();
        assert!(message.starts_with("KALIBRI FIRST RUN: "));
        assert_eq!(message.matches("AbcdEfghJkmnPqrsTuvw").count(), 1);
    }

    #[test]
    fn the_outcome_debug_output_hides_the_password() {
        let outcome = Outcome::Generated {
            password: Secret::new("AbcdEfghJkmnPqrsTuvw".to_owned()),
        };
        assert!(!format!("{outcome:?}").contains("AbcdEfgh"));
    }
}
