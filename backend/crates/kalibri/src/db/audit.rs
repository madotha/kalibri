//! `audit_log`: sign-ins, sign-outs, the first run, password changes, second
//! factors, step-ups, single sign-on, invitations, admin actions on accounts,
//! the data key and the recovery kit, the disposal of items (M1.5), exports (M1.10) so far; later steps add their actions. Never secrets (passwords,
//! codes, tokens, invitation links), never field contents.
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
    /// A password was reset: by an operator on the host (`kalibri admin
    /// reset-password`, detail `via: cli`) or by an admin (`via: admin`, how many
    /// sessions ended and invitations were revoked). Never the password.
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
    /// A user's second factor was removed: by an operator on the host
    /// (`kalibri admin reset-totp`) or by an admin (`via: admin`).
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
    /// An admin created an invitation (detail: when it expires; never the link).
    InvitationCreated,
    /// An admin revoked an open invitation (detail: who created it).
    InvitationRevoked,
    /// A new account was made with an invitation (the new user is the actor;
    /// detail: `via` password or oidc, and who invited).
    InvitationAccepted,
    /// A token that leads to no open invitation (at most once a minute per
    /// client network; never the token).
    InvitationRefused,
    /// An admin disabled an account (detail: sessions ended, invitations revoked).
    UserDisabled,
    /// An admin enabled an account again.
    UserEnabled,
    /// An admin made a user an instance admin.
    AdminGranted,
    /// An admin removed a user's admin role (detail: invitations revoked).
    AdminRevoked,
    /// The first start made the data key and its `file` slot.
    DataKeyCreated,
    /// An admin made a recovery kit (detail: whether it carries the backup
    /// private key, whether it replaced an earlier kit). Never the code or a key.
    RecoveryKitCreated,
    /// An admin confirmed that the kit is stored away from the server.
    RecoveryKitConfirmed,
    /// The recovery code opened the data key and wrapped it for the current
    /// key file (`kalibri admin recover-data-key`).
    DataKeyRecovered,
    /// The data key was wrapped for a new key file (`kalibri admin rotate-key-file`).
    KeyFileRotated,
    /// A lost data key was replaced by a new one; the old values stay unreadable
    /// (`kalibri admin replace-lost-data-key`, detail: how many slots went).
    DataKeyReplaced,
    /// Every class A value was encrypted again under a new data key (`kalibri admin
    /// rotate-data-key`; detail: how many values, how many could not be read, whether the
    /// recovery kit went).
    DataKeyRotated,
    /// An item was disposed of, or its disposal changed (detail: the kind, whether it was a
    /// change). Never the buyer or the remark.
    ItemDisposed,
    /// The disposal of an item was undone.
    ItemDisposalUndone,
    /// Revealing sensitive fields was refused by its rate limit (at most one entry per user
    /// and minute).
    SensitiveRateLimited,
    /// An export was made (detail: what, the format, whether with the sensitive fields).
    /// Never a value of the file.
    DataExported,
    /// An import was committed as a batch (detail: the file type, the kinds of sheets, how
    /// many rows were imported, skipped and excluded, how many list entries were created).
    /// Never a value or the file name.
    DataImported,
    /// A file was uploaded for an import (detail: its type and how many sheets). Never a value
    /// or the file name.
    ImportUploaded,
    /// An import batch was undone (detail: how many rows went).
    ImportUndone,
    /// Rows of the trash were deleted for good before their 30 days (detail: how many items,
    /// boxes and sessions, whether the whole trash was emptied). Never what they were.
    TrashEmptied,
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
            Self::InvitationCreated => "invitation_created",
            Self::InvitationRevoked => "invitation_revoked",
            Self::InvitationAccepted => "invitation_accepted",
            Self::InvitationRefused => "invitation_refused",
            Self::UserDisabled => "user_disabled",
            Self::UserEnabled => "user_enabled",
            Self::AdminGranted => "admin_granted",
            Self::AdminRevoked => "admin_revoked",
            Self::DataKeyCreated => "data_key_created",
            Self::RecoveryKitCreated => "recovery_kit_created",
            Self::RecoveryKitConfirmed => "recovery_kit_confirmed",
            Self::DataKeyRecovered => "data_key_recovered",
            Self::KeyFileRotated => "key_file_rotated",
            Self::DataKeyReplaced => "data_key_replaced",
            Self::DataKeyRotated => "data_key_rotated",
            Self::ItemDisposed => "item_disposed",
            Self::ItemDisposalUndone => "item_disposal_undone",
            Self::SensitiveRateLimited => "sensitive_rate_limited",
            Self::DataExported => "data_exported",
            Self::DataImported => "data_imported",
            Self::ImportUploaded => "import_uploaded",
            Self::ImportUndone => "import_undone",
            Self::TrashEmptied => "trash_emptied",
        }
    }
}

