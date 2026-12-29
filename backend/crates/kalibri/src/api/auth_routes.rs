//! `/auth`: what the sign-in page offers, password sign-in, its second step
//! (the TOTP or recovery code), and sign-out. Single sign-on is in
//! [`super::oidc`].

use axum::{
    Extension, Json,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    api::{
        extract::ApiJson,
        me::MeResponse,
        totp::{Checked, TotpCode, check_code, code_failed, locked},
    },
    auth::{
        AuthMethod, PasswordLogin, PendingSession, Principal, SessionState,
        attempt::{self, Kind},
        password::Verified,
        session::{
            ABSOLUTE_LIFETIME, PENDING_CODE_ATTEMPTS, PENDING_LIFETIME, Token, short_user_agent,
        },
        throttle::{totp_hash, username_hash},
        username,
    },
    client_ip::ClientIp,
    db::{self, audit::Action},
    error::{ApiError, ProblemDoc},
    web::AppState,
};

/// What the sign-in page offers. Public: the page needs it before anyone is
/// signed in. Says nothing about accounts.
#[derive(Debug, Serialize, ToSchema)]
pub struct SignInOptions {
    /// Single sign-on is configured: the page shows its button.
    pub oidc_enabled: bool,
    /// The name for the button (`OIDC_NAME`); `null`: the app's generic label.
    pub oidc_name: Option<String>,
    /// `all`, or `break_glass`: the password form is for instance admins only
    /// (everyone else signs in through the provider). Always `all` while
    /// single sign-on is off.
    pub password_login: String,
}

/// `GET /auth/options`: what the sign-in page shows (the button of the
/// identity provider, whether the password form is for admins only).
#[utoipa::path(
    get,
    path = "/auth/options",
    tag = "auth",
    responses(
        (status = 200, description = "The ways to sign in", body = SignInOptions),
    )
)]
pub async fn options(State(state): State<AppState>) -> Result<Json<SignInOptions>, ApiError> {
    let stored = db::instance::password_login(&state.pool).await?;
    Ok(Json(SignInOptions {
        oidc_enabled: state.oidc.is_some(),
        oidc_name: state
            .oidc
            .as_ref()
            .and_then(|oidc| oidc.name().map(str::to_owned)),
        password_login: PasswordLogin::effective(&stored, state.oidc.is_some())
            .as_str()
            .to_owned(),
    }))
}

/// No `Debug`: the password must not end up in a log line by accident.
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

/// The password was right; the sign-in needs the second factor next.
#[derive(Debug, Serialize, ToSchema)]
pub struct SecondFactorRequired {
    /// The factor to send to `POST /auth/totp`: always `totp`.
    pub second_factor: String,
}

