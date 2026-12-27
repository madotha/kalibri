//! `audit_log`: sign-ins and sign-outs so far; later steps add their actions. Never
//! secrets, never field contents.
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
