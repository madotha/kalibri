//! Shared helpers for API tests.
//!
//! Each test gets a fresh PostgreSQL database from `#[sqlx::test]`, created with
//! the same embedded migrator the server runs at startup.

use std::collections::HashMap;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{HeaderMap, Method, Request, StatusCode},
};
use kalibri::{
    config::Config,
    web::{AppState, router},
};
use serde_json::Value;
use sqlx::PgPool;
use tower::ServiceExt;

pub fn config_with(extra: &[(&str, &str)]) -> Config {
    let mut env: HashMap<&str, &str> = HashMap::from([
        // Never used: tests receive their pool from `#[sqlx::test]`.
        ("DATABASE_URL", "postgres://unused@localhost/unused"),
    ]);
    env.extend(extra.iter().copied());
    Config::from_lookup(|name| env.get(name).map(|v| (*v).to_owned())).unwrap()
}

pub fn app(pool: PgPool) -> Router {
    router(AppState::new(config_with(&[]), pool))
}

pub struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub json: Value,
}

pub async fn call(app: &Router, method: Method, uri: &str) -> Reply {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    let bytes = to_bytes(body, 1 << 20).await.unwrap();
    Reply {
        status: parts.status,
        headers: parts.headers,
        json: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    }
}
