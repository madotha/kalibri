//! Single sign-on, ported from Gefuel: signing in through the identity
//! provider, linking an identity of the provider to one's account, and the
//! step-up through the provider (`/auth/oidc`, `/me/oidc`).
//!
//! - `POST /auth/oidc/start`, `POST /me/oidc/link` and `POST /me/oidc/step-up`
//!   are ordinary same-origin JSON requests (the cross-site check applies).
//!   They store the flow (`state` as a hash, nonce, PKCE verifier, where to go
//!   next, the session of the browser) and set the flow cookie; then the page
//!   sends the browser to the provider.
//! - `GET /auth/oidc/callback` is the provider's redirect back: a top-level
//!   navigation from another site, so it carries no `Origin`,
//!   `Sec-Fetch-Site: cross-site` and no session cookie (`SameSite=Strict`).
//!   It is protected by the `state` (256 random bits, single use, 10 minutes)
//!   together with the flow cookie (`SameSite=Lax`, sent on such a
//!   navigation): the state must belong to a flow this browser started. A
//!   callback link made for another browser finds nothing (no sign-in CSRF).
//!   Linking and the step-up act on the session the flow was started from,
//!   which must still be signed in. The answer is a redirect into the app.
//! - A sign-in through the provider does not ask for Kalibri's second factor:
//!   the provider owns it. It counts as step-up only if the provider says the
//!   person signed in there just now (`auth_time`); a silent sign-in with an
//!   old session at the provider does not.
//! - An identity is (issuer, subject). It is linked only by its user, in Mehr
//!   → Sicherheit (with step-up and a new sign-in at the provider); never by
//!   matching e-mail addresses or names. An identity linked to nobody signs
//!   nobody in (`OIDC_SIGNUP=invited`): accounts through the provider come
//!   with an invitation only.
//! - A person with an invitation can create their account through the
//!   provider (`POST /invitations/accept/oidc`, purpose `signup`): the flow
//!   keeps the invitation and the chosen username; the callback creates the
//!   account (no password), links the identity, uses up the invitation and
//!   signs the new user in. The invitation is checked again at that moment.
//! - The step-up through the provider (`max_age=0`, `prompt=login`, an
//!   `auth_time` at most a minute old) renews the same step-up time as the
//!   password and code do (`POST /me/step-up`).
//! - Codes, tokens, the client secret, nonce and verifier are never logged,
//!   audited or sent to the page; the ID token is checked and dropped, the
//!   access token is not used at all.

use axum::{
    Json,
    extract::{Query, State, rejection::QueryRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    access::{CurrentUser, StepUp},
    api::{
        auth_routes::open_session,
        extract::{ApiJson, ApiPath},
        invitations::{check_display_name, use_up},
    },
    auth::{
        AuthMethod, PasswordLogin, SessionState,
        attempt::{self, Kind},
        oidc::{Freshness, OidcError, Verified},
        session::{ABSOLUTE_LIFETIME, Token, short_user_agent},
    },
    client_ip::ClientIp,
    db::{self, audit::Action},
    error::{ApiError, ProblemDoc},
    web::AppState,
};

/// Where to send the browser: the provider's sign-in page.
#[derive(Debug, Serialize, ToSchema)]
pub struct AuthorizationRedirect {
    pub authorization_url: String,
}

/// What a flow is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Purpose {
    /// Sign in.
    Login,
    /// Link an identity to the signed-in user.
    Link,
    /// The signed-in user confirms who they are at the provider.
    StepUp,
    /// A person with an invitation creates their account.
    Signup,
}

impl Purpose {
    fn as_str(self) -> &'static str {
        match self {
            Self::Login => "login",
            Self::Link => "link",
            Self::StepUp => "step_up",
            Self::Signup => "signup",
        }
    }

    fn parse(stored: &str) -> Self {
        match stored {
            "link" => Self::Link,
            "step_up" => Self::StepUp,
            "signup" => Self::Signup,
            _ => Self::Login,
        }
    }

    /// Linking, the step-up and a sign-up need a new sign-in at the provider:
    /// the person at the keyboard proves who they are, not an old session at
    /// the provider (a shared computer).
    fn freshness(self) -> Freshness {
        match self {
            Self::Login => Freshness::Any,
            Self::Link | Self::StepUp | Self::Signup => Freshness::NewSignIn,
        }
    }
}

