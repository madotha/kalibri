//! Authentication: passwords, sessions, TOTP, single sign-on, rate limits and
//! sign-in pauses, as in Gefuel.
//!
//! Only `active` sessions become a [`Principal`]. A password sign-in of a user
//! with TOTP first creates a `totp_pending` session, which acts for nobody and
//! can only be turned into an active one by `POST /auth/totp` (or ended by
//! sign-out). Single sign-on creates active sessions directly: the identity
//! provider owns its second factor.

pub mod attempt;
pub mod oidc;
pub mod password;
pub mod session;
pub mod throttle;
pub mod totp;
pub mod username;

use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    access::InventoryId, config::Config, db, error::ApiError, origin::Origin, web::AppState,
};

use self::{
    password::Hasher,
    session::{STEP_UP_WINDOW, SessionCookie},
    throttle::Limiters,
    totp::TotpClock,
};

/// Authentication state of one app: the hasher with its concurrency limit, the
/// in-memory rate limiters, the cookie settings and the clock of the code
/// checks.
pub struct Auth {
    pub hasher: Hasher,
    pub limiters: Limiters,
    pub cookie: SessionCookie,
    /// The cookie that binds a single sign-on flow to its browser.
    pub flow_cookie: SessionCookie,
    pub totp_clock: TotpClock,
}

impl Auth {
    #[must_use]
    pub fn new(public_origin: &Origin) -> Self {
        Self {
            hasher: Hasher::default(),
            limiters: Limiters::default(),
            cookie: SessionCookie::for_origin(public_origin),
            flow_cookie: SessionCookie::flow_for_origin(public_origin),
            totp_clock: TotpClock::system(),
        }
    }
}

/// Whether accounts must have a second factor: the instance setting, unless
/// `REQUIRE_SECOND_FACTOR=off`.
#[must_use]
pub fn second_factor_required(config: &Config, setting: bool) -> bool {
    setting && !config.second_factor_off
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

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "password" => Some(Self::Password),
            "oidc" => Some(Self::Oidc),
            _ => None,
        }
    }
}

/// Who may use the password form (instance setting `password_login`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordLogin {
    /// Everyone with a password.
    All,
    /// Break-glass: only instance admins; everyone else signs in with single
    /// sign-on. In force only while single sign-on is configured, so removing
    /// the provider from the settings cannot lock people out.
    BreakGlass,
}

impl PasswordLogin {
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "all" => Some(Self::All),
            "break_glass" => Some(Self::BreakGlass),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::BreakGlass => "break_glass",
        }
    }

    /// The mode in force: the stored one, but `all` while single sign-on is off.
    #[must_use]
    pub fn effective(stored: &str, oidc_configured: bool) -> Self {
        match Self::parse(stored) {
            Some(Self::BreakGlass) if oidc_configured => Self::BreakGlass,
            _ => Self::All,
        }
    }
}

/// Session states. Only `Active` sessions are principals; `TotpPending` is a
/// password step waiting for its second factor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionState {
    Active,
    TotpPending,
}

impl SessionState {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::TotpPending => "totp_pending",
        }
    }
}

/// Who is making the request: a signed-in session.
#[derive(Debug, Clone)]
#[allow(clippy::struct_excessive_bools)] // independent facts of one account and session
pub struct Principal {
    pub session_id: Uuid,
    pub user_id: Uuid,
    pub username: String,
    pub is_admin: bool,
    pub must_change_password: bool,
    /// A password account without a second factor while the instance requires
    /// one: the session may only set it up, change the password and sign out.
    pub must_set_up_second_factor: bool,
    /// The account has a confirmed authenticator.
    pub has_second_factor: bool,
    pub auth_method: AuthMethod,
    /// When the user last proved who they are in this session: the sign-in
    /// (password, and the code when the account has a second factor; through
    /// the provider its `auth_time`) or a step-up (also through the provider
    /// with `max_age=0`). A password change and linking carry it over.
    pub authenticated_at: OffsetDateTime,
    /// The database's clock at the lookup, to compare `authenticated_at` with.
    pub looked_up_at: OffsetDateTime,
    /// The account's inventory, from the session's own lookup. Domain code
    /// reads it only through [`crate::access::CurrentInventory`].
    pub inventory: Option<InventoryId>,
}

impl Principal {
    /// Step-up: whether the last full proof is younger than
    /// [`STEP_UP_WINDOW`].
    #[must_use]
    pub fn recently_authenticated(&self) -> bool {
        self.looked_up_at - self.authenticated_at < STEP_UP_WINDOW
    }
}

/// What a session cookie leads to.
#[derive(Debug, Clone)]
pub enum Lookup {
    /// A live, `active` session of an enabled user.
    Active(Principal),
    /// A session waiting for its second factor: it acts for nobody, is never
    /// extended, ends after 5 minutes, and its cookie is left alone (the code
    /// step needs it).
    Pending(PendingSession),
    /// No live session.
    None,
}

/// A password step waiting for its TOTP code. Put into the request by the
/// access guard; only `POST /auth/totp` and sign-out take it.
#[derive(Debug, Clone, Copy)]
pub struct PendingSession {
    pub session_id: Uuid,
    pub user_id: Uuid,
}

/// Looks up the session for a token hash. Records the use of an active one
/// (sliding idle lifetime).
pub async fn lookup(state: &AppState, token_hash: &[u8]) -> Result<Lookup, ApiError> {
    let Some(found) = db::sessions::find(&state.pool, token_hash).await? else {
        return Ok(Lookup::None);
    };
    if found.state != SessionState::Active.as_str() {
        return Ok(Lookup::Pending(PendingSession {
            session_id: found.id,
            user_id: found.user_id,
        }));
    }
    let Some(auth_method) = AuthMethod::parse(&found.auth_method) else {
        return Ok(Lookup::None);
    };
    db::sessions::touch(&state.pool, &found).await?;
    // Single sign-on leaves the second factor to the provider.
    let must_set_up_second_factor = auth_method == AuthMethod::Password
        && !found.has_second_factor
        && second_factor_required(&state.config, found.second_factor_required);
    Ok(Lookup::Active(Principal {
        session_id: found.id,
        user_id: found.user_id,
        username: found.username,
        is_admin: found.is_admin,
        must_change_password: found.must_change_password,
        must_set_up_second_factor,
        has_second_factor: found.has_second_factor,
        auth_method,
        authenticated_at: found.authenticated_at,
        looked_up_at: found.now,
        inventory: found.inventory_id.map(InventoryId::from_session),
    }))
}
