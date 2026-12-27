//! The HTTP layer: router, request context (ID, logging), server start.

use std::{sync::Arc, time::Instant};

use axum::{
    Router,
    extract::{MatchedPath, Request},
    http::HeaderValue,
    middleware::{self, Next},
    response::Response,
};
use sqlx::PgPool;
use tokio::net::TcpListener;
use uuid::Uuid;

use crate::{api, config::Config, db, error::REQUEST_ID};

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub pool: PgPool,
}

impl AppState {
    #[must_use]
    pub fn new(config: Config, pool: PgPool) -> Self {
        Self {
            config: Arc::new(config),
            pool,
        }
    }
}

/// The whole app: `/api/v1`, everything else is not found.
pub fn router(state: AppState) -> Router {
    Router::new()
        .nest("/api/v1", api::router())
        .fallback(api::not_found)
        .layer(middleware::from_fn(request_context))
        .with_state(state)
}

/// Gives every request an ID (never taken from the client), returns it in
/// `X-Request-Id` and logs one line per request.
///
/// Logged: ID, method, route template, status, duration. Never the path
/// parameters, query string, headers or bodies.
async fn request_context(request: Request, next: Next) -> Response {
    let request_id = Uuid::now_v7().to_string();
    REQUEST_ID
        .scope(request_id.clone(), async move {
            let method = request.method().clone();
            let route = request
                .extensions()
                .get::<MatchedPath>()
                .map_or("unmatched", MatchedPath::as_str)
                .to_owned();
            let started = Instant::now();
            let mut response = next.run(request).await;

            if let Ok(value) = HeaderValue::from_str(&request_id) {
                response.headers_mut().insert("x-request-id", value);
            }
            tracing::info!(
                request_id,
                %method,
                route,
                status = response.status().as_u16(),
                duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                "request"
            );
            response
        })
        .await
}

/// Connects, migrates, then listens: no request meets an old schema.
pub async fn serve(config: Config) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let pool = db::connect(&config).await?;
    db::migrate(&pool).await?;
    tracing::info!("database ready, migrations applied");
    let listener = TcpListener::bind(config.bind_addr).await?;
    tracing::info!(addr = %listener.local_addr()?, "listening");
    axum::serve(listener, router(AppState::new(config, pool)))
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut signal) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            signal.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
    tracing::info!("shutting down");
}
