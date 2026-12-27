//! `instance_settings`: the one row of instance-wide settings. So far the name,
//! the default language, whether the first-run wizard is finished and whether
//! accounts must have a second factor; later steps add their switches.

use sqlx::PgExecutor;
use time::OffsetDateTime;

/// The settings the wizard and the administration show.
#[derive(Debug, Clone)]
pub struct Settings {
    pub instance_name: String,
    pub default_language: String,
    pub setup_completed_at: Option<OffsetDateTime>,
    /// As stored; `REQUIRE_SECOND_FACTOR=off` overrides it.
    pub require_second_factor: bool,
}

pub async fn settings(executor: impl PgExecutor<'_>) -> Result<Settings, sqlx::Error> {
    sqlx::query_as!(
        Settings,
        "SELECT instance_name, default_language, setup_completed_at, require_second_factor
         FROM instance_settings"
    )
    .fetch_one(executor)
    .await
}

/// Saves name and default language (already checked); returns the settings now.
pub async fn update_basics(
    executor: impl PgExecutor<'_>,
    instance_name: &str,
    default_language: &str,
) -> Result<Settings, sqlx::Error> {
    sqlx::query_as!(
        Settings,
        "UPDATE instance_settings SET instance_name = $1, default_language = $2
         RETURNING instance_name, default_language, setup_completed_at, require_second_factor",
        instance_name,
        default_language,
    )
    .fetch_one(executor)
    .await
}

/// Whether accounts must have a second factor; returns the settings now.
pub async fn set_require_second_factor(
    executor: impl PgExecutor<'_>,
    required: bool,
) -> Result<Settings, sqlx::Error> {
    sqlx::query_as!(
        Settings,
        "UPDATE instance_settings SET require_second_factor = $1
         RETURNING instance_name, default_language, setup_completed_at, require_second_factor",
        required,
    )
    .fetch_one(executor)
    .await
}

/// The default language only (the first start takes it from `DEFAULT_LANGUAGE`).
pub async fn set_default_language(
    executor: impl PgExecutor<'_>,
    default_language: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE instance_settings SET default_language = $1",
        default_language
    )
    .execute(executor)
    .await?;
    Ok(())
}

/// Marks the first-run wizard as finished. False when it already was.
pub async fn complete_setup(executor: impl PgExecutor<'_>) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        "UPDATE instance_settings SET setup_completed_at = now() WHERE setup_completed_at IS NULL"
    )
    .execute(executor)
    .await?;
    Ok(done.rows_affected() == 1)
}
