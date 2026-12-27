//! `invitations`: links that let a new person create an account. Ported from
//! Gefuel without its invitations to vehicles. Looked up by the SHA-256 of
//! the token; the token itself is never stored.
//!
//! An invitation is *open* while it is not accepted, not revoked, not
//! expired, and its creator is still an enabled admin (only admins invite,
//! `concept/security-and-privacy.md` 4.4). So disabling the inviter or taking
//! the admin role away ends their open invitations too; disabling, losing the
//! role and an admin's password or second-factor reset also revoke them for
//! good (`revoke_all_of`).
//!
//! Lock order of everything that touches these rows: settings, users (by ID),
//! invitations. Keep it, or two requests can block each other.

use sqlx::{PgConnection, PgExecutor};
use time::OffsetDateTime;
use uuid::Uuid;

/// An invitation is valid this long.
pub const LIFETIME_DAYS: i32 = 7;

/// A new invitation, as stored.
#[derive(Debug, Clone)]
pub struct Created {
    pub id: Uuid,
    pub created_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
}

pub async fn create(
    executor: impl PgExecutor<'_>,
    token_hash: &[u8],
    note: Option<&str>,
    created_by: Uuid,
) -> Result<Created, sqlx::Error> {
    sqlx::query_as!(
        Created,
        "INSERT INTO invitations (token_hash, note, created_by, expires_at)
         VALUES ($1, $2, $3, now() + make_interval(days => $4))
         RETURNING id, created_at, expires_at",
        token_hash,
        note,
        created_by,
        LIFETIME_DAYS,
    )
    .fetch_one(executor)
    .await
}

/// How many open invitations a user has made.
pub async fn open_count_of(
    executor: impl PgExecutor<'_>,
    user_id: Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM invitations
           WHERE created_by = $1 AND accepted_at IS NULL AND revoked_at IS NULL
             AND expires_at > now()"#,
        user_id,
    )
    .fetch_one(executor)
    .await
}

/// An open invitation, as the invitation page sees it.
#[derive(Debug, Clone)]
pub struct Open {
    pub id: Uuid,
    pub created_by: Uuid,
    /// The inviter's display name.
    pub invited_by: String,
    pub expires_at: OffsetDateTime,
}

/// The open invitation with this token hash.
pub async fn find_open_by_token(
    executor: impl PgExecutor<'_>,
    token_hash: &[u8],
) -> Result<Option<Open>, sqlx::Error> {
    sqlx::query_as!(
        Open,
        r#"SELECT i.id, i.created_by, u.display_name AS invited_by, i.expires_at
           FROM invitations i
           JOIN users u ON u.id = i.created_by
           WHERE i.token_hash = $1
             AND i.accepted_at IS NULL AND i.revoked_at IS NULL AND i.expires_at > now()
             AND u.disabled_at IS NULL AND u.is_admin"#,
        token_hash,
    )
    .fetch_optional(executor)
    .await
}

/// The same, locked until the transaction ends (accepting it): the inviter and
/// the invitation. A concurrent accept, revocation, or disabling or demotion
/// of the inviter waits, or is finished and then seen: the conditions are read
/// after both locks are held.
pub async fn lock_open_by_token(
    conn: &mut PgConnection,
    token_hash: &[u8],
) -> Result<Option<Open>, sqlx::Error> {
    let Some(created_by) = sqlx::query_scalar!(
        "SELECT created_by FROM invitations WHERE token_hash = $1",
        token_hash,
    )
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };
    sqlx::query!(
        "SELECT id FROM users WHERE id = $1 FOR NO KEY UPDATE",
        created_by
    )
    .fetch_optional(&mut *conn)
    .await?;
    sqlx::query!(
        "SELECT id FROM invitations WHERE token_hash = $1 FOR UPDATE",
        token_hash,
    )
    .fetch_optional(&mut *conn)
    .await?;
    find_open_by_token(conn, token_hash).await
}

/// The open invitation with this ID (sign-up through the identity provider:
/// the flow keeps the ID), locked until the transaction ends.
pub async fn lock_open_by_id(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<Open>, sqlx::Error> {
    let token_hash = sqlx::query_scalar!("SELECT token_hash FROM invitations WHERE id = $1", id)
        .fetch_optional(&mut *conn)
        .await?;
    match token_hash {
        Some(hash) => lock_open_by_token(conn, &hash).await,
        None => Ok(None),
    }
}

/// Marks a (locked, open) invitation as used by this user.
pub async fn mark_accepted(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    user_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE invitations SET accepted_at = now(), accepted_by = $2 WHERE id = $1",
        id,
        user_id,
    )
    .execute(executor)
    .await?;
    Ok(())
}

/// An open invitation in the admins' list.
#[derive(Debug, Clone)]
pub struct Listed {
    pub id: Uuid,
    pub note: Option<String>,
    pub created_by: Uuid,
    pub creator_username: String,
    pub created_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
}

/// Every open invitation, newest first. Invitations that no longer work
/// because their creator was disabled or is no admin any more are not listed.
pub async fn list_open(executor: impl PgExecutor<'_>) -> Result<Vec<Listed>, sqlx::Error> {
    sqlx::query_as!(
        Listed,
        r#"SELECT i.id, i.note, i.created_by, u.username AS creator_username, i.created_at,
                  i.expires_at
           FROM invitations i
           JOIN users u ON u.id = i.created_by
           WHERE i.accepted_at IS NULL AND i.revoked_at IS NULL AND i.expires_at > now()
             AND u.disabled_at IS NULL AND u.is_admin
           ORDER BY i.id DESC"#,
    )
    .fetch_all(executor)
    .await
}

/// Revokes an invitation that is not used, revoked or expired yet (anyone's:
/// only admins call it). Returns its creator, or `None` when there is no such
/// invitation.
pub async fn revoke(executor: impl PgExecutor<'_>, id: Uuid) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "UPDATE invitations SET revoked_at = now()
         WHERE id = $1 AND accepted_at IS NULL AND revoked_at IS NULL AND expires_at > now()
         RETURNING created_by",
        id,
    )
    .fetch_optional(executor)
    .await
}

/// Revokes all open invitations of a user: when the account is disabled or
/// loses the admin role, or its password or second factor is reset by an
/// admin (it may be in the wrong hands). Returns how many.
pub async fn revoke_all_of(
    executor: impl PgExecutor<'_>,
    created_by: Uuid,
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query!(
        "UPDATE invitations SET revoked_at = now()
         WHERE id IN (SELECT id FROM invitations
                      WHERE created_by = $1 AND accepted_at IS NULL AND revoked_at IS NULL
                      ORDER BY id FOR UPDATE)",
        created_by,
    )
    .execute(executor)
    .await?;
    Ok(done.rows_affected())
}
