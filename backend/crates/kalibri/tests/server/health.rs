//! API tests for the health route, against a real PostgreSQL.

use axum::http::{Method, StatusCode, header};
use kalibri::web::{AppState, router};
use sqlx::PgPool;

use crate::common::{app, call, config_with};

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn health_is_ok(pool: PgPool) {
    let reply = call(&app(pool), Method::GET, "/api/v1/health").await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json, serde_json::json!({"status": "ok"}));
    assert!(reply.headers.contains_key("x-request-id"));
    assert_eq!(reply.headers[header::CACHE_CONTROL], "no-store");
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn health_reports_an_unreachable_database_as_503(pool: PgPool) {
    let app = app(pool.clone());
    pool.close().await;
    let reply = call(&app, Method::GET, "/api/v1/health").await;
    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        reply.headers[header::CONTENT_TYPE],
        "application/problem+json"
    );
    assert_eq!(reply.json["code"], "unavailable");
    // Errors are API answers too: never kept in a cache.
    assert_eq!(reply.headers[header::CACHE_CONTROL], "no-store");
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn unknown_path_is_a_json_404_with_a_stable_code(pool: PgPool) {
    let app = app(pool);
    for uri in ["/api/v1/nothing-here", "/nothing-here"] {
        let reply = call(&app, Method::GET, uri).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(
            reply.headers[header::CONTENT_TYPE],
            "application/problem+json"
        );
        assert_eq!(reply.json["code"], "not_found");
        assert_eq!(reply.json["status"], 404);
    }
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn wrong_method_is_a_json_405(pool: PgPool) {
    let reply = call(&app(pool), Method::POST, "/api/v1/health").await;
    assert_eq!(reply.status, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(
        reply.headers[header::CONTENT_TYPE],
        "application/problem+json"
    );
    assert_eq!(reply.json["code"], "method_not_allowed");
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn healthcheck_succeeds_against_a_running_server(pool: PgPool) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let bind = listener.local_addr().unwrap().to_string();
    let config = config_with(&[("BIND_ADDR", bind.as_str())]);
    let app = router(AppState::new(config.clone(), pool));
    tokio::spawn(async move { axum::serve(listener, app).await });
    kalibri::healthcheck::check(&config).await.unwrap();
}
