//! Accessories on weapons (M1.7, `concept/flows.md` 5.3): the accessories of a weapon with the
//! value as configured, and assigning, moving and removing one.
//!
//! - Every handler takes [`CurrentInventory`]; another inventory's item answers `404`.
//! - Only an active accessory goes on an active weapon (`shooting`), one at a time. Moving ends
//!   the old assignment and starts the new one in one transaction, under the inventory's lock.
//! - A change names the weapon the page showed; if the accessory is elsewhere by now it is
//!   refused (`409 mount_changed`), never overwritten silently.
//! - Versions of the items stay: an assignment is no edit of their fields.

use axum::{Json, extract::State};
use serde::{Deserialize, Serialize};
use time::{Date, OffsetDateTime};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    access::{CurrentInventory, InventoryId},
    api::extract::{ApiJson, ApiPath, ApiQuery},
    db::{
        self,
        items::{Item, ItemStatus, Ownership, Selection, iso_date},
        lists::ItemKind,
    },
    error::{ApiError, FieldError, ProblemDoc},
    text,
    web::AppState,
};

/// Longest remark of an assignment.
pub const NOTE_MAX: usize = 200;

/// The accessories assigned to a weapon now.
#[derive(Debug, Serialize, ToSchema)]
pub struct ItemAccessories {
    pub accessories: Vec<Item>,
    /// Value as configured: the paid price of the weapon and of the accessories, own ones
    /// only. `null` when none of them has a price.
    pub value_rappen: Option<i64>,
    /// Own ones (the weapon included) without a paid price.
    pub without_paid_price: i64,
}

/// Assigns the accessory to a weapon, or moves it there.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct MountInput {
    /// The weapon it goes on.
    pub host_id: Uuid,
    /// The weapon it is on as the page showed it; `null`: free.
    pub from_host_id: Option<Uuid>,
    /// From when (today if not named). The old assignment ends that day.
    #[serde(default, with = "iso_date::option")]
    #[schema(value_type = Option<String>, format = Date)]
    pub on: Option<Date>,
    pub note: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct UnmountQuery {
    /// The weapon it is removed from.
    pub host_id: Uuid,
    /// Until when (`YYYY-MM-DD`; today if not named).
    #[serde(default, with = "iso_date::option")]
    #[param(value_type = Option<String>, format = Date)]
    pub on: Option<Date>,
}

#[must_use]
pub fn today() -> Date {
    OffsetDateTime::now_utc().date()
}

/// The remark, trimmed; `None` when blank.
pub fn note(value: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    let code = if value.chars().count() > NOTE_MAX {
        "too_long"
    } else if value.chars().any(text::is_hidden) {
        "invalid"
    } else {
        return Ok(Some(value.to_owned()));
    };
    Err(ApiError::Validation(vec![FieldError::new("note", code)]))
}

/// The weapon an accessory can go on: an active `shooting` item of the inventory.
pub async fn weapon(
    tx: &mut sqlx::PgConnection,
    scope: InventoryId,
    id: Uuid,
    field: &str,
) -> Result<(), ApiError> {
    let host = db::items::one(tx, scope, id)
        .await?
        .ok_or(ApiError::NotFound)?;
    if host.kind == ItemKind::Shooting && host.status == ItemStatus::Active {
        Ok(())
    } else {
        Err(ApiError::field(field, "invalid"))
    }
}