/// How long the full client address is kept (keep in step with the SQL below).
pub const FULL_IP_DAYS: i64 = 30;

/// How long an entry is kept at all (keep in step with the SQL below).
pub const RETENTION_DAYS: i64 = 400;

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
    shorten_old_addresses(&mut *conn).await?;
    delete_expired(&mut *conn).await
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

/// Deletes the entries older than [`RETENTION_DAYS`]. Runs with every new entry, like
/// [`shorten_old_addresses`] (the index on `at` finds the few that crossed the line), and
/// at each start, so an instance that was idle for a long time is cleaned up too.
pub async fn delete_expired(executor: impl PgExecutor<'_>) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM audit_log WHERE at < now() - interval '400 days'")
        .execute(executor)
        .await?;
    Ok(())
}

/// Actions about the data of an inventory. An admin's list of the instance leaves out
/// those of other users (`concept/security-and-privacy.md` 9); each user sees their own.
pub const INVENTORY_ACTIONS: &[Action] = &[
    Action::ItemDisposed,
    Action::ItemDisposalUndone,
    Action::SensitiveRateLimited,
    Action::DataExported,
    Action::DataImported,
    Action::ImportUploaded,
    Action::ImportUndone,
    Action::TrashEmptied,
];

/// Entries per page of the lists.
pub const PAGE: i64 = 50;

/// One entry of a list: never its details (they are for an investigation on the host,
/// and the lists stay simple), never a target's ID.
#[derive(Debug)]
pub struct Listed {
    pub id: Uuid,
    pub at: time::OffsetDateTime,
    pub action: String,
    pub ip: Option<ipnet::IpNet>,
    /// The acting account's username (admin list only).
    pub username: Option<String>,
}

/// The entries of one user, newest first, [`PAGE`] of them (one more tells whether there are
/// more): what they did, what failed on their account (a failed sign-in names the account),
/// and what an admin or the host did to it (the target is the account).
pub async fn list_of_user(
    executor: impl PgExecutor<'_>,
    user_id: Uuid,
    before: Option<Uuid>,
) -> Result<Vec<Listed>, sqlx::Error> {
    let target = format!("user:{user_id}");
    sqlx::query_as!(
        Listed,
        r#"SELECT id, at, action, ip AS "ip: ipnet::IpNet", NULL::text AS username
         FROM audit_log
         WHERE (user_id = $1 OR target = $2) AND ($3::uuid IS NULL OR id < $3)
         ORDER BY id DESC
         LIMIT $4"#,
        user_id,
        target,
        before,
        PAGE + 1,
    )
    .fetch_all(executor)
    .await
}

/// The entries of the instance for an admin, newest first: every account and instance action of
/// everyone, inventory actions only of the admin's own.
pub async fn list_of_instance(
    executor: impl PgExecutor<'_>,
    admin_id: Uuid,
    before: Option<Uuid>,
) -> Result<Vec<Listed>, sqlx::Error> {
    let inventory: Vec<String> = INVENTORY_ACTIONS
        .iter()
        .map(|action| action.as_str().to_owned())
        .collect();
    sqlx::query_as!(
        Listed,
        r#"SELECT a.id, a.at, a.action, a.ip AS "ip: ipnet::IpNet", u.username AS "username?"
         FROM audit_log a LEFT JOIN users u ON u.id = a.user_id
         WHERE (a.action <> ALL($1) OR a.user_id = $2) AND ($3::uuid IS NULL OR a.id < $3)
         ORDER BY a.id DESC
         LIMIT $4"#,
        &inventory,
        admin_id,
        before,
        PAGE + 1,
    )
    .fetch_all(executor)
    .await
}
