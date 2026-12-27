//! API tests for the health route.

use std::collections::HashMap;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{HeaderMap, Method, Request, StatusCode, header},
};
use kalibri::{
    config::Config,
    web::{AppState, router},
};
use serde_json::Value;
use tower::ServiceExt;

fn config_with(env: &[(&str, &str)]) -> Config {
    let env: HashMap<&str, &str> = env.iter().copied().collect();
    Config::from_lookup(|name| env.get(name).map(|v| (*v).to_owned())).unwrap()
}

fn app() -> Router {
    router(AppState::new(config_with(&[])))
}

async fn call(method: Method, uri: &str) -> (StatusCode, HeaderMap, Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .body(Body::empty())
        .unwrap();
    let response = app().oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    let bytes = to_bytes(body, 4096).await.unwrap();
    let json = serde_json::from_slice(&bytes).unwrap();
    (parts.status, parts.headers, json)
}

#[tokio::test]
async fn health_is_ok() {
    let (status, headers, json) = call(Method::GET, "/api/v1/health").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json, serde_json::json!({"status": "ok"}));
    assert!(headers.contains_key("x-request-id"));
}

#[tokio::test]
async fn unknown_path_is_a_json_404_with_a_stable_code() {
    for uri in ["/api/v1/nothing-here", "/nothing-here"] {
        let (status, headers, json) = call(Method::GET, uri).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(headers[header::CONTENT_TYPE], "application/problem+json");
        assert_eq!(json["code"], "not_found");
        assert_eq!(json["status"], 404);
    }
}

#[tokio::test]
async fn wrong_method_is_a_json_405() {
    let (status, headers, json) = call(Method::POST, "/api/v1/health").await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(headers[header::CONTENT_TYPE], "application/problem+json");
    assert_eq!(json["code"], "method_not_allowed");
}

#[tokio::test]
async fn healthcheck_succeeds_against_a_running_server() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let bind = listener.local_addr().unwrap().to_string();
    let config = config_with(&[("BIND_ADDR", bind.as_str())]);
    let app = router(AppState::new(config.clone()));
    tokio::spawn(async move { axum::serve(listener, app).await });
    kalibri::healthcheck::check(&config).await.unwrap();
}
