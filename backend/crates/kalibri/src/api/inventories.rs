//! The signed-in user's inventory: the scope of all domain data (M1.2).
//!
//! The pattern of every domain route: the handler takes
//! [`CurrentInventory`], and the query filters by its ID, so an ID of another
//! inventory answers `404` exactly like an unknown one.

use axum::{Json, extract::State};
use serde::Serialize;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::CurrentInventory,
    api::extract::ApiPath,
    db::{self, inventories::Summary},
    error::{ApiError, ProblemDoc},
    web::AppState,
};

/// An inventory: one per account, made with it.
#[derive(Debug, Serialize, ToSchema)]
pub struct InventoryResponse {
    pub id: Uuid,
    pub name: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

impl From<Summary> for InventoryResponse {
    fn from(summary: Summary) -> Self {
        Self {
            id: summary.id,
            name: summary.name,
            created_at: summary.created_at,
        }
    }
}

/// `GET /inventory`: the signed-in user's own inventory.
#[utoipa::path(
    get,
    path = "/inventory",
    tag = "inventory",
    responses(
        (status = 200, description = "The inventory of the signed-in account", body = InventoryResponse),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`password_change_required` or `second_factor_required`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn current(
    State(state): State<AppState>,
    inventory: CurrentInventory,
) -> Result<Json<InventoryResponse>, ApiError> {
    let scope = inventory.id();
    let found = db::inventories::get(&state.pool, scope, scope.get())
        .await?
        .ok_or_else(|| ApiError::Internal("the session's inventory is gone".into()))?;
    Ok(Json(found.into()))
}

/// `GET /inventories/{id}`: an inventory by its ID, if it is the signed-in
/// user's own. Another account's inventory answers `404`, exactly like an
/// unknown ID.
#[utoipa::path(
    get,
    path = "/inventories/{id}",
    tag = "inventory",
    params(("id" = Uuid, Path, description = "Inventory ID")),
    responses(
        (status = 200, description = "The inventory", body = InventoryResponse),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`password_change_required` or `second_factor_required`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: no inventory of this account with this ID", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn get(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<InventoryResponse>, ApiError> {
    db::inventories::get(&state.pool, inventory.id(), id)
        .await?
        .map(|found| Json(found.into()))
        .ok_or(ApiError::NotFound)
}
