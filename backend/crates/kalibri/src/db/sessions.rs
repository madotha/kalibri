//! `sessions`: server-side sign-in sessions, looked up by the SHA-256 of the token.

use sqlx::{PgExecutor, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::auth::session::{ABSOLUTE_LIFETIME, IDLE_LIFETIME, PENDING_LIFETIME, TOUCH_INTERVAL};

fn days(duration: time::Duration) -> i32 {
    i32::try_from(duration.whole_days()).expect("lifetime in days fits i32")
}

fn minutes(duration: time::Duration) -> i32 {
    i32::try_from(duration.whole_minutes()).expect("lifetime in minutes fits i32")
}

/// A new session; returns its ID. It ends [`ABSOLUTE_LIFETIME`] from now at the latest.
pub async fn create(
    executor: impl PgExecutor<'_>,
    token_hash: &[u8],
    user_id: Uuid,
    state: &str,
    auth_method: &str,
    user_agent: Option<&str>,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar!(
        "INSERT INTO sessions (token_hash, user_id, state, auth_method, authenticated_at,
                               last_seen_at, idle_expires_at, absolute_expires_at, user_agent)
         VALUES ($1, $2, $3, $4, now(), now(),
                 now() + make_interval(days => $5), now() + make_interval(days => $6), $7)
         RETURNING id",
        token_hash,
        user_id,
        state,
        auth_method,
        days(IDLE_LIFETIME),
        days(ABSOLUTE_LIFETIME),
        user_agent,
    )
    .fetch_one(executor)
    .await
}

/// A live session and the user it belongs to.
#[derive(Debug, Clone)]
#[allow(clippy::struct_excessive_bools)] // independent facts of one account and session
pub struct Found {
    pub id: Uuid,
    pub user_id: Uuid,
    /// `active`, or `totp_pending` (a password step waiting for its code).
    pub state: String,
    pub auth_method: String,
    pub authenticated_at: OffsetDateTime,
    pub last_seen_at: OffsetDateTime,
    pub username: String,
    pub is_admin: bool,
    pub must_change_password: bool,
    /// The user has a confirmed authenticator.
    pub has_second_factor: bool,
    /// The instance setting "second factor required" (before
    /// `REQUIRE_SECOND_FACTOR` is applied).
    pub second_factor_required: bool,
    /// The account's inventory (`None` only if the invariant "one per user"
    /// were broken; domain routes then refuse).
    pub inventory_id: Option<Uuid>,
    pub now: OffsetDateTime,
}

/// The session for a token hash, if it has not expired (idle or absolute; a
/// session waiting for its second factor after [`PENDING_LIFETIME`]) and its
/// user is not disabled. One query for every request: the account, its second
/// factor, the inventory and the instance setting come along.
pub async fn find(pool: &PgPool, token_hash: &[u8]) -> Result<Option<Found>, sqlx::Error> {
    sqlx::query_as!(
        Found,
        r#"SELECT s.id, s.user_id, s.state, s.auth_method, s.authenticated_at, s.last_seen_at,
                  u.username, u.is_admin, u.must_change_password,
                  EXISTS (SELECT 1 FROM totp_credentials t
                          WHERE t.user_id = u.id AND t.confirmed_at IS NOT NULL) AS "has_second_factor!",
                  i.require_second_factor AS second_factor_required,
                  inv.id AS "inventory_id?",
                  now() AS "now!"
           FROM sessions s JOIN users u ON u.id = s.user_id CROSS JOIN instance_settings i
                LEFT JOIN inventories inv ON inv.owner_id = u.id
           WHERE s.token_hash = $1
             AND s.idle_expires_at > now()
             AND s.absolute_expires_at > now()
             AND (s.state = 'active' OR s.created_at > now() - make_interval(mins => $2))
             AND u.disabled_at IS NULL"#,
        token_hash,
        minutes(PENDING_LIFETIME),
    )
    .fetch_optional(pool)
    .await
}

/// Ends a session waiting for its second factor and returns its user, if it
/// is still live ([`PENDING_LIFETIME`] from its start). Only one request can
/// take it, so one password step never yields two sessions.
pub async fn take_pending(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "DELETE FROM sessions
         WHERE id = $1 AND state = 'totp_pending' AND created_at > now() - make_interval(mins => $2)
         RETURNING user_id",
        id,
        minutes(PENDING_LIFETIME),
    )
    .fetch_optional(executor)
    .await
}

/// Counts a wrong code typed in a session waiting for its second factor;
/// returns the new count (`None`: the session is gone).
pub async fn add_code_failure(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Option<i32>, sqlx::Error> {
    sqlx::query_scalar!(
        "UPDATE sessions SET code_failures = code_failures + 1
         WHERE id = $1 AND state = 'totp_pending'
         RETURNING code_failures",
        id
    )
    .fetch_optional(executor)
    .await
}

/// Step-up: the user proved who they are again now (password, and the second
/// factor if they have one).
pub async fn stepped_up(executor: impl PgExecutor<'_>, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE sessions SET authenticated_at = now() WHERE id = $1",
        id
    )
    .execute(executor)
    .await?;
    Ok(())
}

/// Carries the time of the last full proof over to a session that replaces
/// another one (a password change starts a new session, but typing the
/// password alone is no step-up for an account with a second factor). At most
/// now.
pub async fn set_authenticated_at(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE sessions SET authenticated_at = least($2, now()) WHERE id = $1",
        id,
        at,
    )
    .execute(executor)
    .await?;
    Ok(())
}