/// `POST /auth/login`: password sign-in. Unknown user, wrong password, disabled
/// account and an account without a password all get the same answer
/// (`401 invalid_credentials`) after the same work (one Argon2id check).
/// While the password form is limited to admins (break-glass), other users get
/// `403 password_login_disabled`, only after the right password.
/// Success without a second factor: `200` with the account and a cookie with a
/// new session. With TOTP on: `202` and the cookie of a session that can only
/// call `POST /auth/totp` (and sign-out), for 5 minutes.
#[utoipa::path(
    post,
    path = "/auth/login",
    tag = "auth",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "Signed in; sets the session cookie (a new session every time)", body = MeResponse),
        (status = 202, description = "Password right, TOTP on: sets the cookie of a session that waits 5 minutes for `POST /auth/totp`", body = SecondFactorRequired),
        (status = 401, description = "`invalid_credentials`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`password_login_disabled`: the password is right, but the password form is for instance admins only (break-glass); sign in through the identity provider", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`validation`: the body does not have the fields", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 429, description = "Rate limit or sign-in pause; see `Retry-After`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 503, description = "`busy`: too many password checks at once; see `Retry-After`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn login(
    State(state): State<AppState>,
    client: ClientIp,
    headers: HeaderMap,
    ApiJson(body): ApiJson<LoginRequest>,
) -> Result<Response, ApiError> {
    // The strict rate limit comes before any database work.
    let limited = attempt::limit(&state, client, Kind::Login).await?;
    // A name that breaks the username rules cannot exist; it is still checked
    // against the dummy hash and counted, so it answers like any other.
    let user = match username::canonical(&body.username) {
        Some(name) => db::users::find_for_login(&state.pool, &name).await?,
        None => None,
    };
    let attempt = limited
        .begin(
            &state,
            username_hash(&body.username),
            user.as_ref().map(|user| user.id),
        )
        .await?;

    let stored = user.as_ref().and_then(|user| user.password_hash.clone());
    let verified = attempt
        .unless_error(
            &state,
            state
                .auth
                .hasher
                .verify(&body.password, stored.as_deref())
                .await,
        )
        .await?;
    let (user, stored) = match (user, stored) {
        (Some(user), Some(stored)) if verified != Verified::No && !user.disabled => (user, stored),
        _ => return Err(attempt.failed(&state, ApiError::InvalidCredentials).await),
    };
    // Break-glass: the right password, but the form is for admins only. Not a
    // failure (the password was right), so nothing counts towards a pause.
    if !password_form_allowed(&state, user.is_admin).await? {
        audit_password_form_refused(&state, user.id, attempt.client()).await?;
        return Err(attempt
            .abandoned(&state, ApiError::PasswordLoginDisabled)
            .await);
    }
    // The new hash is optional: when the hasher is busy, it is redone next time.
    let rehashed = if verified == Verified::YesRehash {
        state.auth.hasher.hash(&body.password).await.ok()
    } else {
        None
    };

    let token = Token::generate();
    let mut tx = state.pool.begin().await?;
    // The password may have changed while it was being checked: the old one
    // must not open a session any more.
    let current = db::users::password_hash_for_update(&mut *tx, user.id).await?;
    if current.as_deref() != Some(stored.as_str()) {
        drop(tx);
        return Err(attempt.failed(&state, ApiError::InvalidCredentials).await);
    }
    if let Some(new_hash) = &rehashed {
        db::users::replace_hash(&mut *tx, user.id, &stored, new_hash).await?;
    }
    attempt.succeeded(&mut tx).await?;
    // A new session ID at every sign-in: whatever session the browser had
    // before (signed in, or waiting for its code) is ended, so a planted or old
    // session cannot carry over.
    if let Some(previous) = state.auth.cookie.read(&headers) {
        db::sessions::delete_by_token(&mut *tx, &previous.hash()).await?;
    }
    db::sessions::purge_expired_of_user(&mut *tx, user.id).await?;

    // A password sign-in of a user with TOTP waits for the code.
    if db::totp::is_enabled(&mut *tx, user.id).await? {
        let session_id = db::sessions::create(
            &mut *tx,
            &token.hash(),
            user.id,
            SessionState::TotpPending.as_str(),
            AuthMethod::Password.as_str(),
            short_user_agent(&headers).as_deref(),
        )
        .await?;
        db::audit::record(
            &mut tx,
            Some(user.id),
            Action::LoginTotpRequired,
            Some(("session", session_id)),
            Some(attempt.client().0),
            json!({}),
        )
        .await?;
        tx.commit().await?;
        let cookie = state.auth.cookie.set(&token, PENDING_LIFETIME);
        return Ok((
            StatusCode::ACCEPTED,
            [(header::SET_COOKIE, cookie)],
            Json(SecondFactorRequired {
                second_factor: "totp".to_owned(),
            }),
        )
            .into_response());
    }

    // Only a complete sign-in makes a network known.
    db::login_failures::remember_network(&mut tx, user.id, attempt.network).await?;
    let (me, _) = open_session(
        &state,
        &mut tx,
        &token,
        user.id,
        AuthMethod::Password,
        &headers,
        attempt.client(),
        json!({ "method": AuthMethod::Password.as_str() }),
    )
    .await?;
    tx.commit().await?;
    tracing::info!(user_id = %user.id, "login");
    Ok(signed_in(&state, &token, me))
}

/// Whether the password form is open to this user: always for admins, for
/// others unless it is limited to admins (break-glass).
async fn password_form_allowed(state: &AppState, is_admin: bool) -> Result<bool, ApiError> {
    if is_admin {
        return Ok(true);
    }
    let stored = db::instance::password_login(&state.pool).await?;
    Ok(PasswordLogin::effective(&stored, state.oidc.is_some()) == PasswordLogin::All)
}

