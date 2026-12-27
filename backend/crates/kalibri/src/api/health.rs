//! `/health`: is the app up and the database reachable?

use axum::{Json, extract::State};
use serde::Serialize;

use crate::{db, error::ApiError, web::AppState};

#[derive(Serialize)]
pub struct Health {
    /// Always `ok`.
    status: &'static str,
}

/// Public and cheap: says only that the app answers. No version, no details.
pub async fn health(State(state): State<AppState>) -> Result<Json<Health>, ApiError> {
    db::ping(&state.pool).await.map_err(|error| {
        tracing::warn!(
            error = %db::error_for_log(&error),
            "health check: database not reachable"
        );
        ApiError::Unavailable
    })?;
    Ok(Json(Health { status: "ok" }))
}