/// Records use and extends the idle lifetime (never past the absolute end).
/// Written at most once per [`TOUCH_INTERVAL`].
pub async fn touch(pool: &PgPool, found: &Found) -> Result<(), sqlx::Error> {
    if found.now - found.last_seen_at < TOUCH_INTERVAL {
        return Ok(());
    }
    sqlx::query!(
        "UPDATE sessions
         SET last_seen_at = now(),
             idle_expires_at = LEAST(now() + make_interval(days => $2), absolute_expires_at)
         WHERE id = $1",
        found.id,
        days(IDLE_LIFETIME),
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Ends the session with this token hash, whatever its state: someone signs in
/// again with the same browser.
pub async fn delete_by_token(
    executor: impl PgExecutor<'_>,
    token_hash: &[u8],
) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM sessions WHERE token_hash = $1", token_hash)
        .execute(executor)
        .await?;
    Ok(())
}

/// Ends a session.
pub async fn delete(executor: impl PgExecutor<'_>, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM sessions WHERE id = $1", id)
        .execute(executor)
        .await?;
    Ok(())
}

/// Ends a session of `user_id`; false when there is no such session of theirs.
pub async fn delete_own(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    user_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query!(
        "DELETE FROM sessions WHERE id = $1 AND user_id = $2",
        id,
        user_id
    )
    .execute(executor)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// Ends every session of a user (the password was reset). Returns how many.
pub async fn delete_all_of_user(
    executor: impl PgExecutor<'_>,
    user_id: Uuid,
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query!("DELETE FROM sessions WHERE user_id = $1", user_id)
        .execute(executor)
        .await?;
    Ok(done.rows_affected())
}

/// Counts a wrong current password typed in this session; returns the count
/// (`i32::MAX` when the session is gone).
pub async fn add_password_failure(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<i32, sqlx::Error> {
    sqlx::query_scalar!(
        "UPDATE sessions SET password_failures = password_failures + 1 WHERE id = $1
         RETURNING password_failures",
        id
    )
    .fetch_optional(executor)
    .await
    .map(|count| count.unwrap_or(i32::MAX))
}

/// Ends every session of a user but `keep` ("sign out everywhere else"). Returns
/// how many were ended.
pub async fn delete_others_of_user(
    executor: impl PgExecutor<'_>,
    user_id: Uuid,
    keep: Uuid,
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query!(
        "DELETE FROM sessions WHERE user_id = $1 AND id <> $2",
        user_id,
        keep
    )
    .execute(executor)
    .await?;
    Ok(done.rows_affected())
}

/// Removes a user's expired sessions (they no longer work anyway), also
/// password steps whose code never came.
pub async fn purge_expired_of_user(
    executor: impl PgExecutor<'_>,
    user_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "DELETE FROM sessions
         WHERE user_id = $1
           AND (idle_expires_at <= now() OR absolute_expires_at <= now()
                OR (state = 'totp_pending' AND created_at <= now() - make_interval(mins => $2)))",
        user_id,
        minutes(PENDING_LIFETIME),
    )
    .execute(executor)
    .await?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct Listed {
    pub id: Uuid,
    pub auth_method: String,
    pub authenticated_at: OffsetDateTime,
    pub last_seen_at: OffsetDateTime,
    pub user_agent: Option<String>,
}

/// The user's live sessions, most recently used first.
pub async fn list_of_user(pool: &PgPool, user_id: Uuid) -> Result<Vec<Listed>, sqlx::Error> {
    sqlx::query_as!(
        Listed,
        "SELECT id, auth_method, authenticated_at, last_seen_at, user_agent
         FROM sessions
         WHERE user_id = $1 AND state = 'active'
           AND idle_expires_at > now() AND absolute_expires_at > now()
         ORDER BY last_seen_at DESC, id DESC",
        user_id
    )
    .fetch_all(pool)
    .await
}

/// The ID of the session with this token hash, whatever its state or age: a
/// sign-in through the provider ends it when it is done (the session cookie
/// does not come along with the provider's redirect, so the flow keeps it).
pub async fn id_by_token(
    executor: impl PgExecutor<'_>,
    token_hash: &[u8],
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!("SELECT id FROM sessions WHERE token_hash = $1", token_hash)
        .fetch_optional(executor)
        .await
}

/// A signed-in session as a flow through the provider finds it again.
#[derive(Debug, Clone)]
pub struct Live {
    pub auth_method: String,
    pub authenticated_at: OffsetDateTime,
}

/// The session `id` of `user_id`, if it is still signed in (active, not
/// expired) and the user is not disabled; locked until the transaction ends.
pub async fn live_active_for_update(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    user_id: Uuid,
) -> Result<Option<Live>, sqlx::Error> {
    sqlx::query_as!(
        Live,
        "SELECT s.auth_method, s.authenticated_at
         FROM sessions s JOIN users u ON u.id = s.user_id
         WHERE s.id = $1 AND s.user_id = $2 AND s.state = 'active'
           AND s.idle_expires_at > now() AND s.absolute_expires_at > now()
           AND u.disabled_at IS NULL
         FOR UPDATE OF s",
        id,
        user_id,
    )
    .fetch_optional(executor)
    .await
}

/// Ends every other session of a user that was opened with `auth_method`
/// (a sign-in method was removed). Returns how many.
pub async fn delete_others_of_user_by_method(
    executor: impl PgExecutor<'_>,
    user_id: Uuid,
    keep: Uuid,
    auth_method: &str,
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query!(
        "DELETE FROM sessions WHERE user_id = $1 AND id <> $2 AND auth_method = $3",
        user_id,
        keep,
        auth_method,
    )
    .execute(executor)
    .await?;
    Ok(done.rows_affected())
}
