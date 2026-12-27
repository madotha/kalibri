//! `instance_settings`: the one row of instance-wide settings. So far the name,
//! the default language and whether the first-run wizard is finished; later
//! steps add their switches.

use sqlx::PgExecutor;
use time::OffsetDateTime;

/// The settings the wizard and the administration show.
#[derive(Debug, Clone)]
pub struct Settings {
    pub instance_name: String,
    pub default_language: String,
    pub setup_completed_at: Option<OffsetDateTime>,
}

pub async fn settings(executor: impl PgExecutor<'_>) -> Result<Settings, sqlx::Error> {
    sqlx::query_as!(
        Settings,
        "SELECT instance_name, default_language, setup_completed_at FROM instance_settings"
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
         RETURNING instance_name, default_language, setup_completed_at",
        instance_name,
        default_language,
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