/// Starts a flow: stores it and answers with the provider's address and the
/// flow cookie.
async fn begin(
    state: &AppState,
    return_to: &'static str,
    purpose: Purpose,
    user_id: Option<Uuid>,
    session_id: Option<Uuid>,
    signup: Option<db::oidc::Signup<'_>>,
) -> Result<Response, ApiError> {
    let oidc = state.oidc.as_ref().ok_or(ApiError::NotFound)?;
    let started = oidc.start(purpose.freshness()).await.map_err(|error| {
        tracing::warn!(%error, "single sign-on: provider unavailable");
        ApiError::OidcUnavailable
    })?;
    let browser = Token::generate();
    db::oidc::create_flow(
        &state.pool,
        &db::oidc::NewFlow {
            state_hash: &sha256(started.state.expose()),
            browser_hash: &browser.hash(),
            nonce: started.nonce.expose(),
            pkce_verifier: started.pkce_verifier.expose(),
            return_to,
            purpose: purpose.as_str(),
            user_id,
            session_id,
            signup,
        },
    )
    .await?;
    let cookie = state.auth.flow_cookie.set(
        &browser,
        time::Duration::minutes(i64::from(db::oidc::FLOW_LIFETIME_MINUTES)),
    );
    Ok((
        [(header::SET_COOKIE, cookie)],
        Json(AuthorizationRedirect {
            authorization_url: started.url,
        }),
    )
        .into_response())
}

fn sha256(value: &str) -> Vec<u8> {
    Sha256::digest(value.as_bytes()).to_vec()
}

/// `POST /auth/oidc/start`: starts a sign-in through the identity provider.
/// The answer names the provider's sign-in page; the browser goes there (a
/// top-level navigation) and comes back to `GET /auth/oidc/callback`. Sets the
/// flow cookie (10 minutes). The session this browser has, if any, ends when
/// the sign-in is done.
#[utoipa::path(
    post,
    path = "/auth/oidc/start",
    tag = "auth",
    responses(
        (status = 200, description = "Go to `authorization_url`; sets the flow cookie", body = AuthorizationRedirect),
        (status = 404, description = "`not_found`: single sign-on is not configured", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 429, description = "Rate limit; see `Retry-After`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 503, description = "`oidc_unavailable`: the identity provider cannot be reached (the password form still works)", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn start(
    State(state): State<AppState>,
    client: ClientIp,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    if state.oidc.is_none() {
        return Err(ApiError::NotFound);
    }
    // Each start makes a request to the provider: limited like a sign-in.
    attempt::limit(&state, client, Kind::Oidc).await?;
    let previous = match state.auth.cookie.read(&headers) {
        Some(token) => db::sessions::id_by_token(&state.pool, &token.hash()).await?,
        None => None,
    };
    begin(&state, "/", Purpose::Login, None, previous, None).await
}

/// Starts a sign-up through the provider with an invitation (checked by the
/// caller, along with the username). The callback creates the account; until
/// then the invitation stays open. Errors return to `/invite`. The session
/// this browser has, if any, ends when the account is made.
pub(crate) async fn begin_signup(
    state: &AppState,
    headers: &HeaderMap,
    invitation_id: Uuid,
    username: &str,
    display_name: Option<&str>,
) -> Result<Response, ApiError> {
    let previous = match state.auth.cookie.read(headers) {
        Some(token) => db::sessions::id_by_token(&state.pool, &token.hash()).await?,
        None => None,
    };
    begin(
        state,
        "/invite",
        Purpose::Signup,
        None,
        previous,
        Some(db::oidc::Signup {
            invitation_id,
            username,
            display_name,
        }),
    )
    .await
}

/// What the provider sends back. Unknown parameters (such as `session_state`)
/// are ignored.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct CallbackQuery {
    /// The authorization code (success).
    pub code: Option<String>,
    /// The `state` of the flow.
    pub state: Option<String>,
    /// Set by the provider when the sign-in did not happen (e.g. `access_denied`).
    pub error: Option<String>,
    /// The provider's issuer (RFC 9207); must be the configured one when present.
    pub iss: Option<String>,
}

