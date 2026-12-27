//! `users`: what sign-in needs. Creating and changing accounts comes with the first
//! run (M0.10) and the user list (M0.13).

use sqlx::{PgExecutor, PgPool};
use uuid::Uuid;

/// What a password sign-in needs to know about an account.
#[derive(Debug, Clone)]
pub struct LoginUser {
    pub id: Uuid,
    pub password_hash: Option<String>,
    pub disabled: bool,
}

pub async fn find_for_login(
    pool: &PgPool,
    username: &str,
) -> Result<Option<LoginUser>, sqlx::Error> {
    sqlx::query_as!(
        LoginUser,
        r#"SELECT id, password_hash, disabled_at IS NOT NULL AS "disabled!"
           FROM users WHERE username = $1"#,
        username,
    )
    .fetch_optional(pool)
    .await
}

/// The signed-in user's own view of their account.
#[derive(Debug, Clone)]
pub struct Profile {
    pub id: Uuid,
    pub username: String,
    pub display_name: String,
    pub is_admin: bool,
    pub must_change_password: bool,
    pub language: Option<String>,
    pub color_mode: String,
}

pub async fn profile(
    executor: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Option<Profile>, sqlx::Error> {
    sqlx::query_as!(
        Profile,
        "SELECT id, username, display_name, is_admin, must_change_password, language, color_mode
         FROM users WHERE id = $1",
        id,
    )
    .fetch_optional(executor)
    .await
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