/// Audits a refusal of the password form (break-glass), at most once a minute
/// per user.
async fn audit_password_form_refused(
    state: &AppState,
    user_id: Uuid,
    client: ClientIp,
) -> Result<(), ApiError> {
    if state
        .auth
        .limiters
        .audit_allowed(Action::PasswordLoginRefused.as_str(), user_id.as_bytes())
    {
        let mut conn = state.pool.acquire().await?;
        db::audit::record(
            &mut conn,
            Some(user_id),
            Action::PasswordLoginRefused,
            None,
            Some(client.0),
            json!({}),
        )
        .await?;
    }
    Ok(())
}

/// Creates the active session at the end of a sign-in and audits it, in the
/// caller's transaction. Returns the account for the answer and the new
/// session's ID.
#[allow(clippy::too_many_arguments)] // one sign-in, every fact of it
pub(crate) async fn open_session(
    state: &AppState,
    conn: &mut PgConnection,
    token: &Token,
    user_id: Uuid,
    auth_method: AuthMethod,
    headers: &HeaderMap,
    client: ClientIp,
    detail: Value,
) -> Result<(MeResponse, Uuid), ApiError> {
    let session_id = db::sessions::create(
        &mut *conn,
        &token.hash(),
        user_id,
        SessionState::Active.as_str(),
        auth_method.as_str(),
        short_user_agent(headers).as_deref(),
    )
    .await?;
    db::audit::record(
        &mut *conn,
        Some(user_id),
        Action::LoginSucceeded,
        Some(("session", session_id)),
        Some(client.0),
        detail,
    )
    .await?;
    let profile = db::users::profile(&mut *conn, user_id)
        .await?
        .ok_or(ApiError::InvalidCredentials)?;
    Ok((
        MeResponse::new(profile, &state.config, auth_method),
        session_id,
    ))
}

/// The answer to a complete sign-in: the account and the session cookie.
fn signed_in(state: &AppState, token: &Token, me: MeResponse) -> Response {
    let cookie = state.auth.cookie.set(token, ABSOLUTE_LIFETIME);
    ([(header::SET_COOKIE, cookie)], Json(me)).into_response()
}

/// A complete sign-in with TOTP.
#[derive(Debug, Serialize, ToSchema)]
pub struct TotpLoginResponse {
    #[serde(flatten)]
    pub me: MeResponse,
    /// Wrong codes typed for this account since its last accepted second
    /// factor. Shown to the user when above 0: someone who knows the password
    /// may have tried.
    pub failed_code_attempts: i32,
    /// Unused recovery codes left; the app suggests new ones when few are left.
    pub recovery_codes_left: i64,
}