/// Why a callback did not sign anyone in; the app shows a text for it
/// (`?oidc_error=<code>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refused {
    /// No live flow with this state for this browser (expired, used, made
    /// for another browser, or the cookie is missing).
    InvalidState,
    /// The provider says the sign-in did not happen (cancelled, refused).
    Denied,
    /// The code was refused or the ID token did not pass a check.
    Failed,
    /// The provider cannot be reached.
    Unavailable,
    /// The identity is linked to no (enabled) account. Without an invitation
    /// the provider signs nobody up.
    NotLinked,
    /// Linking: the identity belongs to another account.
    AlreadyLinked,
    /// Linking or step-up: the session that started it has ended.
    SignedOut,
    /// Step-up: the provider vouched for an identity that is not one of the
    /// user's.
    OtherIdentity,
    /// Sign-up: the invitation was used, revoked or expired meanwhile.
    InvitationInvalid,
    /// Sign-up: someone took the username meanwhile.
    UsernameTaken,
}

impl Refused {
    fn code(self) -> &'static str {
        match self {
            Self::InvalidState => "invalid_state",
            Self::Denied => "denied",
            Self::Failed => "failed",
            Self::Unavailable => "unavailable",
            Self::NotLinked => "not_linked",
            Self::AlreadyLinked => "already_linked",
            Self::SignedOut => "signed_out",
            Self::OtherIdentity => "other_identity",
            Self::InvitationInvalid => "invitation_invalid",
            Self::UsernameTaken => "username_taken",
        }
    }
}

/// The end of a callback: where the browser goes, and the session cookie of
/// a new session, if any.
struct Outcome {
    location: String,
    session: Option<Token>,
}

