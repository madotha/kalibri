//! `/admin/recovery-kit`: the recovery kit of the instance
//! (`concept/security-and-privacy.md` 3.3). Instance admins only; making a kit
//! needs the step-up.
//!
//! A kit is a new recovery code that wraps the data key (it replaces the
//! `recovery` slot, so every earlier kit stops working) and, while
//! `secrets/backup_identity` is still on the server, the backup private key.
//! The answer to `POST` is the only place either ever leaves the server: the
//! code is stored only as the slot it wraps, and neither is logged or audited.
//! The page builds the file to download or print from it.
//!
//! The first-run wizard cannot be finished until an admin confirms the kit is
//! stored away from the server (`POST /admin/recovery-kit/confirm`).

use std::{fs, io, path::Path};

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use kalibri_crypto::{RecoveryCode, Zeroizing, field};
use serde::Serialize;
use serde_json::json;
use time::OffsetDateTime;
use utoipa::ToSchema;

use crate::{
    access::{AdminUser, StepUp},
    client_ip::ClientIp,
    db::{self, audit::Action, key_slots},
    error::{ApiError, ProblemDoc},
    keys::KeyError,
    secrets_dir::BACKUP_IDENTITY_FILE,
    web::AppState,
};

/// Longest backup key file the kit takes (an age identity file is a few
/// hundred bytes; post-quantum ones a few thousand).
const BACKUP_IDENTITY_MAX: u64 = 16 * 1024;

/// The state of the recovery kit (no secret).
#[derive(Debug, Serialize, ToSchema)]
pub struct RecoveryKitStatus {
    /// The server's key file opens the data key. `false` after a restore
    /// without `secrets/data_key`: the sensitive fields cannot be read, and no
    /// kit can be made until `kalibri admin recover-data-key` opened it again.
    pub data_key_available: bool,
    /// When the current kit was made; `null`: there is none.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub created_at: Option<OffsetDateTime>,
    /// When an admin confirmed that it is stored away from the server; `null`:
    /// not yet.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub confirmed_at: Option<OffsetDateTime>,
    /// `secrets/backup_identity` (the private key of the backups) is still on
    /// the server: a new kit carries it, and the file should be deleted once
    /// the kit is stored.
    pub backup_identity_on_server: bool,
}

/// A new recovery kit. Shown once; the page keeps it in memory only.
#[derive(Serialize, ToSchema)]
pub struct RecoveryKit {
    /// Opens the data key (`kalibri admin recover-data-key`): 8 groups of 4
    /// characters. Stored nowhere in clear; every earlier code stops working.
    pub recovery_code: String,
    /// The backup private key (the whole age identity file), while
    /// `secrets/backup_identity` is on the server; `null` otherwise (own
    /// recipients in `KALIBRI_BACKUP_RECIPIENTS`, or the file was deleted after
    /// an earlier kit).
    pub backup_identity: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
    /// The instance the kit belongs to, for the file's header.
    pub instance_name: String,
    pub public_url: String,
}

impl std::fmt::Debug for RecoveryKit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RecoveryKit([redacted])")
    }
}

fn key_error(error: KeyError) -> ApiError {
    match error {
        KeyError::Unavailable => ApiError::Conflict("data_key_unavailable"),
        KeyError::Database(error) => error.into(),
    }
}

/// Whether the data key opens; a database error is an error.
pub(crate) async fn data_key_available(state: &AppState) -> Result<bool, ApiError> {
    match state.keys.unlocked(&state.pool).await {
        Ok(_) => Ok(true),
        Err(KeyError::Unavailable) => Ok(false),
        Err(error) => Err(key_error(error)),
    }
}

fn backup_identity_on_server(dir: &Path) -> bool {
    dir.join(BACKUP_IDENTITY_FILE).symlink_metadata().is_ok()
}

