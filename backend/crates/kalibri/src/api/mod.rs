//! The JSON API under `/api/v1`, one file per resource.

use axum::{Router, routing::get};

use crate::{error::ApiError, web::AppState};

mod health;

/// All `/api/v1` routes.
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health::health))
        .method_not_allowed_fallback(method_not_allowed)
        .fallback(not_found)
}

pub async fn not_found() -> ApiError {
    ApiError::NotFound
}

async fn method_not_allowed() -> ApiError {
    ApiError::MethodNotAllowed
}
