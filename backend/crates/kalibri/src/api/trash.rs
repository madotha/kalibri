//! `/trash` (M1.14, `concept/flows.md` 5.2, `data-model.md` 9): the items, ammunition boxes,
//! shooting sessions and events in the trash on one page, and deleting them for good before
//! their 30 days are over. Restoring stays with `POST /items/{id}/restore`,
//! `POST /ammo/boxes/{id}/restore`, `POST /range-sessions/{id}/restore` and
//! `POST /events/{id}/restore`.
//!
//! - Every handler takes [`CurrentInventory`]; an item, box or session of another inventory, or one that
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
        events::EventSummary,
        items::{Item, Selection},
        range_sessions::SessionSummary,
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
    /// Shooting sessions deleted in the last 30 days.
    pub sessions: Vec<SessionSummary>,
    /// Events deleted in the last 30 days.
    pub events: Vec<EventSummary>,
}

/// What was deleted for good.
#[derive(Debug, Serialize, ToSchema)]
pub struct TrashEmptied {
    pub items: u64,
    pub boxes: u64,
    pub sessions: u64,
    pub events: u64,
}

/// `GET /trash`: the items, boxes and sessions in the trash.
#[utoipa::path(
    get,
    path = "/trash",
    operation_id = "get_trash",
    tag = "trash",
    responses(
        (status = 200, description = "Items, boxes, sessions and events deleted in the last 30 days, the last deleted first; no class A value", body = Trash),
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
    let sessions = db::range_sessions::summaries(&mut *tx, scope, true, None, None).await?;
    let events = db::events::summaries(&mut tx, scope, true, None).await?;
    tx.commit().await?;
    Ok(Json(Trash {
        items,
        boxes,
        sessions,
        events,
    }))
}

/// What one request deletes for good.
#[derive(Clone, Copy)]
enum What {
    All,
    Item(Uuid),
    Box(Uuid),
    Session(Uuid),
    Event(Uuid),
}

/// Deletes for good what `what` names, audited. Sessions go before events and items: emptying
/// the trash also deletes an item that only trashed sessions named. An event takes the sessions
/// along that are in the trash with it.
async fn delete(
    state: &AppState,
    inventory: &CurrentInventory,
    client: ClientIp,
    what: What,
) -> Result<TrashEmptied, ApiError> {
    let all = matches!(what, What::All);
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    let sessions = match what {
        What::All => db::trash::delete_sessions(&mut tx, scope, None).await?,
        What::Session(id) => db::trash::delete_sessions(&mut tx, scope, Some(id)).await?,
        _ => 0,
    };
    let events = match what {
        What::All => db::trash::delete_events(&mut tx, scope, None).await?,
        What::Event(id) => db::trash::delete_events(&mut tx, scope, Some(id)).await?,
        _ => 0,
    };
    let items = match what {
        What::All => db::trash::delete_items(&mut tx, scope, None).await?,
        What::Item(id) => db::trash::delete_items(&mut tx, scope, Some(id)).await?,
        _ => 0,
    };
    let boxes = match what {
        What::All => db::trash::delete_boxes(&mut tx, scope, None).await?,
        What::Box(id) => db::trash::delete_boxes(&mut tx, scope, Some(id)).await?,
        _ => 0,
    };
    let none = items + boxes + sessions + events == 0;
    if !all && none {
        if let What::Item(id) = what
            && db::trash::item_in_sessions(&mut tx, scope, id).await?
        {
            return Err(ApiError::Conflict("used_in_sessions"));
        }
        return Err(ApiError::NotFound);
    }
    if !none {
        db::audit::record(
            &mut tx,
            Some(inventory.user.id()),
            Action::TrashEmptied,
            Some(("inventory", scope.get())),
            Some(client.0),
            json!({ "items": items, "boxes": boxes, "sessions": sessions, "events": events, "all": all }),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(TrashEmptied {
        items,
        boxes,
        sessions,
        events,
    })
}

/// `DELETE /trash`: empties the trash; everything in it is deleted for good, except items that
/// session lines name.
#[utoipa::path(
    delete,
    path = "/trash",
    operation_id = "empty_trash",
    tag = "trash",
    responses(
        (status = 200, description = "How many items, boxes, sessions and events were deleted for good", body = TrashEmptied),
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
    Ok(Json(delete(&state, &inventory, client, What::All).await?))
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
    delete(&state, &inventory, client, What::Item(id)).await?;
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
    delete(&state, &inventory, client, What::Box(id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /trash/sessions/{id}`: deletes one shooting session of the trash for good, with its
/// lines.
#[utoipa::path(
    delete,
    path = "/trash/sessions/{id}",
    operation_id = "delete_trashed_range_session",
    tag = "trash",
    params(("id" = Uuid, Path, description = "Session ID")),
    responses(
        (status = 204, description = "Deleted for good"),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`step_up_required`: confirm the sign-in first", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: no session of this inventory in the trash", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn delete_session(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    _fresh: StepUp,
    client: ClientIp,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    delete(&state, &inventory, client, What::Session(id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /trash/events/{id}`: deletes one event of the trash for good, with its participants,
/// cost lines and the sessions that are in the trash with it.
#[utoipa::path(
    delete,
    path = "/trash/events/{id}",
    operation_id = "delete_trashed_event",
    tag = "trash",
    params(("id" = Uuid, Path, description = "Event ID")),
    responses(
        (status = 204, description = "Deleted for good"),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`step_up_required`: confirm the sign-in first", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: no event of this inventory in the trash", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn delete_event(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    _fresh: StepUp,
    client: ClientIp,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    delete(&state, &inventory, client, What::Event(id)).await?;
    Ok(StatusCode::NO_CONTENT)
}
