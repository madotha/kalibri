//! `audit_log`: sign-ins, sign-outs, the first run, password changes, second
//! factors, step-ups and single sign-on so far; later steps add their actions. Never secrets, never field contents.
//!
//! The client address is stored in full for 30 days, then shortened to its network
//! (IPv4 /24, IPv6 /48): long enough to see where failed sign-ins came from, not a
//! record of where the owner was for 400 days (`concept/security-and-privacy.md` 9).

use std::net::IpAddr;

use serde_json::Value;
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

/// Actions written to the audit log; the strings are stable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    LoginSucceeded,
    LoginFailed,
    /// A failure that started a pause (detail: scope and seconds).
    LoginPaused,
    Logout,
    /// The user ended one of their sessions from the list.
    SessionRevoked,
    /// The user ended all their other sessions (detail: how many).
    OtherSessionsRevoked,
    /// A sign-in refused by the rate limit (at most one entry per client network
    /// and minute).
    AuthRateLimited,
    /// An attempt refused because of a pause (at most one entry per key and
    /// network and minute).
    AuthRefusedPaused,
    /// The first start created the `admin` account (detail: whether the password
    /// was generated or came from `INITIAL_ADMIN_PASSWORD`).
    FirstRunAdminCreated,
    /// The user set a new password (the session that did it is the target).
    PasswordChanged,
    /// A wrong current password at a password change.
    PasswordChangeFailed,
    /// An operator reset a password on the host (`kalibri admin reset-password`).
    PasswordReset,
    /// An admin picked another username (detail: from, to).
    UsernameChanged,
    /// The app ended a session (detail: why).
    SessionEnded,
    /// An admin saved the instance settings (detail: the new values).
    InstanceSettingsChanged,
    /// The first-run wizard was finished.
    SetupCompleted,
    /// The password was right; the sign-in waits for the second factor.
    LoginTotpRequired,
    /// A wrong, replayed or malformed second-factor code.
    TotpFailed,
    /// TOTP codes are refused after too many wrong ones (a recovery code or a
    /// reset opens them again).
    TotpLocked,
    /// The user set up TOTP (detail: how many other sessions ended).
    TotpEnabled,
    /// The user switched TOTP off (detail: how many other sessions ended).
    TotpDisabled,
    /// The user replaced the recovery codes.
    TotpRecoveryCodesRenewed,
    /// An operator removed a user's second factor (`kalibri admin reset-totp`).
    TotpReset,
    /// A wrong password at a step-up.
    PasswordCheckFailed,
    /// The user proved who they are again (detail: the second factor used, or
    /// `via: oidc` for a new sign-in at the provider).
    StepUp,
    /// A flow through the identity provider did not sign in, link or confirm
    /// (detail: the reason; without a flow at most once a minute per network).
    OidcLoginFailed,
    /// The user linked an identity of the provider (detail: the issuer).
    OidcLinked,
    /// The user removed a linked identity.
    OidcUnlinked,
    /// Who may use the password form changed (detail: to, via admin or cli).
    PasswordLoginChanged,
    /// A right password was refused because the password form is limited to
    /// admins (break-glass); at most once a minute per user.
    PasswordLoginRefused,
}

impl Action {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LoginSucceeded => "login_succeeded",
            Self::LoginFailed => "login_failed",
            Self::LoginPaused => "login_paused",
            Self::Logout => "logout",
            Self::SessionRevoked => "session_revoked",
            Self::OtherSessionsRevoked => "other_sessions_revoked",
            Self::AuthRateLimited => "auth_rate_limited",
            Self::AuthRefusedPaused => "auth_refused_paused",
            Self::FirstRunAdminCreated => "first_run_admin_created",
            Self::PasswordChanged => "password_changed",
            Self::PasswordChangeFailed => "password_change_failed",
            Self::PasswordReset => "password_reset",
            Self::UsernameChanged => "username_changed",
            Self::SessionEnded => "session_ended",
            Self::InstanceSettingsChanged => "instance_settings_changed",
            Self::SetupCompleted => "setup_completed",
            Self::LoginTotpRequired => "login_totp_required",
            Self::TotpFailed => "totp_failed",
            Self::TotpLocked => "totp_locked",
            Self::TotpEnabled => "totp_enabled",
            Self::TotpDisabled => "totp_disabled",
            Self::TotpRecoveryCodesRenewed => "totp_recovery_codes_renewed",
            Self::TotpReset => "totp_reset",
            Self::PasswordCheckFailed => "password_check_failed",
            Self::StepUp => "step_up",
            Self::OidcLoginFailed => "oidc_login_failed",
            Self::OidcLinked => "oidc_linked",
            Self::OidcUnlinked => "oidc_unlinked",
            Self::PasswordLoginChanged => "password_login_changed",
            Self::PasswordLoginRefused => "password_login_refused",
        }
    }
}

/// How long the full client address is kept (keep in step with the SQL below).
pub const FULL_IP_DAYS: i64 = 30;

/// One entry. `details` must be a JSON object without secrets (no passwords,
/// tokens or typed usernames). `target`: what was acted on, as (`kind`, ID).
pub async fn record(
    conn: &mut PgConnection,
    actor: Option<Uuid>,
    action: Action,
    target: Option<(&str, Uuid)>,
    ip: Option<IpAddr>,
    details: Value,
) -> Result<(), sqlx::Error> {
    let target = target.map(|(kind, id)| format!("{kind}:{id}"));
    sqlx::query!(
        "INSERT INTO audit_log (user_id, action, target, ip, details)
         VALUES ($1, $2, $3, $4, $5)",
        actor,
        action.as_str(),
        target,
        ip.map(ipnet::IpNet::from),
        details,
    )
    .execute(&mut *conn)
    .await?;
    shorten_old_addresses(&mut *conn).await
}

/// Shortens the addresses of entries older than [`FULL_IP_DAYS`] to their network.
/// Runs with every new entry (there is no job runner yet); the partial index keeps it
/// cheap: it only ever finds the few entries that crossed the line since the last one.
pub async fn shorten_old_addresses(executor: impl PgExecutor<'_>) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE audit_log
         SET ip = network(set_masklen(ip, CASE WHEN family(ip) = 4 THEN 24 ELSE 48 END))::inet
         WHERE ip IS NOT NULL AND masklen(ip) IN (32, 128)
           AND at < now() - interval '30 days'"
    )
    .execute(executor)
    .await?;
    Ok(())
}