/// `GET /items/{id}/accessories`.
#[utoipa::path(
    get,
    path = "/items/{id}/accessories",
    operation_id = "list_item_accessories",
    tag = "items",
    params(("id" = Uuid, Path, description = "Item ID of the weapon")),
    responses(
        (status = 200, description = "The accessories assigned now (none for another kind of item); no class A value", body = ItemAccessories),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn accessories(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<ItemAccessories>, ApiError> {
    let scope = inventory.id();
    let host = db::items::one(&state.pool, scope, id)
        .await?
        .ok_or(ApiError::NotFound)?;
    let selection = Selection {
        host: Some(id),
        ..Selection::default()
    };
    let accessories = db::items::select(&state.pool, scope, &selection).await?;
    let own: Vec<&Item> = std::iter::once(&host)
        .chain(&accessories)
        .filter(|item| item.ownership == Ownership::Own)
        .collect();
    let prices: Vec<i64> = own.iter().filter_map(|i| i.paid_price_rappen).collect();
    let value_rappen = if prices.is_empty() {
        None
    } else {
        Some(kalibri_calc::total(&prices).map_err(ApiError::internal)?)
    };
    let without_paid_price = i64::try_from(own.len() - prices.len()).unwrap_or(i64::MAX);
    Ok(Json(ItemAccessories {
        accessories,
        value_rappen,
        without_paid_price,
    }))
}

/// `PUT /items/{id}/mount`: assigns the accessory to a weapon, or moves it from another one.
/// On the named weapon already, nothing changes.
#[utoipa::path(
    put,
    path = "/items/{id}/mount",
    operation_id = "mount_item",
    tag = "items",
    params(("id" = Uuid, Path, description = "Item ID of the accessory")),
    request_body = MountInput,
    responses(
        (status = 200, description = "The accessory", body = Item),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: the accessory or the weapon is not one of this inventory", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`mount_changed`: it is not on `from_host_id` any more", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`item` (not an active accessory), `host_id` (not an active weapon): `invalid`; `on`: `invalid` (before the assignment so far started or the last one ended); `note`: `too_long`, `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn mount(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<MountInput>,
) -> Result<Json<Item>, ApiError> {
    let note = note(input.note.as_deref())?;
    let on = input.on.unwrap_or_else(today);
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    let item = db::items::one(&mut *tx, scope, id)
        .await?
        .ok_or(ApiError::NotFound)?;
    if item.kind != ItemKind::Accessory || item.status != ItemStatus::Active {
        return Err(ApiError::field("item", "invalid"));
    }
    weapon(&mut tx, scope, input.host_id, "host_id").await?;
    let current = item.mount.as_ref().map(|m| m.host_id);
    if current == Some(input.host_id) {
        return Ok(Json(item));
    }
    if current != input.from_host_id {
        return Err(ApiError::Conflict("mount_changed"));
    }
    // Also an assignment to a weapon in the trash, which does not show: it ends here.
    let open = db::mounts::open(&mut *tx, scope, id).await?;
    let ended = db::mounts::last_end(&mut *tx, scope, id).await?;
    if open.is_some_and(|open| on < open.mounted_on) || ended.is_some_and(|ended| on < ended) {
        return Err(ApiError::field("on", "invalid"));
    }
    db::mounts::close(&mut *tx, scope, id, on).await?;
    db::mounts::insert(&mut *tx, scope, id, input.host_id, on, note.as_deref()).await?;
    let item = db::items::one(&mut *tx, scope, id)
        .await?
        .ok_or(ApiError::NotFound)?;
    tx.commit().await?;
    Ok(Json(item))
}

/// `DELETE /items/{id}/mount`: ends the assignment of the accessory to a weapon.
#[utoipa::path(
    delete,
    path = "/items/{id}/mount",
    operation_id = "unmount_item",
    tag = "items",
    params(("id" = Uuid, Path, description = "Item ID of the accessory"), UnmountQuery),
    responses(
        (status = 200, description = "The accessory, now free", body = Item),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`mount_changed`: it is not on `host_id` (any more)", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`on`: `invalid` (before the assignment started); `query`: `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn unmount(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(query): ApiQuery<UnmountQuery>,
) -> Result<Json<Item>, ApiError> {
    let on = query.on.unwrap_or_else(today);
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    db::items::one(&mut *tx, scope, id)
        .await?
        .ok_or(ApiError::NotFound)?;
    let open = db::mounts::open(&mut *tx, scope, id)
        .await?
        .filter(|open| !open.host_deleted && open.host_item_id == query.host_id)
        .ok_or(ApiError::Conflict("mount_changed"))?;
    if on < open.mounted_on {
        return Err(ApiError::field("on", "invalid"));
    }
    db::mounts::close(&mut *tx, scope, id, on).await?;
    let item = db::items::one(&mut *tx, scope, id)
        .await?
        .ok_or(ApiError::NotFound)?;
    tx.commit().await?;
    Ok(Json(item))
}
