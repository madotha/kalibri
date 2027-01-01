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

/// Whose business an action is: it decides who sees it in the lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Sign-in, accounts and the instance: an admin sees everyone's.
    Account,
    /// The data of an inventory: only its owner sees it, admins included
    /// (`concept/security-and-privacy.md` 9).
    Inventory,
}

/// Declares [`Action`]: each entry names the variant, its stored string and its [`Scope`], so an
/// action without a scope does not compile, and none can be missing from [`Action::ALL`].
macro_rules! actions {
    ($($(#[$doc:meta])* $name:ident => $text:literal, $scope:ident;)+) => {
        /// Actions written to the audit log; the strings are stable.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Action {
            $($(#[$doc])* $name,)+
        }

        impl Action {
            /// Every action.
            pub const ALL: &[Self] = &[$(Self::$name),+];

            #[must_use]
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$name => $text,)+
                }
            }

            #[must_use]
            pub fn scope(self) -> Scope {
                match self {
                    $(Self::$name => Scope::$scope,)+
                }
            }
        }
    };
}

actions! {
    LoginSucceeded => "login_succeeded", Account;
    LoginFailed => "login_failed", Account;
    /// A failure that started a pause (detail: scope and seconds).
    LoginPaused => "login_paused", Account;
    Logout => "logout", Account;
    /// The user ended one of their sessions from the list.
    SessionRevoked => "session_revoked", Account;
    /// The user ended all their other sessions (detail: how many).
    OtherSessionsRevoked => "other_sessions_revoked", Account;
    /// A sign-in refused by the rate limit (at most one entry per client network
    /// and minute).
    AuthRateLimited => "auth_rate_limited", Account;
    /// An attempt refused because of a pause (at most one entry per key and
    /// network and minute).
    AuthRefusedPaused => "auth_refused_paused", Account;
    /// The first start created the `admin` account (detail: whether the password
    /// was generated or came from `INITIAL_ADMIN_PASSWORD`).
    FirstRunAdminCreated => "first_run_admin_created", Account;
    /// The user set a new password (the session that did it is the target).
    PasswordChanged => "password_changed", Account;
    /// A wrong current password at a password change.
    PasswordChangeFailed => "password_change_failed", Account;
    /// A password was reset: by an operator on the host (`kalibri admin
    /// reset-password`, detail `via: cli`) or by an admin (`via: admin`, how many
    /// sessions ended and invitations were revoked). Never the password.
    PasswordReset => "password_reset", Account;
    /// An admin picked another username (detail: from, to).
    UsernameChanged => "username_changed", Account;
    /// The app ended a session (detail: why).
    SessionEnded => "session_ended", Account;
    /// An admin saved the instance settings (detail: the new values).
    InstanceSettingsChanged => "instance_settings_changed", Account;
    /// The first-run wizard was finished.
    SetupCompleted => "setup_completed", Account;
    /// The password was right; the sign-in waits for the second factor.
    LoginTotpRequired => "login_totp_required", Account;
    /// A wrong, replayed or malformed second-factor code.
    TotpFailed => "totp_failed", Account;
    /// TOTP codes are refused after too many wrong ones (a recovery code or a
    /// reset opens them again).
    TotpLocked => "totp_locked", Account;
    /// The user set up TOTP (detail: how many other sessions ended).
    TotpEnabled => "totp_enabled", Account;
    /// The user switched TOTP off (detail: how many other sessions ended).
    TotpDisabled => "totp_disabled", Account;
    /// The user replaced the recovery codes.
    TotpRecoveryCodesRenewed => "totp_recovery_codes_renewed", Account;
    /// A user's second factor was removed: by an operator on the host
    /// (`kalibri admin reset-totp`) or by an admin (`via: admin`).
    TotpReset => "totp_reset", Account;
    /// A wrong password at a step-up.
    PasswordCheckFailed => "password_check_failed", Account;
    /// The user proved who they are again (detail: the second factor used, or
    /// `via: oidc` for a new sign-in at the provider).
    StepUp => "step_up", Account;
    /// A flow through the identity provider did not sign in, link or confirm
    /// (detail: the reason; without a flow at most once a minute per network).
    OidcLoginFailed => "oidc_login_failed", Account;
    /// The user linked an identity of the provider (detail: the issuer).
    OidcLinked => "oidc_linked", Account;
    /// The user removed a linked identity.
    OidcUnlinked => "oidc_unlinked", Account;
    /// Who may use the password form changed (detail: to, via admin or cli).
    PasswordLoginChanged => "password_login_changed", Account;
    /// A right password was refused because the password form is limited to
    /// admins (break-glass); at most once a minute per user.
    PasswordLoginRefused => "password_login_refused", Account;
    /// An admin created an invitation (detail: when it expires; never the link).
    InvitationCreated => "invitation_created", Account;
    /// An admin revoked an open invitation (detail: who created it).
    InvitationRevoked => "invitation_revoked", Account;
    /// A new account was made with an invitation (the new user is the actor;
    /// detail: `via` password or oidc, and who invited).
    InvitationAccepted => "invitation_accepted", Account;
    /// A token that leads to no open invitation (at most once a minute per
    /// client network; never the token).
    InvitationRefused => "invitation_refused", Account;
    /// An admin disabled an account (detail: sessions ended, invitations revoked).
    UserDisabled => "user_disabled", Account;
    /// An admin enabled an account again.
    UserEnabled => "user_enabled", Account;
    /// An admin made a user an instance admin.
    AdminGranted => "admin_granted", Account;
    /// An admin removed a user's admin role (detail: invitations revoked).
    AdminRevoked => "admin_revoked", Account;
    /// The first start made the data key and its `file` slot.
    DataKeyCreated => "data_key_created", Account;
    /// An admin made a recovery kit (detail: whether it carries the backup
    /// private key, whether it replaced an earlier kit). Never the code or a key.
    RecoveryKitCreated => "recovery_kit_created", Account;
    /// An admin confirmed that the kit is stored away from the server.
    RecoveryKitConfirmed => "recovery_kit_confirmed", Account;
    /// The recovery code opened the data key and wrapped it for the current
    /// key file (`kalibri admin recover-data-key`).
    DataKeyRecovered => "data_key_recovered", Account;
    /// The data key was wrapped for a new key file (`kalibri admin rotate-key-file`).
    KeyFileRotated => "key_file_rotated", Account;
    /// A lost data key was replaced by a new one; the old values stay unreadable
    /// (`kalibri admin replace-lost-data-key`, detail: how many slots went).
    DataKeyReplaced => "data_key_replaced", Account;
    /// Every class A value was encrypted again under a new data key (`kalibri admin
    /// rotate-data-key`; detail: how many values, how many could not be read, whether the
    /// recovery kit went).
    DataKeyRotated => "data_key_rotated", Account;
    /// An item was disposed of, or its disposal changed (detail: the kind, whether it was a
    /// change). Never the buyer or the remark.
    ItemDisposed => "item_disposed", Inventory;
    /// The disposal of an item was undone.
    ItemDisposalUndone => "item_disposal_undone", Inventory;
    /// Revealing sensitive fields was refused by its rate limit (at most one entry per user
    /// and minute).
    SensitiveRateLimited => "sensitive_rate_limited", Inventory;
    /// An export was made (detail: what, the format, whether with the sensitive fields).
    /// Never a value of the file.
    DataExported => "data_exported", Inventory;
    /// An import was committed as a batch (detail: the file type, the kinds of sheets, how
    /// many rows were imported, skipped and excluded, how many list entries were created).
    /// Never a value or the file name.
    DataImported => "data_imported", Inventory;
    /// A file was uploaded for an import (detail: its type and how many sheets). Never a value
    /// or the file name.
    ImportUploaded => "import_uploaded", Inventory;
    /// An import batch was undone (detail: how many rows went).
    ImportUndone => "import_undone", Inventory;
    /// Rows of the trash were deleted for good before their 30 days (detail: how many items,
    /// boxes and sessions, whether the whole trash was emptied). Never what they were.
    TrashEmptied => "trash_emptied", Inventory;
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

/// The stored strings of the actions about the data of an inventory. An admin's list of the
/// instance leaves out those of other users.
fn inventory_actions() -> Vec<String> {
    Action::ALL
        .iter()
        .filter(|action| action.scope() == Scope::Inventory)
        .map(|action| action.as_str().to_owned())
        .collect()
}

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
    let inventory = inventory_actions();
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

#[cfg(test)]
mod tests {
    use super::inventory_actions;

    #[test]
    fn an_admin_does_not_see_these_actions_of_other_users() {
        assert_eq!(
            inventory_actions(),
            [
                "item_disposed",
                "item_disposal_undone",
                "sensitive_rate_limited",
                "data_exported",
                "data_imported",
                "import_uploaded",
                "import_undone",
                "trash_emptied",
            ]
        );
    }
}
