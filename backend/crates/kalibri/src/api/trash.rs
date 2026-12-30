//! `/trash` (M1.14, `concept/flows.md` 5.2, `data-model.md` 9): the items and ammunition boxes
//! in the trash on one page, and deleting them for good before their 30 days are over.
//! Restoring stays with `POST /items/{id}/restore` and `POST /ammo/boxes/{id}/restore`.
//!
//! - Every handler takes [`CurrentInventory`]; an item or box of another inventory, or one that
//!   is not in the trash, answers `404` and nothing is deleted.
//! - Deleting for good cannot be undone, so it takes [`StepUp`] (a sign-in confirmed within
//!   the last 10 minutes) and is audited (`trash_emptied`, with counts only).
//! - The list shows what can still be restored (deleted within the last 30 days); older rows
//!   go lazily (`db::items::purge_trash`, `db::ammo::purge_trash`) and are deleted here too.

use axum::{Json, extract::State, http::StatusCode};
use serde::Serialize;
use serde_json::json;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::{CurrentInventory, StepUp},
    api::extract::ApiPath,
    client_ip::ClientIp,
    db::{
        self,
        ammo::AmmoBox,
        audit::Action,
        items::{Item, Selection},
    },
    error::{ApiError, ProblemDoc},
    web::AppState,
};

/// The trash of the inventory: what can still be restored, the last deleted first.
#[derive(Debug, Serialize, ToSchema)]
pub struct Trash {
    /// Items deleted in the last 30 days; no class A value.
    pub items: Vec<Item>,
    /// Ammunition boxes deleted in the last 30 days.
    pub boxes: Vec<AmmoBox>,
}

/// What was deleted for good.
#[derive(Debug, Serialize, ToSchema)]
pub struct TrashEmptied {
    pub items: u64,
    pub boxes: u64,
}

/// `GET /trash`: the items and boxes in the trash.
#[utoipa::path(
    get,
    path = "/trash",
    operation_id = "get_trash",
    tag = "trash",
    responses(
        (status = 200, description = "Items and boxes deleted in the last 30 days, the last deleted first; no class A value", body = Trash),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn list(
    State(state): State<AppState>,
    inventory: CurrentInventory,
) -> Result<Json<Trash>, ApiError> {
    let scope = inventory.id();
    let selection = Selection {
        trash: true,
        ..Selection::default()
    };
    let mut tx = state.pool.begin().await?;
    let items = db::items::select(&mut *tx, scope, &selection).await?;
    let boxes = db::ammo::trash_boxes(&mut *tx, scope).await?;
    tx.commit().await?;
    Ok(Json(Trash { items, boxes }))
}

/// Deletes for good what `item` and `ammo_box` name (or everything in the trash), audited.
async fn delete(
    state: &AppState,
    inventory: &CurrentInventory,
    client: ClientIp,
    item: Option<Uuid>,
    ammo_box: Option<Uuid>,
) -> Result<TrashEmptied, ApiError> {
    let all = item.is_none() && ammo_box.is_none();
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    let items = if all || item.is_some() {
        db::trash::delete_items(&mut tx, scope, item).await?
    } else {
        0
    };
    let boxes = if all || ammo_box.is_some() {
        db::trash::delete_boxes(&mut tx, scope, ammo_box).await?
    } else {
        0
    };
    if !all && items + boxes == 0 {
        if let Some(id) = item
            && db::trash::item_in_sessions(&mut tx, scope, id).await?
        {
            return Err(ApiError::Conflict("used_in_sessions"));
        }
        return Err(ApiError::NotFound);
    }
    if items + boxes > 0 {
        db::audit::record(
            &mut tx,
            Some(inventory.user.id()),
            Action::TrashEmptied,
            Some(("inventory", scope.get())),
            Some(client.0),
            json!({ "items": items, "boxes": boxes, "all": all }),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(TrashEmptied { items, boxes })
}

/// `DELETE /trash`: empties the trash; everything in it is deleted for good, except items that
/// session lines name.
#[utoipa::path(
    delete,
    path = "/trash",
    operation_id = "empty_trash",
    tag = "trash",
    responses(
        (status = 200, description = "How many items and boxes were deleted for good", body = TrashEmptied),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`step_up_required`: confirm the sign-in first", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn empty(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    _fresh: StepUp,
    client: ClientIp,
) -> Result<Json<TrashEmptied>, ApiError> {
    Ok(Json(delete(&state, &inventory, client, None, None).await?))
}

/// `DELETE /trash/items/{id}`: deletes one item of the trash for good, with its assignments.
#[utoipa::path(
    delete,
    path = "/trash/items/{id}",
    operation_id = "delete_trashed_item",
    tag = "trash",
    params(("id" = Uuid, Path, description = "Item ID")),
    responses(
        (status = 204, description = "Deleted for good"),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`step_up_required`: confirm the sign-in first", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: no item of this inventory in the trash", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`used_in_sessions`: session lines name it; it stays while they exist", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn delete_item(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    _fresh: StepUp,
    client: ClientIp,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    delete(&state, &inventory, client, Some(id), None).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /trash/boxes/{id}`: deletes one box of the trash for good, with its movements; its
/// number stays given.
#[utoipa::path(
    delete,
    path = "/trash/boxes/{id}",
    operation_id = "delete_trashed_ammo_box",
    tag = "trash",
    params(("id" = Uuid, Path, description = "Box ID")),
    responses(
        (status = 204, description = "Deleted for good"),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`step_up_required`: confirm the sign-in first", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: no box of this inventory in the trash", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn delete_box(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    _fresh: StepUp,
    client: ClientIp,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    delete(&state, &inventory, client, None, Some(id)).await?;
    Ok(StatusCode::NO_CONTENT)
}