/// The backup private key file, when it is still on the server. Its content
/// is never part of an error or a log line.
fn read_backup_identity(dir: &Path) -> Result<Option<Zeroizing<String>>, ApiError> {
    let path = dir.join(BACKUP_IDENTITY_FILE);
    let fail = |reason: &str| {
        tracing::error!(file = %path.display(), "the recovery kit cannot take the backup key: {reason}");
        ApiError::Internal(format!("backup key file: {reason}").into())
    };
    let size = match fs::metadata(&path) {
        Ok(metadata) => metadata.len(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(fail(&error.kind().to_string())),
    };
    if size > BACKUP_IDENTITY_MAX {
        return Err(fail("the file is too large for an age identity"));
    }
    let text =
        Zeroizing::new(fs::read_to_string(&path).map_err(|error| fail(&error.kind().to_string()))?);
    if !text.lines().any(|line| line.starts_with("AGE-SECRET-KEY-")) {
        return Err(fail("the file holds no age secret key"));
    }
    Ok(Some(text))
}

async fn status(state: &AppState) -> Result<RecoveryKitStatus, ApiError> {
    let slot = key_slots::recovery(&state.pool).await?;
    Ok(RecoveryKitStatus {
        data_key_available: data_key_available(state).await?,
        created_at: slot.as_ref().map(|slot| slot.created_at),
        confirmed_at: slot.and_then(|slot| slot.confirmed_at),
        backup_identity_on_server: backup_identity_on_server(&state.config.secrets_dir),
    })
}

/// `GET /admin/recovery-kit`: whether there is a kit, whether it is confirmed,
/// and whether the data key and the backup key file are on the server.
#[utoipa::path(
    get,
    path = "/recovery-kit",
    operation_id = "recovery_kit_status",
    tag = "admin",
    responses(
        (status = 200, description = "The state of the kit", body = RecoveryKitStatus),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`forbidden`: not an instance admin; `password_change_required`; `second_factor_required`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn get_status(
    State(state): State<AppState>,
    _admin: AdminUser,
) -> Result<Json<RecoveryKitStatus>, ApiError> {
    Ok(Json(status(&state).await?))
}

/// `POST /admin/recovery-kit`: makes a new kit (needs the step-up). The
/// recovery code replaces the `recovery` slot, so every earlier kit stops
/// opening the data key; the new kit is not confirmed yet. Audited without
/// the code or a key.
#[utoipa::path(
    post,
    path = "/recovery-kit",
    operation_id = "create_recovery_kit",
    tag = "admin",
    responses(
        (status = 201, description = "The kit, shown once", body = RecoveryKit),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`forbidden`: not an instance admin; `step_up_required`: confirm the sign-in first; `password_change_required`; `second_factor_required`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`data_key_unavailable`: the server's key file does not open the data key (`kalibri admin recover-data-key`)", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn create(
    State(state): State<AppState>,
    admin: AdminUser,
    _fresh: StepUp,
    client: ClientIp,
) -> Result<Response, ApiError> {
    let unlocked = state.keys.unlocked(&state.pool).await.map_err(key_error)?;
    let backup_identity = read_backup_identity(&state.config.secrets_dir)?;
    let code = RecoveryCode::generate();
    let wrapped = field::wrap_with_recovery_code(&unlocked.data_key, &code);

    let mut tx = state.pool.begin().await?;
    let replaced = key_slots::recovery(&mut *tx).await?.is_some();
    let created_at = key_slots::put(&mut *tx, key_slots::RECOVERY, &wrapped).await?;
    db::audit::record(
        &mut tx,
        Some(admin.0.id()),
        Action::RecoveryKitCreated,
        None,
        Some(client.0),
        json!({ "backup_key_included": backup_identity.is_some(), "replaced": replaced }),
    )
    .await?;
    let settings = db::instance::settings(&mut *tx).await?;
    tx.commit().await?;

    let kit = RecoveryKit {
        recovery_code: code.to_text().as_str().to_owned(),
        backup_identity: backup_identity.map(|text| text.as_str().to_owned()),
        created_at,
        instance_name: settings.instance_name,
        public_url: state.config.public_url.clone(),
    };
    Ok((StatusCode::CREATED, Json(kit)).into_response())
}

/// `POST /admin/recovery-kit/confirm`: the admin has stored the kit away from
/// the server. Calling it again changes nothing.
#[utoipa::path(
    post,
    path = "/recovery-kit/confirm",
    operation_id = "confirm_recovery_kit",
    tag = "admin",
    responses(
        (status = 200, description = "Confirmed; the state of the kit now", body = RecoveryKitStatus),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`forbidden`: not an instance admin; `password_change_required`; `second_factor_required`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`recovery_kit_missing`: there is no kit to confirm", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn confirm(
    State(state): State<AppState>,
    admin: AdminUser,
    client: ClientIp,
) -> Result<Json<RecoveryKitStatus>, ApiError> {
    let mut tx = state.pool.begin().await?;
    let Some((_, newly)) = key_slots::confirm_recovery(&mut *tx).await? else {
        return Err(ApiError::Conflict("recovery_kit_missing"));
    };
    if newly {
        db::audit::record(
            &mut tx,
            Some(admin.0.id()),
            Action::RecoveryKitConfirmed,
            None,
            Some(client.0),
            json!({}),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Json(status(&state).await?))
}

/// Whether the wizard may be finished: a kit exists and is confirmed.
pub async fn confirmed(executor: impl sqlx::PgExecutor<'_>) -> Result<bool, sqlx::Error> {
    Ok(key_slots::recovery(executor)
        .await?
        .is_some_and(|slot| slot.confirmed_at.is_some()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets_dir::tests::TempDir;

    #[test]
    fn the_backup_key_is_read_only_when_it_looks_like_an_age_identity() {
        let dir = TempDir::new("kit-identity");
        assert!(read_backup_identity(&dir.0).unwrap().is_none());
        assert!(!backup_identity_on_server(&dir.0));

        let file = dir.0.join(BACKUP_IDENTITY_FILE);
        // Made up and too short for a real key.
        let identity =
            "# created: 2026-12-28\n# public key: age1demo\nAGE-SECRET-KEY-1DEMO-NOT-A-KEY\n";
        fs::write(&file, identity).unwrap();
        assert!(backup_identity_on_server(&dir.0));
        assert_eq!(
            read_backup_identity(&dir.0).unwrap().unwrap().as_str(),
            identity
        );

        fs::write(&file, "not a key\n").unwrap();
        assert!(read_backup_identity(&dir.0).is_err());
        fs::write(&file, "x".repeat(20_000)).unwrap();
        assert!(read_backup_identity(&dir.0).is_err());
    }
}
