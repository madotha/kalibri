//! The HTTP layer: router, request context (ID, logging), server start.

use std::{net::SocketAddr, sync::Arc, time::Instant};

use axum::{
    Extension, Router,
    extract::{MatchedPath, Request},
    http::HeaderValue,
    middleware::{self, Next},
    response::Response,
};
use sqlx::PgPool;
use tokio::net::TcpListener;
use uuid::Uuid;

use crate::{
    api,
    auth::{Auth, oidc::Oidc},
    config::Config,
    db,
    error::REQUEST_ID,
    first_run,
    keys::{self, Keys},
    origin::Scheme,
    security::{self, SecurityPolicy},
    static_app::{self, StaticApp},
};

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub pool: PgPool,
    pub auth: Arc<Auth>,
    /// The identity provider, when single sign-on is configured. Its discovery
    /// document is fetched at the first use, not at the start: the app starts
    /// while the provider is down.
    pub oidc: Option<Arc<Oidc>>,
    /// The data key of the field encryption, opened at the first use.
    pub keys: Arc<Keys>,
    /// Files uploaded for an import, between the requests of the wizard (memory only).
    pub imports: Arc<crate::import::Uploads>,
}

impl AppState {
    #[must_use]
    pub fn new(config: Config, pool: PgPool) -> Self {
        let auth = Auth::new(&config.public_origin);
        Self::with_auth(config, pool, auth)
    }

    /// With the given authentication state (tests use a manual limiter clock and
    /// the cheap test hasher).
    #[must_use]
    pub fn with_auth(config: Config, pool: PgPool, auth: Auth) -> Self {
        let oidc = Oidc::new(config.oidc.as_ref(), &config.public_url).map(Arc::new);
        let keys = Arc::new(Keys::new(config.data_key.clone()));
        Self {
            config: Arc::new(config),
            pool,
            auth: Arc::new(auth),
            oidc,
            keys,
            imports: Arc::new(crate::import::Uploads::new()),
        }
    }
}

/// Like [`try_router`]; panics when `STATIC_DIR` cannot be read (tests, where
/// the configuration is known good).
pub fn router(state: AppState) -> Router {
    try_router(state).expect("STATIC_DIR must hold a readable index.html")
}

/// The whole app: `/api/v1`, the static web app (when `STATIC_DIR` is set),
/// security and cache headers on every response.
pub fn try_router(state: AppState) -> std::io::Result<Router> {
    let mut policy = SecurityPolicy {
        app_csp: None,
        // Never over plain HTTP (development, a private address): HSTS is for https:// only.
        hsts: state.config.public_origin.scheme == Scheme::Https,
    };
    let mut app = Router::new().nest("/api/v1", api::router(&state));
    app = if let Some(dir) = &state.config.static_dir {
        let files = StaticApp::load(dir)?;
        policy.app_csp = Some(security::app_csp(&files.index_html));
        app.fallback(static_app::handler).layer(Extension(files))
    } else {
        app.fallback(api::not_found)
    };
    Ok(app
        .layer(middleware::from_fn(request_context))
        .layer(middleware::from_fn_with_state(policy, security::middleware))
        .with_state(state))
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

/// Connects, migrates, makes sure there is an admin (first run), then listens:
/// no request meets an old schema or an instance without an account.
pub async fn serve(config: Config) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let pool = db::connect(&config).await?;
    let bind_addr = config.bind_addr;
    db::migrate(&pool).await?;
    tracing::info!("database ready, migrations applied");
    // The audit log's retention also for an instance that wrote no entry for a long time.
    db::audit::shorten_old_addresses(&pool).await?;
    db::audit::delete_expired(&pool).await?;
    let state = AppState::new(config, pool);
    crate::import::store::start_sweeper(&state.imports);
    let outcome = first_run::ensure_admin(
        &state.pool,
        &state.auth.hasher,
        state.config.initial_admin_password.as_ref(),
        &state.config.default_language,
    )
    .await?;
    first_run::print_outcome(
        &outcome,
        state.config.log_format,
        state.config.initial_admin_password.is_some(),
    );
    drop(outcome);
    // The data key is made (first start) or opened now; a key file that does not open it
    // is logged and leaves only the sensitive fields unreadable.
    keys::log_state(&state.keys, &state.pool).await?;
    // The dummy hash for unknown users is made now, not at the first sign-in.
    state.auth.hasher.warm_up().await?;
    let app = try_router(state)?;
    let listener = TcpListener::bind(bind_addr).await?;
    tracing::info!(addr = %listener.local_addr()?, "listening");
    // The peer address is needed for the client IP (rate limits, sign-in pauses).
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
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