/// `GET /auth/oidc/callback`: the provider's redirect back. Always answers
/// with a redirect into the app and removes the flow cookie: to `/` after a
/// sign-in, to the page the flow started from with `?oidc=linked` after
/// linking and `?oidc=step_up` after a step-up, and with `?oidc_error=<code>`
/// when not (`invalid_state`, `denied`, `failed`, `unavailable`, `not_linked`,
/// `already_linked`, `signed_out`, `other_identity`; a sign-in reports on
/// `/login`; a sign-up with an invitation also `invitation_invalid` and
/// `username_taken`, on `/invite`). A sign-in or sign-up gets a new session
/// (no second-factor step) and ends the one the browser had; linking replaces
/// the session with a new one (same step-up time).
#[utoipa::path(
    get,
    path = "/auth/oidc/callback",
    tag = "auth",
    params(CallbackQuery),
    responses(
        (status = 303, description = "Into the app (see the description); may set the session cookie, always removes the flow cookie"),
        (status = 404, description = "`not_found`: single sign-on is not configured", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn callback(
    State(state): State<AppState>,
    client: ClientIp,
    headers: HeaderMap,
    query: Result<Query<CallbackQuery>, QueryRejection>,
) -> Result<Response, ApiError> {
    if state.oidc.is_none() {
        return Err(ApiError::NotFound);
    }
    let outcome = match handle_callback(&state, client, &headers, query).await {
        Ok(outcome) => outcome,
        Err(Failure::Refused(return_to, refused)) => Outcome {
            location: format!(
                "{}?oidc_error={}",
                if return_to == "/" {
                    "/login"
                } else {
                    return_to
                },
                refused.code()
            ),
            session: None,
        },
        Err(Failure::Error(error)) => return Err(error),
    };
    let location = format!("{}{}", state.config.public_url, outcome.location);
    let mut response = (
        StatusCode::SEE_OTHER,
        [
            (
                header::LOCATION,
                HeaderValue::from_str(&location).map_err(ApiError::internal)?,
            ),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
    )
        .into_response();
    let headers = response.headers_mut();
    headers.append(header::SET_COOKIE, state.auth.flow_cookie.clear());
    if let Some(token) = &outcome.session {
        headers.append(
            header::SET_COOKIE,
            state.auth.cookie.set(token, ABSOLUTE_LIFETIME),
        );
    }
    Ok(response)
}

enum Failure {
    /// Report on this page (`/` means the sign-in page).
    Refused(&'static str, Refused),
    Error(ApiError),
}

impl From<ApiError> for Failure {
    fn from(error: ApiError) -> Self {
        Self::Error(error)
    }
}

impl From<sqlx::Error> for Failure {
    fn from(error: sqlx::Error) -> Self {
        Self::Error(error.into())
    }
}

/// Longest `code` and `state` accepted (they are opaque, but not unbounded).
const MAX_PARAMETER: usize = 2048;

/// The fixed list of pages a flow may return to.
fn return_path(stored: &str) -> &'static str {
    match stored {
        "/security" => "/security",
        "/setup" => "/setup",
        "/admin" => "/admin",
        "/invite" => "/invite",
        _ => "/",
    }
}

/// A callback without a flow (a forged, replayed or stale link): reported on
/// the sign-in page, and logged and audited at most once a minute per
/// network, so a flood of such requests does not fill the audit log.
async fn refused_without_flow(state: &AppState, client: ClientIp) -> Result<Outcome, Failure> {
    let network = client.network().to_string();
    let failure = Failure::Refused("/", Refused::InvalidState);
    if state
        .auth
        .limiters
        .audit_allowed(Action::OidcLoginFailed.as_str(), network.as_bytes())
    {
        return refused(state, client, None, failure).await;
    }
    Err(failure)
}

/// Logs and audits a refusal (the reason only), then returns it.
async fn refused(
    state: &AppState,
    client: ClientIp,
    user_id: Option<Uuid>,
    failure: Failure,
) -> Result<Outcome, Failure> {
    let reason = match &failure {
        Failure::Refused(_, refused) => refused.code(),
        Failure::Error(_) => return Err(failure),
    };
    tracing::warn!(client_ip = %client.0, reason, "single sign-on refused");
    let mut conn = state.pool.acquire().await?;
    db::audit::record(
        &mut conn,
        user_id,
        Action::OidcLoginFailed,
        None,
        Some(client.0),
        json!({ "reason": reason }),
    )
    .await?;
    Err(failure)
}

async fn handle_callback(
    state: &AppState,
    client: ClientIp,
    headers: &HeaderMap,
    query: Result<Query<CallbackQuery>, QueryRejection>,
) -> Result<Outcome, Failure> {
    // No strict rate limit here: every callback that reaches the provider
    // uses up a flow, and starting one is limited. The general limit applies.
    let oidc = state.oidc.as_ref().ok_or(ApiError::NotFound)?;
    let Ok(Query(query)) = query else {
        return refused_without_flow(state, client).await;
    };
    // The flow: this state, started by this browser, still live. Taken now,
    // so it cannot be used twice, whatever happens next.
    let flow = match (&query.state, state.auth.flow_cookie.read(headers)) {
        (Some(state_param), Some(browser)) if state_param.len() <= MAX_PARAMETER => {
            db::oidc::take_flow(&state.pool, &sha256(state_param), &browser.hash()).await?
        }
        _ => None,
    };
    let Some(flow) = flow else {
        return refused_without_flow(state, client).await;
    };
    let return_to = return_path(&flow.return_to);
    let purpose = Purpose::parse(&flow.purpose);
    let fail = |refused: Refused| Failure::Refused(return_to, refused);

    if query.error.is_some() {
        return refused(state, client, flow.user_id, fail(Refused::Denied)).await;
    }
    let Some(code) = query.code.filter(|code| code.len() <= MAX_PARAMETER) else {
        return refused(state, client, flow.user_id, fail(Refused::Failed)).await;
    };
    let verified = match oidc
        .finish(
            &code,
            query.iss.as_deref(),
            &flow.pkce_verifier,
            &flow.nonce,
            purpose.freshness(),
        )
        .await
    {
        Ok(verified) => verified,
        Err(error) => {
            tracing::warn!(%error, "single sign-on: callback failed");
            let reason = match error {
                OidcError::Unavailable(_) => Refused::Unavailable,
                OidcError::Exchange(_) | OidcError::InvalidToken(_) => Refused::Failed,
            };
            return refused(state, client, flow.user_id, fail(reason)).await;
        }
    };

    if purpose == Purpose::Login {
        return sign_in(state, client, headers, &verified, flow.session_id).await;
    }
    if purpose == Purpose::Signup {
        let (Some(invitation_id), Some(username)) =
            (flow.invitation_id, flow.signup_username.as_deref())
        else {
            return refused(state, client, None, fail(Refused::Failed)).await;
        };
        let signup = db::oidc::Signup {
            invitation_id,
            username,
            display_name: flow.signup_display_name.as_deref(),
        };
        return sign_up(state, client, headers, &verified, &signup, flow.session_id).await;
    }
    let (Some(user_id), Some(session_id)) = (flow.user_id, flow.session_id) else {
        // The session that started it has ended (the flow lost it).
        return refused(state, client, flow.user_id, fail(Refused::SignedOut)).await;
    };
    let started = Started {
        user_id,
        session_id,
        return_to,
    };
    if purpose == Purpose::StepUp {
        step_up(state, client, &started, &verified).await
    } else {
        link(state, client, headers, &started, &verified).await
    }
}

/// The signed-in session a link or step-up flow was started from.
struct Started {
    user_id: Uuid,
    session_id: Uuid,
    return_to: &'static str,
}

/// A sign-in with a linked identity: a new active session, no second-factor
/// step. Its step-up time is the provider's `auth_time` (none: no step-up).
async fn sign_in(
    state: &AppState,
    client: ClientIp,
    headers: &HeaderMap,
    verified: &Verified,
    previous: Option<Uuid>,
) -> Result<Outcome, Failure> {
    let identity = &verified.identity;
    let linked = db::oidc::find_identity(&state.pool, &identity.issuer, &identity.subject).await?;
    // Never by e-mail or name: an identity that is not linked signs nobody in.
    // `OIDC_SIGNUP=invited`: an account through the provider needs an
    // invitation (purpose `signup`, see `sign_up`).
    let Some(linked) = linked.filter(|linked| !linked.disabled) else {
        return refused(
            state,
            client,
            None,
            Failure::Refused("/", Refused::NotLinked),
        )
        .await;
    };
    let token = Token::generate();
    let mut tx = state.pool.begin().await?;
    // A new session at every sign-in: whatever session this browser had (the
    // flow kept it, the session cookie does not come along) is ended.
    if let Some(previous) = previous {
        db::sessions::delete(&mut *tx, previous).await?;
    }
    db::sessions::purge_expired_of_user(&mut *tx, linked.user_id).await?;
    db::oidc::touch_identity(&mut *tx, linked.identity_id, verified.label.as_deref()).await?;
    db::login_failures::remember_network(&mut tx, linked.user_id, client.network()).await?;
    let (_, session_id) = open_session(
        state,
        &mut tx,
        &token,
        linked.user_id,
        AuthMethod::Oidc,
        headers,
        client,
        json!({ "method": AuthMethod::Oidc.as_str() }),
    )
    .await?;
    db::sessions::set_authenticated_at(
        &mut *tx,
        session_id,
        verified.auth_time.unwrap_or(OffsetDateTime::UNIX_EPOCH),
    )
    .await?;
    tx.commit().await?;
    tracing::info!(user_id = %linked.user_id, "login (single sign-on)");
    Ok(Outcome {
        location: "/".to_owned(),
        session: Some(token),
    })
}

/// Finishes a sign-up with an invitation: creates the account (no password)
/// with the username chosen on the invitation page, links the identity, uses
/// up the invitation and signs the new user in, all in one transaction. The
/// session the browser had (the flow kept it) ends. Its step-up time is the
/// provider's `auth_time`, as at a sign-in.
async fn sign_up(
    state: &AppState,
    client: ClientIp,
    headers: &HeaderMap,
    verified: &Verified,
    signup: &db::oidc::Signup<'_>,
    previous: Option<Uuid>,
) -> Result<Outcome, Failure> {
    let identity = &verified.identity;
    let fail = |refused: Refused| Failure::Refused("/invite", refused);
    let mut tx = state.pool.begin().await?;
    // An identity that has an account already is refused (`already_linked`):
    // the person signs in with that account instead of making a second one.
    if db::oidc::find_identity(&mut *tx, &identity.issuer, &identity.subject)
        .await?
        .is_some()
    {
        drop(tx);
        return refused(state, client, None, fail(Refused::AlreadyLinked)).await;
    }
    let Some(invitation) = db::invitations::lock_open_by_id(&mut tx, signup.invitation_id).await?
    else {
        drop(tx);
        return refused(state, client, None, fail(Refused::InvitationInvalid)).await;
    };
    // Typed on the invitation page; else the provider's `name` if it passes
    // the same checks; else the username.
    let display_name = signup
        .display_name
        .map(str::to_owned)
        .or_else(|| check_display_name(verified.name.as_deref()).ok().flatten())
        .unwrap_or_else(|| signup.username.to_owned());
    let Some(user_id) = db::users::create(&mut *tx, signup.username, &display_name, None).await?
    else {
        drop(tx);
        return refused(state, client, None, fail(Refused::UsernameTaken)).await;
    };
    let Some(identity_id) = db::oidc::link(
        &mut *tx,
        user_id,
        &identity.issuer,
        &identity.subject,
        verified.label.as_deref(),
    )
    .await?
    else {
        drop(tx);
        return refused(state, client, None, fail(Refused::AlreadyLinked)).await;
    };
    use_up(&mut tx, &invitation, user_id, "oidc", client).await?;
    if let Some(previous) = previous {
        db::sessions::delete(&mut *tx, previous).await?;
    }
    db::oidc::touch_identity(&mut *tx, identity_id, verified.label.as_deref()).await?;
    db::login_failures::remember_network(&mut tx, user_id, client.network()).await?;
    let token = Token::generate();
    let (_, session_id) = open_session(
        state,
        &mut tx,
        &token,
        user_id,
        AuthMethod::Oidc,
        headers,
        client,
        json!({ "method": AuthMethod::Oidc.as_str(), "via": "invitation" }),
    )
    .await?;
    db::sessions::set_authenticated_at(
        &mut *tx,
        session_id,
        verified.auth_time.unwrap_or(OffsetDateTime::UNIX_EPOCH),
    )
    .await?;
    tx.commit().await?;
    tracing::info!(%user_id, "sign-up with an invitation (single sign-on)");
    Ok(Outcome {
        location: "/".to_owned(),
        session: Some(token),
    })
}

/// Links the identity to the user of the flow and replaces their session with
/// a new one (new ID, the old step-up time). An identity that is the user's
/// already changes nothing (only its label).
async fn link(
    state: &AppState,
    client: ClientIp,
    headers: &HeaderMap,
    started: &Started,
    verified: &Verified,
) -> Result<Outcome, Failure> {
    let identity = &verified.identity;
    let label = verified.label.as_deref();
    let Started {
        user_id,
        session_id,
        return_to,
    } = *started;
    let fail = |refused: Refused| Failure::Refused(return_to, refused);
    let linked_location = format!("{return_to}?oidc=linked");
    let mut tx = state.pool.begin().await?;
    let Some(session) = db::sessions::live_active_for_update(&mut *tx, session_id, user_id).await?
    else {
        drop(tx);
        return refused(state, client, Some(user_id), fail(Refused::SignedOut)).await;
    };
    match db::oidc::find_identity(&mut *tx, &identity.issuer, &identity.subject).await? {
        Some(linked) if linked.user_id != user_id => {
            drop(tx);
            return refused(state, client, Some(user_id), fail(Refused::AlreadyLinked)).await;
        }
        Some(linked) => {
            db::oidc::touch_label(&mut *tx, linked.identity_id, label).await?;
            tx.commit().await?;
            return Ok(Outcome {
                location: linked_location,
                session: None,
            });
        }
        None => {
            if db::oidc::link(
                &mut *tx,
                user_id,
                &identity.issuer,
                &identity.subject,
                label,
            )
            .await?
            .is_none()
            {
                drop(tx);
                return refused(state, client, Some(user_id), fail(Refused::AlreadyLinked)).await;
            }
        }
    }
    // A new sign-in method: a new session ID, as after a sign-in.
    let token = Token::generate();
    let new_session = db::sessions::create(
        &mut *tx,
        &token.hash(),
        user_id,
        SessionState::Active.as_str(),
        &session.auth_method,
        short_user_agent(headers).as_deref(),
    )
    .await?;
    db::sessions::delete(&mut *tx, session_id).await?;
    // Linking is no step-up: the new session keeps the old one's time.
    db::sessions::set_authenticated_at(&mut *tx, new_session, session.authenticated_at).await?;
    db::audit::record(
        &mut tx,
        Some(user_id),
        Action::OidcLinked,
        Some(("session", new_session)),
        Some(client.0),
        json!({ "issuer": identity.issuer }),
    )
    .await?;
    tx.commit().await?;
    tracing::info!(%user_id, "single sign-on linked");
    Ok(Outcome {
        location: linked_location,
        session: Some(token),
    })
}

/// A step-up through the provider: the identity it vouched for (after a new
/// sign-in there) must be one of the user's. Then the session counts as
/// freshly signed in, exactly as after `POST /me/step-up`.
async fn step_up(
    state: &AppState,
    client: ClientIp,
    started: &Started,
    verified: &Verified,
) -> Result<Outcome, Failure> {
    let identity = &verified.identity;
    let Started {
        user_id,
        session_id,
        return_to,
    } = *started;
    let fail = |refused: Refused| Failure::Refused(return_to, refused);
    let mut tx = state.pool.begin().await?;
    if db::sessions::live_active_for_update(&mut *tx, session_id, user_id)
        .await?
        .is_none()
    {
        drop(tx);
        return refused(state, client, Some(user_id), fail(Refused::SignedOut)).await;
    }
    let linked = db::oidc::find_identity(&mut *tx, &identity.issuer, &identity.subject).await?;
    let Some(linked) = linked.filter(|linked| linked.user_id == user_id) else {
        drop(tx);
        return refused(state, client, Some(user_id), fail(Refused::OtherIdentity)).await;
    };
    db::sessions::stepped_up(&mut *tx, session_id).await?;
    db::oidc::touch_label(&mut *tx, linked.identity_id, verified.label.as_deref()).await?;
    db::audit::record(
        &mut tx,
        Some(user_id),
        Action::StepUp,
        Some(("session", session_id)),
        Some(client.0),
        json!({ "via": "oidc" }),
    )
    .await?;
    tx.commit().await?;
    Ok(Outcome {
        location: format!("{return_to}?oidc=step_up"),
        session: None,
    })
}

/// One of the user's linked identities.
#[derive(Debug, Serialize, ToSchema)]
pub struct LinkedIdentity {
    pub id: Uuid,
    /// The provider (its issuer URL).
    pub issuer: String,
    /// `preferred_username` or `email` from the provider, for display only
    /// (never used to find an account).
    pub display_label: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub linked_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub last_login_at: Option<OffsetDateTime>,
}

/// Single sign-on as the signed-in user sees it.
#[derive(Debug, Serialize, ToSchema)]
pub struct SingleSignOn {
    /// Whether single sign-on is configured on this instance.
    pub enabled: bool,
    /// The name for the button (`OIDC_NAME`), if configured.
    pub provider_name: Option<String>,
    /// Oldest first.
    pub identities: Vec<LinkedIdentity>,
    /// Whether the account has a password (else single sign-on is its only
    /// way in, and its last identity cannot be removed).
    pub has_password: bool,
}

/// `GET /me/oidc`: the user's own linked identities.
#[utoipa::path(
    get,
    path = "/me/oidc",
    tag = "me",
    responses(
        (status = 200, description = "Single sign-on of the account", body = SingleSignOn),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`password_change_required`; `second_factor_required`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn status(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Result<Json<SingleSignOn>, ApiError> {
    let identities = db::oidc::list_of_user(&state.pool, user.id()).await?;
    let has_password = db::users::password_hash(&state.pool, user.id())
        .await?
        .is_some();
    Ok(Json(SingleSignOn {
        enabled: state.oidc.is_some(),
        provider_name: state
            .oidc
            .as_ref()
            .and_then(|oidc| oidc.name().map(str::to_owned)),
        identities: identities
            .into_iter()
            .map(|identity| LinkedIdentity {
                id: identity.id,
                issuer: identity.issuer,
                display_label: identity.display_label,
                linked_at: identity.created_at,
                last_login_at: identity.last_login_at,
            })
            .collect(),
        has_password,
    }))
}

/// The page the app continues on after linking or a step-up.
#[derive(Debug, Clone, Copy, Default, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum OidcReturn {
    /// Übersicht → Sicherheit.
    #[default]
    Security,
    /// The first-run wizard.
    Setup,
    /// The administration (users, invitations).
    Admin,
}

impl OidcReturn {
    fn path(self) -> &'static str {
        match self {
            Self::Security => "/security",
            Self::Setup => "/setup",
            Self::Admin => "/admin",
        }
    }
}

#[derive(Debug, Default, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct StartFlow {
    /// Default `security`.
    #[serde(default)]
    pub return_to: OidcReturn,
}

/// `POST /me/oidc/link`: starts linking an identity of the provider to the
/// signed-in account: like `POST /auth/oidc/start`, but the callback links
/// instead of signing in and returns to the page with `?oidc=linked`. Needs the
/// step-up, and asks the provider for a new sign-in (`prompt=login`,
/// `max_age=0`).
#[utoipa::path(
    post,
    path = "/me/oidc/link",
    tag = "me",
    request_body = StartFlow,
    responses(
        (status = 200, description = "Go to `authorization_url`; sets the flow cookie", body = AuthorizationRedirect),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`step_up_required`: confirm the sign-in first; `password_change_required`; `second_factor_required`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: single sign-on is not configured", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`body`: `invalid` (`return_to` is not one of the pages)", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 429, description = "Rate limit; see `Retry-After`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 503, description = "`oidc_unavailable`: the identity provider cannot be reached", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn start_link(
    State(state): State<AppState>,
    StepUp(user): StepUp,
    client: ClientIp,
    ApiJson(body): ApiJson<StartFlow>,
) -> Result<Response, ApiError> {
    if state.oidc.is_none() {
        return Err(ApiError::NotFound);
    }
    attempt::limit(&state, client, Kind::Oidc).await?;
    begin(
        &state,
        body.return_to.path(),
        Purpose::Link,
        Some(user.id()),
        Some(user.session_id()),
        None,
    )
    .await
}

/// `POST /me/oidc/step-up`: the step-up through the provider instead of the
/// password: starts a flow that asks the provider for a new sign-in
/// (`prompt=login`, `max_age=0`). If it vouches for one of the user's linked
/// identities with an `auth_time` at most a minute old, the callback renews
/// the session's step-up time (10 minutes) and returns to the page with
/// `?oidc=step_up`; the page then repeats the action.
#[utoipa::path(
    post,
    path = "/me/oidc/step-up",
    tag = "me",
    request_body = StartFlow,
    responses(
        (status = 200, description = "Go to `authorization_url`; sets the flow cookie", body = AuthorizationRedirect),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`password_change_required`; `second_factor_required`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: single sign-on is not configured", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`no_linked_identity`: the account has no identity of the provider", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`body`: `invalid` (`return_to` is not one of the pages)", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 429, description = "Rate limit; see `Retry-After`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 503, description = "`oidc_unavailable`: the identity provider cannot be reached", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn start_step_up(
    State(state): State<AppState>,
    user: CurrentUser,
    client: ClientIp,
    ApiJson(body): ApiJson<StartFlow>,
) -> Result<Response, ApiError> {
    if state.oidc.is_none() {
        return Err(ApiError::NotFound);
    }
    if db::oidc::list_of_user(&state.pool, user.id())
        .await?
        .is_empty()
    {
        return Err(ApiError::Conflict("no_linked_identity"));
    }
    attempt::limit(&state, client, Kind::Oidc).await?;
    begin(
        &state,
        body.return_to.path(),
        Purpose::StepUp,
        Some(user.id()),
        Some(user.session_id()),
        None,
    )
    .await
}

/// `DELETE /me/oidc/{id}`: removes one of the user's linked identities. Needs
/// the step-up. The last one cannot be removed while it is the account's only
/// way in: no password, or the password form limited to admins (break-glass)
/// and the user is no admin. Every other session of the account that was
/// opened through the provider ends; this one stays.
#[utoipa::path(
    delete,
    path = "/me/oidc/{id}",
    tag = "me",
    params(("id" = Uuid, Path, description = "Identity ID from `GET /me/oidc`")),
    responses(
        (status = 204, description = "Removed"),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`step_up_required`: confirm the sign-in first; `password_change_required`; `second_factor_required`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: no such identity of this user", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`last_sign_in_method`: the account could not sign in any more", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn unlink(
    State(state): State<AppState>,
    StepUp(user): StepUp,
    client: ClientIp,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    let mut tx = state.pool.begin().await?;
    let count = db::oidc::count_of_user_for_update(&mut tx, user.id()).await?;
    let owned = db::oidc::list_of_user(&mut *tx, user.id())
        .await?
        .iter()
        .any(|identity| identity.id == id);
    if !owned {
        return Err(ApiError::NotFound);
    }
    let has_password = db::users::password_hash(&mut *tx, user.id())
        .await?
        .is_some();
    let mode = db::instance::password_login(&mut *tx).await?;
    let password_works = has_password
        && (user.0.is_admin
            || PasswordLogin::effective(&mode, state.oidc.is_some()) == PasswordLogin::All);
    if count <= 1 && !password_works {
        return Err(ApiError::Conflict("last_sign_in_method"));
    }
    db::oidc::unlink(&mut *tx, id, user.id()).await?;
    let ended = db::sessions::delete_others_of_user_by_method(
        &mut *tx,
        user.id(),
        user.session_id(),
        "oidc",
    )
    .await?;
    db::audit::record(
        &mut tx,
        Some(user.id()),
        Action::OidcUnlinked,
        Some(("auth_identity", id)),
        Some(client.0),
        json!({ "other_sessions_ended": ended }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
