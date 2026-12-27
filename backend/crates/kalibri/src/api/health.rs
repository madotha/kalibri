//! `/health`: is the app up?

use axum::Json;
use serde::Serialize;

#[derive(Serialize)]
pub struct Health {
    /// Always `ok`.
    status: &'static str,
}

/// Public and cheap: says only that the app answers. No version, no details.
pub async fn health() -> Json<Health> {
    Json(Health { status: "ok" })
}
