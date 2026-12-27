//! `/me/totp`: the signed-in user's second factor (status, set-up, recovery
//! codes, switching it off), and the code check shared with the code step of
//! the sign-in and the step-up. Ported from Gefuel; where Gefuel asked for the
//! password (and a code) in the body, Kalibri takes the step-up
//! ([`StepUp`]: password and second factor within the last 10 minutes).

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::{CurrentUser, StepUp},
    api::extract::ApiJson,
    auth::{
        AuthMethod,
        attempt::{self, Attempt, Kind},
        second_factor_required,
        totp::{self, Code},
    },
    client_ip::ClientIp,
    db::{self, audit::Action},
    error::{ApiError, ProblemDoc},
    web::AppState,
};

/// A code from the authenticator app (6 digits) or one of the recovery codes.
/// No `Debug`: a code must not end up in a log line.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct TotpCode {
    /// Spaces and hyphens are ignored; recovery codes are not case-sensitive.
    pub code: String,
}

/// Which second factor was accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Factor {
    Totp,
    RecoveryCode,
}

impl Factor {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Totp => "totp",
            Self::RecoveryCode => "recovery_code",
        }
    }
}

/// The outcome of a code check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checked {
    /// Accepted; `failed_codes`: wrong codes since the last accepted one
    /// (the count starts again now).
    Accepted { factor: Factor, failed_codes: i32 },
    /// Wrong, replayed, malformed, or (TOTP) not decryptable: count it with
    /// [`code_failed`].
    Wrong,
    /// A TOTP code while TOTP codes are refused after too many wrong ones
    /// (not checked, not counted); a recovery code still works.
    Locked,
    /// The user has no confirmed authenticator (any more).
    NotEnabled,
}

/// Checks a typed code against the user's confirmed authenticator, in the
/// caller's transaction (the row stays locked until it ends, so the same code
/// cannot pass twice at once). A TOTP code counts only for a step later than
/// the last one used; a recovery code is used up.
pub async fn check_code(
    state: &AppState,
    conn: &mut PgConnection,
    user_id: Uuid,
    typed: &str,
) -> Result<Checked, ApiError> {
    let Some(credential) = db::totp::find_for_update(&mut *conn, user_id).await? else {
        return Ok(Checked::NotEnabled);
    };
    if !credential.confirmed() {
        return Ok(Checked::NotEnabled);
    }
    let key = state.config.secret_key.expose();
    let factor = match totp::parse_code(typed) {
        Code::Totp(code) => {
            if credential.failed_codes >= totp::LOCK_AFTER_FAILED_CODES {
                return Ok(Checked::Locked);
            }
            let Some(secret) = totp::decrypt(key, user_id, &credential.secret_enc) else {
                // SECRET_KEY was changed (or the row damaged): the authenticator
                // cannot work any more; a reset is needed.
                tracing::error!(%user_id, "TOTP secret cannot be decrypted; was SECRET_KEY changed?");
                return Ok(Checked::Wrong);
            };
            let now = state.auth.totp_clock.step();
            let Some(step) =
                totp::matching_step(secret.expose(), &code, now, credential.last_step())
            else {
                return Ok(Checked::Wrong);
            };
            let step = i64::try_from(step).map_err(ApiError::internal)?;
            db::totp::use_step(&mut *conn, user_id, step).await?;
            Factor::Totp
        }
        Code::Recovery(normal) => {
            let hash = totp::recovery_hash(key, user_id, &normal);
            if !db::totp::use_recovery_code(&mut *conn, user_id, &hash).await? {
                return Ok(Checked::Wrong);
            }
            Factor::RecoveryCode
        }
        Code::Malformed => return Ok(Checked::Wrong),
    };
    db::totp::clear_failures(&mut *conn, user_id).await?;
    Ok(Checked::Accepted {
        factor,
        failed_codes: credential.failed_codes,
    })
}

/// A wrong code: counted for the account (towards refusing TOTP codes after
/// 100, kept until a code is accepted) and as a failed attempt (the pauses).
/// Call after the check's transaction ended. Returns `answer`.
pub async fn code_failed(
    state: &AppState,
    attempt: Attempt,
    user_id: Uuid,
    answer: ApiError,
) -> ApiError {
    let locked_now: Result<(), ApiError> = async {
        let mut conn = state.pool.acquire().await?;
        if db::totp::count_failure(&mut *conn, user_id).await?
            == Some(totp::LOCK_AFTER_FAILED_CODES)
        {
            tracing::warn!(%user_id, "TOTP codes refused after too many wrong ones");
            db::audit::record(
                &mut conn,
                Some(user_id),
                Action::TotpLocked,
                Some(("user", user_id)),
                Some(attempt.client().0),
                json!({}),
            )
            .await?;
        }
        Ok(())
    }
    .await;
    if let Err(error) = locked_now {
        return error;
    }
    attempt.failed(state, answer).await
}