/// `POST /auth/totp`: the second step of a sign-in with TOTP: a code from the
/// authenticator app, or one of the recovery codes. Only the session the
/// password step created may call it, within 5 minutes and for 3 wrong codes;
/// success replaces it with a new, signed-in session (new ID). Wrong and
/// replayed codes are counted and paused like wrong passwords (per account
/// and network, and per account from every network). After 100 wrong codes
/// since the last accepted one, TOTP codes are refused until a recovery code
/// or `kalibri admin reset-totp`.
#[utoipa::path(
    post,
    path = "/auth/totp",
    tag = "auth",
    request_body = TotpCode,
    responses(
        (status = 200, description = "Signed in; sets the cookie of a new session", body = TotpLoginResponse),
        (status = 401, description = "`unauthorized`: no password step waiting (or its 5 minutes are over); `totp_attempts_used_up`: the third wrong code ended the password step; `totp_reset`: TOTP was switched off meanwhile. Sign in again in every case", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`already_signed_in`: this session is signed in already", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`code`: `incorrect` (wrong, already used or too old), or `locked` (TOTP codes refused after 100 wrong ones: use a recovery code)", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 429, description = "Rate limit or pause; see `Retry-After`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn login_totp(
    State(state): State<AppState>,
    pending: PendingSession,
    client: ClientIp,
    headers: HeaderMap,
    ApiJson(body): ApiJson<TotpCode>,
) -> Result<Response, ApiError> {
    let limited = attempt::limit(&state, client, Kind::Totp).await?;
    let user_id = pending.user_id;
    let attempt = limited
        .begin(&state, totp_hash(user_id), Some(user_id))
        .await?;
    let mut tx = state.pool.begin().await?;
    let (factor, failed_codes) = match check_code(&state, &mut tx, user_id, &body.code).await? {
        Checked::Accepted {
            factor,
            failed_codes,
        } => (factor, failed_codes),
        Checked::Wrong => {
            drop(tx);
            let failures = db::sessions::add_code_failure(&state.pool, pending.session_id).await?;
            if failures.is_none_or(|count| count >= PENDING_CODE_ATTEMPTS) {
                db::sessions::delete(&state.pool, pending.session_id).await?;
                let answer = ApiError::SignInAgain("totp_attempts_used_up");
                let error = code_failed(&state, attempt, user_id, answer).await;
                return Ok(ended(&state, error));
            }
            let answer = ApiError::field("code", "incorrect");
            return Err(code_failed(&state, attempt, user_id, answer).await);
        }
        Checked::Locked => {
            drop(tx);
            return Err(attempt.abandoned(&state, locked()).await);
        }
        Checked::NotEnabled => {
            // Switched off or reset while the password step waited: nothing to
            // check, nothing counted; the password step is over.
            drop(tx);
            db::sessions::delete(&state.pool, pending.session_id).await?;
            let error = attempt
                .abandoned(&state, ApiError::SignInAgain("totp_reset"))
                .await;
            return Ok(ended(&state, error));
        }
    };
    // The waiting session is used up here; if it ended meanwhile, nothing
    // happened (the transaction, and with it the used code, is rolled back).
    if db::sessions::take_pending(&mut *tx, pending.session_id)
        .await?
        .is_none()
    {
        drop(tx);
        return Err(attempt.abandoned(&state, ApiError::Unauthorized).await);
    }
    attempt.succeeded(&mut tx).await?;
    db::login_failures::remember_network(&mut tx, user_id, attempt.network).await?;
    let recovery_codes_left = db::totp::recovery_codes_left(&mut *tx, user_id).await?;
    let token = Token::generate();
    let (me, _) = open_session(
        &state,
        &mut tx,
        &token,
        user_id,
        AuthMethod::Password,
        &headers,
        attempt.client(),
        json!({
            "method": AuthMethod::Password.as_str(),
            "second_factor": factor.as_str(),
            "recovery_codes_left": recovery_codes_left,
            "failed_code_attempts": failed_codes,
        }),
    )
    .await?;
    tx.commit().await?;
    tracing::info!(%user_id, "login");
    let cookie = state.auth.cookie.set(&token, ABSOLUTE_LIFETIME);
    Ok((
        [(header::SET_COOKIE, cookie)],
        Json(TotpLoginResponse {
            me,
            failed_code_attempts: failed_codes,
            recovery_codes_left,
        }),
    )
        .into_response())
}

/// An error answer that also removes the session cookie (the session is gone).
fn ended(state: &AppState, error: ApiError) -> Response {
    let mut response = error.into_response();
    response
        .headers_mut()
        .append(header::SET_COOKIE, state.auth.cookie.clear());
    response
}

/// `POST /auth/logout`: ends the current session and removes the cookie
/// (`204`; `401` without a session). Also ends a password step waiting for its
/// code ("Back" on the code step).
#[utoipa::path(
    post,
    path = "/auth/logout",
    tag = "auth",
    responses(
        (status = 204, description = "Signed out; removes the session cookie"),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn logout(
    State(state): State<AppState>,
    principal: Option<Extension<Principal>>,
    pending: Option<Extension<PendingSession>>,
    client: ClientIp,
) -> Result<Response, ApiError> {
    let (session_id, user_id) = match (principal, pending) {
        (Some(Extension(principal)), _) => (principal.session_id, principal.user_id),
        (None, Some(Extension(pending))) => (pending.session_id, pending.user_id),
        (None, None) => return Err(ApiError::Unauthorized),
    };
    let mut tx = state.pool.begin().await?;
    db::sessions::delete(&mut *tx, session_id).await?;
    db::audit::record(
        &mut tx,
        Some(user_id),
        Action::Logout,
        Some(("session", session_id)),
        Some(client.0),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    // An upload of an import goes with its session.
    state.imports.forget_session(session_id);
    Ok((
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, state.auth.cookie.clear())],
    )
        .into_response())
}
