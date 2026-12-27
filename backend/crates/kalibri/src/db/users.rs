//! `users`: sign-in, the first run, password changes. The user list (M0.13)
//! adds the rest.

use sqlx::{PgExecutor, PgPool};
use uuid::Uuid;

/// What a password sign-in needs to know about an account.
#[derive(Debug, Clone)]
pub struct LoginUser {
    pub id: Uuid,
    pub password_hash: Option<String>,
    pub disabled: bool,
    /// Admins keep the password form while it is limited to them (break-glass).
    pub is_admin: bool,
}

pub async fn find_for_login(
    pool: &PgPool,
    username: &str,
) -> Result<Option<LoginUser>, sqlx::Error> {
    sqlx::query_as!(
        LoginUser,
        r#"SELECT id, password_hash, disabled_at IS NOT NULL AS "disabled!", is_admin
           FROM users WHERE username = $1"#,
        username,
    )
    .fetch_optional(pool)
    .await
}

/// The signed-in user's own view of their account.
#[derive(Debug, Clone)]
#[allow(clippy::struct_excessive_bools)] // independent facts of one account and session
pub struct Profile {
    pub id: Uuid,
    pub username: String,
    pub display_name: String,
    pub is_admin: bool,
    pub must_change_password: bool,
    pub language: Option<String>,
    pub color_mode: String,
    /// An admin, and the first-run wizard is not finished.
    pub setup_pending: bool,
    /// The account has a confirmed authenticator.
    pub has_second_factor: bool,
    /// The instance setting "second factor required" (before
    /// `REQUIRE_SECOND_FACTOR` is applied).
    pub second_factor_required: bool,
}

pub async fn profile(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Option<Profile>, sqlx::Error> {
    sqlx::query_as!(
        Profile,
        r#"SELECT u.id, u.username, u.display_name, u.is_admin, u.must_change_password,
                  u.language, u.color_mode,
                  (u.is_admin AND i.setup_completed_at IS NULL) AS "setup_pending!",
                  EXISTS (SELECT 1 FROM totp_credentials t
                          WHERE t.user_id = u.id AND t.confirmed_at IS NOT NULL) AS "has_second_factor!",
                  i.require_second_factor AS second_factor_required
           FROM users u CROSS JOIN instance_settings i
           WHERE u.id = $1"#,
        id,
    )
    .fetch_optional(executor)
    .await
}

/// How many accounts there are (the first run creates one when there are none).
pub async fn count(executor: impl PgExecutor<'_>) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(r#"SELECT count(*) AS "count!" FROM users"#)
        .fetch_one(executor)
        .await
}

/// Whether an enabled admin still has to replace a first or reset password.
pub async fn admin_must_change_password(
    executor: impl PgExecutor<'_>,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM users
                          WHERE is_admin AND must_change_password AND disabled_at IS NULL) AS "pending!""#
    )
    .fetch_one(executor)
    .await
}

/// The first user: instance admin, must change the password at the first
/// sign-in. No language of its own: the instance default counts.
pub async fn create_first_admin(
    executor: impl PgExecutor<'_>,
    username: &str,
    display_name: &str,
    hash: &str,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar!(
        "INSERT INTO users (username, display_name, password_hash, is_admin, must_change_password)
         VALUES ($1, $2, $3, true, true)
         RETURNING id",
        username,
        display_name,
        hash,
    )
    .fetch_one(executor)
    .await
}

/// The stored hash (`None`: no such user, or sign-in through single sign-on only).
pub async fn password_hash(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!("SELECT password_hash FROM users WHERE id = $1", id)
        .fetch_optional(executor)
        .await
        .map(Option::flatten)
}

/// A new password chosen by the user: clears `must_change_password`.
pub async fn set_password(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    hash: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE users SET password_hash = $2, must_change_password = false, password_changed_at = now()
         WHERE id = $1",
        id,
        hash,
    )
    .execute(executor)
    .await?;
    Ok(())
}

/// A password set by an operator: it must be changed at the next sign-in.
pub async fn reset_password(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    hash: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE users SET password_hash = $2, must_change_password = true, password_changed_at = now()
         WHERE id = $1",
        id,
        hash,
    )
    .execute(executor)
    .await?;
    Ok(())
}

/// The ID of the user with this canonical username.
pub async fn id_by_username(
    executor: impl PgExecutor<'_>,
    username: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!("SELECT id FROM users WHERE username = $1", username)
        .fetch_optional(executor)
        .await
}

/// Renames a user (canonical username). False when the name is taken.
pub async fn rename(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    username: &str,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        "UPDATE users SET username = $2 WHERE id = $1
         AND NOT EXISTS (SELECT 1 FROM users WHERE username = $2 AND id <> $1)",
        id,
        username,
    )
    .execute(executor)
    .await;
    match done {
        Ok(done) => Ok(done.rows_affected() == 1),
        // Taken by a concurrent insert or rename.
        Err(sqlx::Error::Database(error)) if error.is_unique_violation() => Ok(false),
        Err(error) => Err(error),
    }
}

/// Replaces the hash only if it is still `old` (a rehash must never overwrite a
/// password changed meanwhile).
pub async fn replace_hash(
    executor: impl PgExecutor<'_>,
    id: Uuid,
    old: &str,
    new: &str,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        "UPDATE users SET password_hash = $3 WHERE id = $1 AND password_hash = $2",
        id,
        old,
        new
    )
    .execute(executor)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// The stored hash, locking the row until the transaction ends.
pub async fn password_hash_for_update(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT password_hash FROM users WHERE id = $1 FOR UPDATE",
        id
    )
    .fetch_optional(executor)
    .await
    .map(Option::flatten)
}