/// The answer to a TOTP code while they are refused.
#[must_use]
pub fn locked() -> ApiError {
    ApiError::field("code", "locked")
}

/// Whether TOTP is on for the signed-in user.
#[derive(Debug, Serialize, ToSchema)]
pub struct TotpStatus {
    pub enabled: bool,
    /// Unused recovery codes (0 while TOTP is off).
    pub recovery_codes_left: i64,
    /// The instance requires a second factor for this account: it cannot be
    /// switched off for good (switching it off leads straight to a new set-up).
    pub required: bool,
}

/// `GET /me/totp`: the state of the user's second factor. Never the secret.
#[utoipa::path(
    get,
    path = "/me/totp",
    operation_id = "me_totp_status",
    tag = "me",
    responses(
        (status = 200, description = "Status of the second factor", body = TotpStatus),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`password_change_required`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn status(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<TotpStatus>, ApiError> {
    let enabled = db::totp::is_enabled(&state.pool, user.id()).await?;
    let recovery_codes_left = if enabled {
        db::totp::recovery_codes_left(&state.pool, user.id()).await?
    } else {
        0
    };
    let setting = db::instance::settings(&state.pool).await?;
    Ok(Json(TotpStatus {
        enabled,
        recovery_codes_left,
        required: user.0.auth_method == AuthMethod::Password
            && second_factor_required(&state.config, setting.require_second_factor),
    }))
}

/// A new secret, to be put into an authenticator app and confirmed with a code.
#[derive(Serialize, ToSchema)]
pub struct TotpSetup {
    /// The secret in base 32, for typing into the app by hand. Shown only in
    /// this answer.
    pub secret: String,
    /// `otpauth://` Key URI: a tap on it opens the authenticator app on the
    /// same phone; the QR code holds the same text.
    pub otpauth_uri: String,
    /// The QR code of `otpauth_uri`: one string per row, `1` dark and `0`
    /// light modules, without the quiet zone. Drawn by the app itself.
    pub qr_rows: Vec<String>,
}

/// `POST /me/totp/setup`: starts setting up TOTP with a new secret (a set-up
/// that was started but not confirmed is replaced). Needs a step-up. TOTP is
/// on only after `POST /me/totp/confirm`. Allowed while the set-up is forced.
#[utoipa::path(
    post,
    path = "/me/totp/setup",
    tag = "me",
    responses(
        (status = 200, description = "The new secret; it is shown only now", body = TotpSetup),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`step_up_required`: sign in again first (`POST /me/step-up`); `password_change_required`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`totp_already_enabled`: switch it off first", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn setup(
    State(state): State<AppState>,
    StepUp(user): StepUp,
) -> Result<Json<TotpSetup>, ApiError> {
    let profile = db::users::profile(&state.pool, user.id())
        .await?
        .ok_or(ApiError::Unauthorized)?;
    let secret = totp::new_secret();
    let stored = totp::encrypt(state.config.secret_key.expose(), user.id(), &secret);
    if !db::totp::start(&state.pool, user.id(), &stored).await? {
        return Err(ApiError::Conflict("totp_already_enabled"));
    }
    let instance = db::instance::settings(&state.pool).await?;
    let otpauth_uri =
        totp::otpauth_uri(&instance.instance_name, &profile.username, secret.expose());
    Ok(Json(TotpSetup {
        secret: totp::secret_base32(secret.expose()),
        qr_rows: totp::qr_rows(&otpauth_uri),
        otpauth_uri,
    }))
}

/// The recovery codes, shown once.
#[derive(Serialize, ToSchema)]
pub struct RecoveryCodes {
    /// 10 codes; each can be used once instead of a TOTP code. Only their
    /// hashes are stored: this is the only time they can be seen.
    pub recovery_codes: Vec<String>,
}

/// `POST /me/totp/confirm`: confirms the set-up with a code from the app. TOTP
/// is on from now, and the answer holds the 10 recovery codes. Every other
/// session of the user ends. Needs a step-up.
#[utoipa::path(
    post,
    path = "/me/totp/confirm",
    tag = "me",
    request_body = TotpCode,
    responses(
        (status = 200, description = "TOTP is on", body = RecoveryCodes),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`step_up_required`: sign in again first; `password_change_required`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`totp_not_started` (no set-up running) or `totp_already_enabled`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`code`: `incorrect`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 429, description = "`too_many_requests`: rate limit; see `Retry-After`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn confirm(
    State(state): State<AppState>,
    StepUp(user): StepUp,
    client: ClientIp,
    ApiJson(body): ApiJson<TotpCode>,
) -> Result<Json<RecoveryCodes>, ApiError> {
    // Guessing here gains nothing (the user made the secret), but every code
    // check is rate limited.
    attempt::limit(&state, client, Kind::Totp).await?;
    let id = user.id();
    let mut tx = state.pool.begin().await?;
    let credential = db::totp::find_for_update(&mut tx, id)
        .await?
        .ok_or(ApiError::Conflict("totp_not_started"))?;
    if credential.confirmed() {
        return Err(ApiError::Conflict("totp_already_enabled"));
    }
    let secret = totp::decrypt(state.config.secret_key.expose(), id, &credential.secret_enc)
        .ok_or(ApiError::Conflict("totp_not_started"))?;
    let Code::Totp(code) = totp::parse_code(&body.code) else {
        return Err(ApiError::field("code", "incorrect"));
    };
    let now = state.auth.totp_clock.step();
    let step = totp::matching_step(secret.expose(), &code, now, None)
        .ok_or_else(|| ApiError::field("code", "incorrect"))?;
    db::totp::confirm(
        &mut *tx,
        id,
        i64::try_from(step).map_err(ApiError::internal)?,
    )
    .await?;
    let codes = new_recovery_codes(&mut tx, state.config.secret_key.expose(), id).await?;
    let sessions_ended =
        db::sessions::delete_others_of_user(&mut *tx, id, user.session_id()).await?;
    db::audit::record(
        &mut tx,
        Some(id),
        Action::TotpEnabled,
        Some(("user", id)),
        Some(client.0),
        json!({ "sessions_ended": sessions_ended }),
    )
    .await?;
    tx.commit().await?;
    tracing::info!(user_id = %id, "second factor set up");
    Ok(Json(codes))
}

/// Makes 10 new recovery codes and stores their hashes in place of the old ones.
async fn new_recovery_codes(
    conn: &mut PgConnection,
    secret_key: &kalibri_crypto::Key,
    user_id: Uuid,
) -> Result<RecoveryCodes, ApiError> {
    let codes = totp::new_recovery_codes();
    let hashes: Vec<Vec<u8>> = codes
        .iter()
        .map(|code| totp::recovery_hash(secret_key, user_id, &code.expose().replace('-', "")))
        .collect();
    db::totp::replace_recovery_codes(conn, user_id, &hashes).await?;
    Ok(RecoveryCodes {
        recovery_codes: codes.iter().map(|code| code.expose().clone()).collect(),
    })
}

/// `POST /me/totp/disable`: switches TOTP off and deletes the recovery codes.
/// Needs a step-up (the password and a code within the last 10 minutes).
/// Every other session of the user ends. While the instance requires a second
/// factor, the account is then asked to set up a new one (a new phone).
#[utoipa::path(
    post,
    path = "/me/totp/disable",
    tag = "me",
    responses(
        (status = 204, description = "TOTP is off; the recovery codes are deleted"),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`step_up_required`: sign in again first; `password_change_required`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`totp_not_enabled`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn disable(
    State(state): State<AppState>,
    StepUp(user): StepUp,
    client: ClientIp,
) -> Result<Response, ApiError> {
    let id = user.id();
    let mut tx = state.pool.begin().await?;
    if !db::totp::remove(&mut tx, id).await? {
        return Err(ApiError::Conflict("totp_not_enabled"));
    }
    let sessions_ended =
        db::sessions::delete_others_of_user(&mut *tx, id, user.session_id()).await?;
    db::audit::record(
        &mut tx,
        Some(id),
        Action::TotpDisabled,
        Some(("user", id)),
        Some(client.0),
        json!({ "sessions_ended": sessions_ended }),
    )
    .await?;
    tx.commit().await?;
    tracing::info!(user_id = %id, "second factor switched off");
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `POST /me/totp/recovery-codes`: replaces the recovery codes with 10 new ones
/// (the old ones stop working). Needs a step-up.
#[utoipa::path(
    post,
    path = "/me/totp/recovery-codes",
    tag = "me",
    responses(
        (status = 200, description = "The new recovery codes, shown only now", body = RecoveryCodes),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`step_up_required`: sign in again first; `password_change_required`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`totp_not_enabled`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn renew_recovery_codes(
    State(state): State<AppState>,
    StepUp(user): StepUp,
    client: ClientIp,
) -> Result<Json<RecoveryCodes>, ApiError> {
    let id = user.id();
    let mut tx = state.pool.begin().await?;
    match db::totp::find_for_update(&mut tx, id).await? {
        Some(credential) if credential.confirmed() => {}
        _ => return Err(ApiError::Conflict("totp_not_enabled")),
    }
    let codes = new_recovery_codes(&mut tx, state.config.secret_key.expose(), id).await?;
    db::audit::record(
        &mut tx,
        Some(id),
        Action::TotpRecoveryCodesRenewed,
        Some(("user", id)),
        Some(client.0),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(codes))
}
