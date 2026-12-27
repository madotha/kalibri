//! Authentication: passwords, sessions, rate limits and sign-in pauses, as in
//! Gefuel. The second factor (M0.11) and single sign-on (M0.12) join later.
//!
//! Only `active` sessions become a [`Principal`].

pub mod attempt;
pub mod password;
pub mod session;
pub mod throttle;
pub mod username;

use time::OffsetDateTime;
use uuid::Uuid;

use crate::{db, error::ApiError, origin::Origin, web::AppState};

use self::{password::Hasher, session::SessionCookie, throttle::Limiters};

/// Authentication state of one app: the hasher with its concurrency limit, the
/// in-memory rate limiters, and the cookie settings.
pub struct Auth {
    pub hasher: Hasher,
    pub limiters: Limiters,
    pub cookie: SessionCookie,
}

impl Auth {
    #[must_use]
    pub fn new(public_origin: &Origin) -> Self {
        Self {
            hasher: Hasher::default(),
            limiters: Limiters::default(),
            cookie: SessionCookie::for_origin(public_origin),
        }
    }
}

/// How a session was authenticated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthMethod {
    Password,
    Oidc,
}

impl AuthMethod {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Password => "password",
            Self::Oidc => "oidc",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "password" => Some(Self::Password),
            "oidc" => Some(Self::Oidc),
            _ => None,
        }
    }
}

/// Session states. Only `Active` sessions are principals; `totp_pending` (a
/// password step waiting for its second factor) comes with M0.11.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionState {
    Active,
}

impl SessionState {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
        }
    }
}

/// Who is making the request: a signed-in session.
#[derive(Debug, Clone)]
pub struct Principal {
    pub session_id: Uuid,
    pub user_id: Uuid,
    pub username: String,
    pub is_admin: bool,
    pub must_change_password: bool,
    pub auth_method: AuthMethod,
    /// When the user last proved who they are in this session (the sign-in; the
    /// step-up of M0.11 renews it).
    pub authenticated_at: OffsetDateTime,
    /// The database's clock at the lookup, to compare `authenticated_at` with.
    pub looked_up_at: OffsetDateTime,
}

/// Looks up the signed-in session for a token hash. Records the use (sliding
/// idle lifetime).
pub async fn lookup(state: &AppState, token_hash: &[u8]) -> Result<Option<Principal>, ApiError> {
    let Some(found) = db::sessions::find(&state.pool, token_hash).await? else {
        return Ok(None);
    };
    let Some(auth_method) = AuthMethod::parse(&found.auth_method) else {
        return Ok(None);
    };
    db::sessions::touch(&state.pool, &found).await?;
    Ok(Some(Principal {
        session_id: found.id,
        user_id: found.user_id,
        username: found.username,
        is_admin: found.is_admin,
        must_change_password: found.must_change_password,
        auth_method,
        authenticated_at: found.authenticated_at,
        looked_up_at: found.now,
    }))
}
