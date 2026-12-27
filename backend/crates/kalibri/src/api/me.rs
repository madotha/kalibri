//! `/me`: the signed-in user's account, password and sessions.

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::CurrentUser,
    api::{
        extract::{ApiJson, ApiPath},
        totp::{Checked, Factor, check_code, code_failed, locked},
    },
    auth::{
        AuthMethod, SessionState,
        attempt::{self, Attempt, Kind},
        password::{self, Verified},
        second_factor_required,
        session::{ABSOLUTE_LIFETIME, Token, short_user_agent},
        throttle::{totp_hash, user_hash},
        username,
    },
    client_ip::ClientIp,
    config::Config,
    db::{self, audit::Action, users::Profile},
    error::{ApiError, ProblemDoc},
    web::AppState,
};

/// Wrong current passwords in one session before it is ended.
pub const MAX_PASSWORD_FAILURES_PER_SESSION: i32 = 10;

/// The signed-in user's own account. Later steps add what the app needs at its
/// start (the inventory).
#[derive(Debug, Serialize, ToSchema)]
#[allow(clippy::struct_excessive_bools)] // independent facts of one account and session
pub struct MeResponse {
    pub id: Uuid,
    pub username: String,
    pub display_name: String,
    pub is_admin: bool,
    pub must_change_password: bool,
    /// `None`: the instance default.
    pub language: Option<String>,
    /// The theme.
    #[schema(value_type = ColorMode)]
    pub color_mode: String,
    /// An instance admin, and the first-run wizard is not finished: the app
    /// shows the wizard.
    pub setup_pending: bool,
    /// The account has a second factor (TOTP).
    pub second_factor_enabled: bool,
    /// The account must set up its second factor before anything else (the
    /// instance requires one and it has none): the app shows the set-up.
    pub second_factor_setup_required: bool,
}

/// The values of `color_mode` (the database allows only these), for the
/// `OpenAPI` document.
#[derive(ToSchema)]
#[schema(rename_all = "lowercase")]
#[allow(dead_code)] // never built: describes the column for the API document
pub enum ColorMode {
    System,
    Light,
    Dark,
}

impl MeResponse {
    /// `auth_method`: how the session was started (single sign-on leaves the
    /// second factor to the provider).
    #[must_use]
    pub fn new(profile: Profile, config: &Config, auth_method: AuthMethod) -> Self {
        let second_factor_setup_required = auth_method == AuthMethod::Password
            && !profile.has_second_factor
            && second_factor_required(config, profile.second_factor_required);
        Self {
            id: profile.id,
            username: profile.username,
            display_name: profile.display_name,
            is_admin: profile.is_admin,
            must_change_password: profile.must_change_password,
            language: profile.language,
            color_mode: profile.color_mode,
            setup_pending: profile.setup_pending,
            second_factor_enabled: profile.has_second_factor,
            second_factor_setup_required,
        }
    }
}

