//! One password or second-factor check (a sign-in, the current password at a
//! change, the password of a step-up, a TOTP or recovery code) under the rate
//! limits and pauses.
//!
//! 1. The strict rate limit (in memory).
//! 2. Under an advisory lock on the key: if a pause is in force, refuse;
//!    otherwise record the attempt as a failure *before* the password is
//!    checked (a reservation). Concurrent attempts therefore all count, and a
//!    burst cannot slip past the pause.
//! 3. On success the caller removes the reservation (and the failures from
//!    that network) in its own transaction; on failure the row stays.

use ipnet::IpNet;
use serde_json::json;
use uuid::Uuid;

use crate::{
    auth::throttle::{pause, retry_after},
    client_ip::ClientIp,
    db::{self, audit::Action},
    error::ApiError,
    web::AppState,
};

/// Which check this is; part of the audit detail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Login,
    /// The current password typed at a password change.
    PasswordChange,
    /// The password typed again for a step-up.
    PasswordCheck,
    /// A TOTP or recovery code (the second step of a sign-in, a step-up,
    /// confirming an enrolment).
    Totp,
    /// A flow through the identity provider (sign-in, linking, step-up); only
    /// its rate limit is used: each start makes a request to the provider.
    Oidc,
    /// The public invitation routes (only the strict rate limit applies: a
    /// token has 256 random bits).
    Invitation,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Login => "login",
            Self::PasswordChange => "password_change",
            Self::PasswordCheck => "password_check",
            Self::Totp => "totp",
            Self::Oidc => "oidc",
            Self::Invitation => "invitation",
        }
    }

    fn failed_action(self) -> Action {
        match self {
            Self::Login => Action::LoginFailed,
            Self::PasswordChange => Action::PasswordChangeFailed,
            Self::PasswordCheck => Action::PasswordCheckFailed,
            Self::Totp => Action::TotpFailed,
            Self::Oidc => Action::OidcLoginFailed,
            Self::Invitation => Action::InvitationRefused,
        }
    }

    /// The account whose known networks are exempt from the account-wide
    /// pause. None for codes: whoever reaches the code step has the password
    /// already, so the exemption would only help an attacker who has it.
    fn exempt_networks_of(self, user_id: Option<Uuid>) -> Option<Uuid> {
        if self == Self::Totp { None } else { user_id }
    }
}

/// An attempt that passed the limits and is recorded as a failure until the
/// caller says otherwise.
pub struct Attempt {
    pub key: Vec<u8>,
    pub network: IpNet,
    reservation: Uuid,
    client: ClientIp,
    kind: Kind,
    user_id: Option<Uuid>,
}

/// An attempt that passed the strict rate limit; see [`limit`]. Copied when
/// one request checks two things (password and code): the limit counts once.
#[derive(Clone, Copy)]
pub struct Limited {
    client: ClientIp,
    kind: Kind,
}

/// The strict rate limit (per network, per IPv6 /48, overall). Called first,
/// before any database work.
pub async fn limit(state: &AppState, client: ClientIp, kind: Kind) -> Result<Limited, ApiError> {
    let network = client.network();
    if let Err(error) = state.auth.limiters.check_strict(network) {
        let audit_key = network.to_string().into_bytes();
        if state
            .auth
            .limiters
            .audit_allowed(Action::AuthRateLimited.as_str(), &audit_key)
        {
            tracing::warn!(client_ip = %client.0, kind = kind.as_str(), "rate limited");
            let mut conn = state.pool.acquire().await?;
            db::audit::record(
                &mut conn,
                None,
                Action::AuthRateLimited,
                None,
                Some(client.0),
                json!({ "kind": kind.as_str() }),
            )
            .await?;
        }
        return Err(error);
    }
    Ok(Limited { client, kind })
}

impl Limited {
    /// The same limit for a second check of another kind in one request.
    #[must_use]
    pub fn checking(self, kind: Kind) -> Self {
        Self { kind, ..self }
    }

