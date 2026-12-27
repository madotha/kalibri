//! The JSON API under `/api/v1`, one file per resource.

use axum::{
    Router,
    extract::DefaultBodyLimit,
    middleware,
    routing::{delete, get, post},
};

use crate::{access, csrf, error::ApiError, web::AppState};

mod auth_routes;
pub mod extract;
mod health;
pub mod me;

/// JSON bodies are small; anything bigger is refused.
const BODY_LIMIT: usize = 64 * 1024;

/// All `/api/v1` routes. Every request first passes the cross-site check, then
/// the access guard (client IP, rate limits, session).
pub fn router(state: &AppState) -> Router<AppState> {
    Router::new()
        .route("/health", get(health::health))
        .route("/auth/login", post(auth_routes::login))
        .route("/auth/logout", post(auth_routes::logout))
        .route("/me", get(me::me))
        .route("/me/sessions", get(me::sessions))
        .route("/me/sessions/end-others", post(me::end_other_sessions))
        .route("/me/sessions/{id}", delete(me::revoke_session))
        .method_not_allowed_fallback(method_not_allowed)
        .fallback(not_found)
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(middleware::from_fn_with_state(state.clone(), access::guard))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            csrf::middleware,
        ))
}

pub async fn not_found() -> ApiError {
    ApiError::NotFound
}

async fn method_not_allowed() -> ApiError {
    ApiError::MethodNotAllowed
}