/// `GET /me`. Also answers while the second factor must be set up (the app
/// reads `second_factor_setup_required` from it).
#[utoipa::path(
    get,
    path = "/me",
    tag = "me",
    responses(
        (status = 200, description = "The account", body = MeResponse),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`password_change_required`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn me(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<MeResponse>, ApiError> {
    let profile = db::users::profile(&state.pool, user.id())
        .await?
        .ok_or(ApiError::Unauthorized)?;
    Ok(Json(MeResponse::new(
        profile,
        &state.config,
        user.0.auth_method,
    )))
}

/// One of the user's sessions (device and last use). Never the token or its hash.
#[derive(Debug, Serialize, ToSchema)]
pub struct SessionInfo {
    pub id: Uuid,
    /// The session this request was made with.
    pub current: bool,
    pub auth_method: String,
    #[serde(with = "time::serde::rfc3339")]
    pub signed_in_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub last_seen_at: OffsetDateTime,
    pub user_agent: Option<String>,
}

/// `GET /me/sessions`: the user's own live sessions, most recently used first.
#[utoipa::path(
    get,
    path = "/me/sessions",
    tag = "me",
    responses(
        (status = 200, description = "Most recently used first", body = Vec<SessionInfo>),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`password_change_required`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn sessions(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<Vec<SessionInfo>>, ApiError> {
    let list = db::sessions::list_of_user(&state.pool, user.id()).await?;
    Ok(Json(
        list.into_iter()
            .map(|session| SessionInfo {
                current: session.id == user.session_id(),
                id: session.id,
                auth_method: session.auth_method,
                signed_in_at: session.authenticated_at,
                last_seen_at: session.last_seen_at,
                user_agent: session.user_agent,
            })
            .collect(),
    ))
}

/// `DELETE /me/sessions/{id}`: signs out one of the user's own sessions ("lost
/// phone"). Someone else's session ID gives `404`, exactly like an unknown one.
#[utoipa::path(
    delete,
    path = "/me/sessions/{id}",
    tag = "me",
    params(("id" = Uuid, Path, description = "Session ID from the list")),
    responses(
        (status = 204, description = "Signed out (removes the cookie if it was this session)"),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`password_change_required`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: no such session of this user", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn revoke_session(
    State(state): State<AppState>,
    user: CurrentUser,
    client: ClientIp,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Response, ApiError> {
    let mut tx = state.pool.begin().await?;
    if !db::sessions::delete_own(&mut *tx, id, user.id()).await? {
        return Err(ApiError::NotFound);
    }
    db::audit::record(
        &mut tx,
        Some(user.id()),
        Action::SessionRevoked,
        Some(("session", id)),
        Some(client.0),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    if user.session_id() == id {
        return Ok((
            StatusCode::NO_CONTENT,
            [(header::SET_COOKIE, state.auth.cookie.clear())],
        )
            .into_response());
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// How many sessions "sign out everywhere else" ended.
#[derive(Debug, Serialize, ToSchema)]
pub struct EndedSessions {
    pub ended: u64,
}

/// `POST /me/sessions/end-others`: signs out every other session of the user;
/// this one stays.
#[utoipa::path(
    post,
    path = "/me/sessions/end-others",
    tag = "me",
    responses(
        (status = 200, description = "How many sessions were ended", body = EndedSessions),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`password_change_required`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn end_other_sessions(
    State(state): State<AppState>,
    user: CurrentUser,
    client: ClientIp,
) -> Result<Json<EndedSessions>, ApiError> {
    let mut tx = state.pool.begin().await?;
    let ended = db::sessions::delete_others_of_user(&mut *tx, user.id(), user.session_id()).await?;
    db::audit::record(
        &mut tx,
        Some(user.id()),
        Action::OtherSessionsRevoked,
        None,
        Some(client.0),
        json!({ "ended": ended }),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(EndedSessions { ended }))
}

/// No `Debug`: the passwords must not end up in a log line by accident.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ChangePassword {
    pub current_password: String,
    pub new_password: String,
    /// Instance admins only: a new username at the same time (first run:
    /// another name than `admin`). Same rules as at sign-in: ASCII letters,
    /// digits, `.`, `_`, `-`, 1 to 64 characters, stored in lower case. Empty
    /// or left out: unchanged.
    #[serde(default)]
    pub new_username: Option<String>,
}

/// The rules of a password change, before any password check (they need none
/// and reveal nothing): the new username, if one is to be set, else `None`.
async fn check_change(
    state: &AppState,
    profile: &db::users::Profile,
    body: &ChangePassword,
) -> Result<Option<String>, ApiError> {
    let new_username = match body.new_username.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(_) if !profile.is_admin => return Err(ApiError::field("new_username", "not_allowed")),
        Some(typed) => match username::canonical(typed) {
            None => return Err(ApiError::field("new_username", "invalid")),
            Some(name) if name == profile.username => None,
            Some(name) => Some(name),
        },
    };
    let username = new_username.as_deref().unwrap_or(&profile.username);
    if let Err(rejected) = password::check_new(&body.new_password, username) {
        return Err(ApiError::field("new_password", rejected.code()));
    }
    // Only admins get here; for them "taken" reveals nothing new. Checked
    // again when renaming (a concurrent rename).
    if let Some(name) = &new_username
        && db::users::id_by_username(&state.pool, name)
            .await?
            .is_some()
    {
        return Err(ApiError::field("new_username", "taken"));
    }
    if body.current_password == body.new_password {
        return Err(ApiError::field("new_password", "unchanged"));
    }
    Ok(new_username)
}

/// `POST /me/password`: a new password, typed with the current one. Ends every
/// session of the user, including other devices, and starts a new one for this
/// browser (new ID). The new password: 12 to 128 characters, not a common
/// password, not the (new) username, not the current one. Wrong current
/// passwords are paused like sign-ins; after 10 in one session the session
/// ends (401). Instance admins may change their username in the same step.
/// Allowed for a session that must change its password.
#[utoipa::path(
    post,
    path = "/me/password",
    tag = "me",
    request_body = ChangePassword,
    responses(
        (status = 204, description = "Changed; sets the cookie of a new session"),
        (status = 401, description = "`unauthorized`: not signed in, or the session ended after too many wrong current passwords", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`current_password`: `incorrect`; `new_password`: `too_short`, `too_long`, `too_common`, `same_as_username`, `unchanged`; `new_username`: `invalid`, `taken`, `not_allowed`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 429, description = "`too_many_requests`: rate limit or pause; see `Retry-After`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 503, description = "`busy`: too many password checks at once; see `Retry-After`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn change_password(
    State(state): State<AppState>,
    user: CurrentUser,
    client: ClientIp,
    headers: HeaderMap,
    ApiJson(body): ApiJson<ChangePassword>,
) -> Result<Response, ApiError> {
    let profile = db::users::profile(&state.pool, user.id())
        .await?
        .ok_or(ApiError::Unauthorized)?;
    let new_username = check_change(&state, &profile, &body).await?;
    // The strict rate limit comes before any password work.
    let limited = attempt::limit(&state, client, Kind::PasswordChange).await?;
    let stored = db::users::password_hash(&state.pool, user.id()).await?;
    // Guessing the current password here is paused like sign-ins, counted per
    // user; too many wrong guesses end the session. An account without a
    // password (single sign-on only) is checked against the dummy hash and
    // never matches.
    let attempt = limited
        .begin(&state, user_hash(user.id()), Some(user.id()))
        .await?;
    let verified = attempt
        .unless_error(
            &state,
            state
                .auth
                .hasher
                .verify(&body.current_password, stored.as_deref())
                .await,
        )
        .await?;
    if verified == Verified::No {
        return Ok(wrong_password(&state, &user, attempt, "current_password").await);
    }
    let hash = attempt
        .unless_error(&state, state.auth.hasher.hash(&body.new_password).await)
        .await?;

    let token = Token::generate();
    let mut tx = state.pool.begin().await?;
    // A concurrent change (or a sign-in rehash) in between: refuse, the user
    // retries with the password that is now current.
    let current = db::users::password_hash_for_update(&mut *tx, user.id()).await?;
    if current != stored {
        return Err(ApiError::field("current_password", "incorrect"));
    }
    attempt.succeeded(&mut tx).await?;
    if let Some(name) = &new_username {
        if !db::users::rename(&mut *tx, user.id(), name).await? {
            return Err(ApiError::field("new_username", "taken"));
        }
        db::audit::record(
            &mut tx,
            Some(user.id()),
            Action::UsernameChanged,
            Some(("user", user.id())),
            Some(client.0),
            json!({ "from": profile.username, "to": name }),
        )
        .await?;
    }
    db::users::set_password(&mut *tx, user.id(), &hash).await?;
    // Every device signs in again; this browser gets a new session.
    let ended = db::sessions::delete_all_of_user(&mut *tx, user.id()).await?;
    let session_id = db::sessions::create(
        &mut *tx,
        &token.hash(),
        user.id(),
        SessionState::Active.as_str(),
        user.0.auth_method.as_str(),
        short_user_agent(&headers).as_deref(),
    )
    .await?;
    // The password alone is no step-up for an account with a second factor:
    // the new session keeps the time of the last full proof.
    if user.0.has_second_factor {
        db::sessions::set_authenticated_at(&mut *tx, session_id, user.0.authenticated_at).await?;
    }
    db::audit::record(
        &mut tx,
        Some(user.id()),
        Action::PasswordChanged,
        Some(("session", session_id)),
        Some(client.0),
        json!({ "forced": profile.must_change_password, "other_sessions_ended": ended.saturating_sub(1) }),
    )
    .await?;
    tx.commit().await?;
    tracing::info!(user_id = %user.id(), "password changed");

    Ok((
        StatusCode::NO_CONTENT,
        [(
            header::SET_COOKIE,
            state.auth.cookie.set(&token, ABSOLUTE_LIFETIME),
        )],
    )
        .into_response())
}

/// Wrong password typed by a signed-in user (at a password change or a
/// step-up): counted for the pauses and audited; the answer names `field` as
/// `incorrect`. After [`MAX_PASSWORD_FAILURES_PER_SESSION`] in one session,
/// the session ends (401, and the cookie is removed).
pub async fn wrong_password(
    state: &AppState,
    user: &CurrentUser,
    attempt: Attempt,
    field: &str,
) -> Response {
    let client = attempt.client();
    let answer = attempt
        .failed(state, ApiError::field(field, "incorrect"))
        .await;
    let session_id = user.session_id();
    let ended: Result<bool, ApiError> = async {
        let count = db::sessions::add_password_failure(&state.pool, session_id).await?;
        if count < MAX_PASSWORD_FAILURES_PER_SESSION {
            return Ok(false);
        }
        let mut tx = state.pool.begin().await?;
        db::sessions::delete(&mut *tx, session_id).await?;
        db::audit::record(
            &mut tx,
            Some(user.id()),
            Action::SessionEnded,
            Some(("session", session_id)),
            Some(client.0),
            json!({ "reason": "password_failures" }),
        )
        .await?;
        tx.commit().await?;
        Ok(true)
    }
    .await;
    match ended {
        Ok(true) => {
            let mut response = ApiError::Unauthorized.into_response();
            response
                .headers_mut()
                .append(header::SET_COOKIE, state.auth.cookie.clear());
            response
        }
        Ok(false) => answer.into_response(),
        Err(error) => error.into_response(),
    }
}

/// No `Debug`: the password and the code must not end up in a log line.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct StepUpRequest {
    pub password: String,
    /// A TOTP code or a recovery code; required when the account has a second
    /// factor, ignored otherwise.
    #[serde(default)]
    pub code: Option<String>,
}

/// `POST /me/step-up`: the user proves again who they are (the password, and
/// a TOTP or recovery code when the account has a second factor). For the
/// next 10 minutes routes that need a fresh sign-in accept this session.
/// Wrong passwords count like a wrong current password at a password change
/// (also towards the 10 that end the session); wrong codes like the code step
/// of a sign-in. Accounts with single sign-on may renew it at their provider
/// instead (`POST /me/oidc/step-up`).
#[utoipa::path(
    post,
    path = "/me/step-up",
    tag = "me",
    request_body = StepUpRequest,
    responses(
        (status = 204, description = "Confirmed: fresh for 10 minutes"),
        (status = 401, description = "`unauthorized`: not signed in, or the session ended after too many wrong passwords", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`password_change_required`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`password`: `incorrect`; `code`: `required`, `incorrect`, `locked` (TOTP codes refused after 100 wrong ones: use a recovery code)", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 429, description = "`too_many_requests`: rate limit or pause; see `Retry-After`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 503, description = "`busy`: too many password checks at once; see `Retry-After`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn step_up(
    State(state): State<AppState>,
    user: CurrentUser,
    client: ClientIp,
    ApiJson(body): ApiJson<StepUpRequest>,
) -> Result<Response, ApiError> {
    let id = user.id();
    let has_second_factor = db::totp::is_enabled(&state.pool, id).await?;
    let code = body
        .code
        .as_deref()
        .map(str::trim)
        .filter(|code| !code.is_empty());
    if has_second_factor && code.is_none() {
        return Err(ApiError::field("code", "required"));
    }
    let limited = attempt::limit(&state, client, Kind::PasswordCheck).await?;
    let password_attempt = limited.begin(&state, user_hash(id), Some(id)).await?;
    let stored = db::users::password_hash(&state.pool, id).await?;
    let verified = password_attempt
        .unless_error(
            &state,
            state
                .auth
                .hasher
                .verify(&body.password, stored.as_deref())
                .await,
        )
        .await?;
    if verified == Verified::No {
        return Ok(wrong_password(&state, &user, password_attempt, "password").await);
    }
    {
        let mut conn = state.pool.acquire().await?;
        password_attempt.succeeded(&mut conn).await?;
    }
    let mut tx = state.pool.begin().await?;
    let factor = match code {
        Some(code) if has_second_factor => {
            let code_attempt = limited
                .checking(Kind::Totp)
                .begin(&state, totp_hash(id), Some(id))
                .await?;
            match check_code(&state, &mut tx, id, code).await? {
                Checked::Accepted { factor, .. } => {
                    code_attempt.succeeded(&mut tx).await?;
                    Some(factor)
                }
                Checked::Wrong => {
                    drop(tx);
                    return Err(code_failed(
                        &state,
                        code_attempt,
                        id,
                        ApiError::field("code", "incorrect"),
                    )
                    .await);
                }
                Checked::Locked => {
                    drop(tx);
                    return Err(code_attempt.abandoned(&state, locked()).await);
                }
                // Switched off meanwhile: the password alone is the proof now.
                Checked::NotEnabled => {
                    code_attempt.abandoned(&state, ApiError::Unauthorized).await;
                    None
                }
            }
        }
        _ => None,
    };
    db::sessions::stepped_up(&mut *tx, user.session_id()).await?;
    db::audit::record(
        &mut tx,
        Some(id),
        Action::StepUp,
        Some(("session", user.session_id())),
        Some(client.0),
        json!({ "second_factor": factor.map(Factor::as_str) }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}