    /// Checks the pauses and reserves the attempt. `key`: what failures are
    /// counted under; `user_id`: the account the key belongs to, if it exists
    /// (its known networks are exempt from the account-wide pause; also the
    /// audit actor).
    pub async fn begin(
        self,
        state: &AppState,
        key: Vec<u8>,
        user_id: Option<Uuid>,
    ) -> Result<Attempt, ApiError> {
        let Self { client, kind } = self;
        let network = client.network();
        let mut tx = state.pool.begin().await?;
        db::login_failures::lock(&mut tx, &key).await?;
        let (failures, now) =
            db::login_failures::counts(&mut tx, &key, network, kind.exempt_networks_of(user_id))
                .await?;
        if let Some((until, scope)) = pause(failures, now) {
            tx.commit().await?;
            let mut audit_key = key.clone();
            audit_key.extend_from_slice(network.to_string().as_bytes());
            if state
                .auth
                .limiters
                .audit_allowed(Action::AuthRefusedPaused.as_str(), &audit_key)
            {
                let mut conn = state.pool.acquire().await?;
                db::audit::record(
                    &mut conn,
                    user_id,
                    Action::AuthRefusedPaused,
                    None,
                    Some(client.0),
                    json!({ "kind": kind.as_str(), "scope": scope.as_str() }),
                )
                .await?;
            }
            return Err(ApiError::TooManyRequests {
                retry_after_secs: retry_after(until, now),
            });
        }
        let reservation = db::login_failures::reserve(&mut tx, &key, network).await?;
        tx.commit().await?;
        Ok(Attempt {
            key,
            network,
            reservation,
            client,
            kind,
            user_id,
        })
    }
}

impl Attempt {
    /// The client address, for the audit entry of a success.
    #[must_use]
    pub fn client(&self) -> ClientIp {
        self.client
    }

    /// The check passed: the reservation and the failures from this network
    /// no longer count ("in a row").
    pub async fn succeeded(&self, conn: &mut sqlx::PgConnection) -> Result<(), sqlx::Error> {
        db::login_failures::release(conn, &self.key, self.network).await
    }

    /// Passes `result` through; on an error (such as `busy`: no password was
    /// checked) the reservation is removed, so it does not count as a failure.
    pub async fn unless_error<T>(
        &self,
        state: &AppState,
        result: Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        if result.is_err() {
            match state.pool.acquire().await {
                Ok(mut conn) => {
                    if let Err(error) =
                        db::login_failures::cancel(&mut conn, self.reservation).await
                    {
                        tracing::error!(
                            error = %db::error_for_log(&error),
                            "could not remove a sign-in reservation"
                        );
                    }
                }
                Err(error) => tracing::error!(
                    error = %db::error_for_log(&error),
                    "could not remove a sign-in reservation"
                ),
            }
        }
        result
    }

    /// Nothing was checked after all (TOTP codes refused, second factor gone):
    /// the reservation is removed and `answer` passes through.
    pub async fn abandoned(&self, state: &AppState, answer: ApiError) -> ApiError {
        match self.unless_error(state, Err::<(), _>(answer)).await {
            Err(answer) => answer,
            Ok(()) => unreachable!("an error passes through"),
        }
    }

    /// The password or code was wrong: the reservation stays as the failure. Audits it
    /// and, if this failure started a pause, the pause. Returns `answer`.
    pub async fn failed(self, state: &AppState, answer: ApiError) -> ApiError {
        let result: Result<(), ApiError> = async {
            // The typed username is not logged or audited (it may be a password
            // typed into the wrong field); the client IP is logged for tools like
            // fail2ban.
            tracing::warn!(client_ip = %self.client.0, kind = self.kind.as_str(), "credential check failed");
            let mut conn = state.pool.acquire().await?;
            db::audit::record(
                &mut conn,
                self.user_id,
                self.kind.failed_action(),
                None,
                Some(self.client.0),
                json!({}),
            )
            .await?;
            let (failures, now) = db::login_failures::counts(
                &mut conn,
                &self.key,
                self.network,
                self.kind.exempt_networks_of(self.user_id),
            )
            .await?;
            if let Some((until, scope)) = pause(failures, now) {
                let seconds = retry_after(until, now);
                tracing::warn!(client_ip = %self.client.0, scope = scope.as_str(), seconds, "paused");
                db::audit::record(
                    &mut conn,
                    self.user_id,
                    Action::LoginPaused,
                    None,
                    Some(self.client.0),
                    json!({ "kind": self.kind.as_str(), "scope": scope.as_str(), "seconds": seconds }),
                )
                .await?;
            }
            Ok(())
        }
        .await;
        match result {
            Ok(()) => answer,
            Err(error) => error,
        }
    }
}
