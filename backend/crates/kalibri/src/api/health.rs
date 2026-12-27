//! `/health`: is the app up and the database reachable?

use axum::{Json, extract::State};
use serde::Serialize;
use utoipa::ToSchema;

use crate::{
    db,
    error::{ApiError, ProblemDoc},
    web::AppState,
};

#[derive(Serialize, ToSchema)]
pub struct Health {
    /// Always `ok`.
    status: &'static str,
}

/// Public and cheap: says only that the app answers. No version, no details.
#[utoipa::path(
    get,
    path = "/health",
    tag = "instance",
    responses(
        (status = 200, description = "The app and its database answer", body = Health),
        (status = 503, description = "`unavailable`: the database is not reachable", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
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
