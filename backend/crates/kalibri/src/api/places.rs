//! `/lists/places` and `/lists/facilities` (M2.1): where sessions happen. They are lists like
//! the others: reading, delete and merge are in [`crate::api::lists`], with the same rules
//! (`version`, `409 in_use`, hidden entries keep their name). A place's name is used once per
//! inventory, a facility's once per place. Nothing is seeded: places are the user's own.
//!
//! Every handler takes [`CurrentInventory`]; an ID of another inventory answers `404`, in the
//! path and in the body.

use axum::{Json, extract::State, http::StatusCode};
use serde::Deserialize;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::{CurrentInventory, InventoryId},
    api::{
        extract::{ApiJson, ApiPath},
        lists::{Check, ListName, one, remove, same_version, taken, write},
    },
    db::{
        self,
        lists::{Facility, Place},
    },
    error::{ApiError, ProblemDoc},
    lists::name_key,
    web::AppState,
};

/// Highest rate: every amount stays exact in the browser.
pub const RATE_MAX: i64 = 9_007_199_254_740_991;

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NewPlace {
    pub name: String,
    pub note: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdatePlace {
    pub name: String,
    pub note: Option<String>,
    pub hidden: bool,
    pub version: i32,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NewFacility {
    pub place_id: Uuid,
    pub name: String,
    /// Rent per hour in whole Rappen.
    pub rate_rappen: Option<i64>,
    pub note: Option<String>,
}

/// The place of a facility is fixed once made.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateFacility {
    pub name: String,
    pub rate_rappen: Option<i64>,
    pub note: Option<String>,
    pub hidden: bool,
    pub version: i32,
}

fn rate(check: &mut Check, value: Option<i64>) {
    if value.is_some_and(|rate| !(0..=RATE_MAX).contains(&rate)) {
        check.reject("rate_rappen", "invalid");
    }
}

async fn place_name_free(
    tx: &mut PgConnection,
    scope: InventoryId,
    name: &str,
    except: Option<Uuid>,
) -> Result<(), ApiError> {
    let used = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM places WHERE inventory_id = $1
           AND name_key = $2 AND id IS DISTINCT FROM $3) AS "used!""#,
        scope.get(),
        name_key(name),
        except,
    )
    .fetch_one(tx)
    .await?;
    if used { Err(taken("name")) } else { Ok(()) }
}

async fn facility_name_free(
    tx: &mut PgConnection,
    scope: InventoryId,
    place: Uuid,
    name: &str,
    except: Option<Uuid>,
) -> Result<(), ApiError> {
    let used = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM facilities WHERE inventory_id = $1
           AND place_id = $2 AND name_key = $3 AND id IS DISTINCT FROM $4) AS "used!""#,
        scope.get(),
        place,
        name_key(name),
        except,
    )
    .fetch_one(tx)
    .await?;
    if used { Err(taken("name")) } else { Ok(()) }
}

/// `POST /lists/places`.
#[utoipa::path(
    post,
    path = "/lists/places",
    tag = "lists",
    request_body = NewPlace,
    responses(
        (status = 201, description = "The new place", body = Place),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`name`: `required`, `too_long`, `invalid`, `taken`; `note`: `too_long`, `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn create_place(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiJson(body): ApiJson<NewPlace>,
) -> Result<(StatusCode, Json<Place>), ApiError> {
    let mut check = Check::default();
    let name = check.name("name", &body.name);
    let note = check.line("note", body.note.as_deref());
    check.done()?;
    let scope = inventory.id();
    let mut tx = write(&state, scope).await?;
    place_name_free(&mut tx, scope, &name, None).await?;
    let id = sqlx::query_scalar!(
        "INSERT INTO places (inventory_id, name, name_key, note) VALUES ($1, $2, $3, $4)
         RETURNING id",
        scope.get(),
        name,
        name_key(&name),
        note,
    )
    .fetch_one(&mut *tx)
    .await?;
    let row = one(db::lists::places(&mut *tx, scope, Some(id)).await?)?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(row)))
}

/// `PUT /lists/places/{id}`: rename, remark, hide.
#[utoipa::path(
    put,
    path = "/lists/places/{id}",
    tag = "lists",
    params(("id" = Uuid, Path, description = "Place ID")),
    request_body = UpdatePlace,
    responses(
        (status = 200, description = "The place", body = Place),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`version_conflict`, with the place as it is", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`name`: `required`, `too_long`, `invalid`, `taken`; `note`: `too_long`, `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn update_place(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<UpdatePlace>,
) -> Result<Json<Place>, ApiError> {
    let mut check = Check::default();
    let name = check.name("name", &body.name);
    let note = check.line("note", body.note.as_deref());
    check.done()?;
    let scope = inventory.id();
    let mut tx = write(&state, scope).await?;
    let current = one(db::lists::places(&mut *tx, scope, Some(id)).await?)?;
    same_version(&current, current.version, body.version)?;
    place_name_free(&mut tx, scope, &name, Some(id)).await?;
    sqlx::query!(
        "UPDATE places SET name = $3, name_key = $4, note = $5, hidden = $6,
                version = version + 1
         WHERE id = $1 AND inventory_id = $2",
        id,
        scope.get(),
        name,
        name_key(&name),
        note,
        body.hidden,
    )
    .execute(&mut *tx)
    .await?;
    let row = one(db::lists::places(&mut *tx, scope, Some(id)).await?)?;
    tx.commit().await?;
    Ok(Json(row))
}

/// `POST /lists/facilities`.
#[utoipa::path(
    post,
    path = "/lists/facilities",
    tag = "lists",
    request_body = NewFacility,
    responses(
        (status = 201, description = "The new facility", body = Facility),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: no place of this inventory with `place_id`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`name`: `required`, `too_long`, `invalid`, `taken`; `rate_rappen`: `invalid`; `note`: `too_long`, `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn create_facility(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiJson(body): ApiJson<NewFacility>,
) -> Result<(StatusCode, Json<Facility>), ApiError> {
    let mut check = Check::default();
    let name = check.name("name", &body.name);
    rate(&mut check, body.rate_rappen);
    let note = check.line("note", body.note.as_deref());
    check.done()?;
    let scope = inventory.id();
    let mut tx = write(&state, scope).await?;
    let place = one(db::lists::places(&mut *tx, scope, Some(body.place_id)).await?)?;
    facility_name_free(&mut tx, scope, place.id, &name, None).await?;
    let id = sqlx::query_scalar!(
        "INSERT INTO facilities (inventory_id, place_id, name, name_key, rate_rappen, note)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
        scope.get(),
        place.id,
        name,
        name_key(&name),
        body.rate_rappen,
        note,
    )
    .fetch_one(&mut *tx)
    .await?;
    let row = one(db::lists::facilities(&mut *tx, scope, Some(id)).await?)?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(row)))
}

/// `PUT /lists/facilities/{id}`: rename, rate, remark, hide.
#[utoipa::path(
    put,
    path = "/lists/facilities/{id}",
    tag = "lists",
    params(("id" = Uuid, Path, description = "Facility ID")),
    request_body = UpdateFacility,
    responses(
        (status = 200, description = "The facility", body = Facility),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`version_conflict`, with the facility as it is", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`name`: `required`, `too_long`, `invalid`, `taken`; `rate_rappen`: `invalid`; `note`: `too_long`, `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn update_facility(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<UpdateFacility>,
) -> Result<Json<Facility>, ApiError> {
    let mut check = Check::default();
    let name = check.name("name", &body.name);
    rate(&mut check, body.rate_rappen);
    let note = check.line("note", body.note.as_deref());
    check.done()?;
    let scope = inventory.id();
    let mut tx = write(&state, scope).await?;
    let current = one(db::lists::facilities(&mut *tx, scope, Some(id)).await?)?;
    same_version(&current, current.version, body.version)?;
    facility_name_free(&mut tx, scope, current.place_id, &name, Some(id)).await?;
    sqlx::query!(
        "UPDATE facilities SET name = $3, name_key = $4, rate_rappen = $5, note = $6,
                hidden = $7, version = version + 1
         WHERE id = $1 AND inventory_id = $2",
        id,
        scope.get(),
        name,
        name_key(&name),
        body.rate_rappen,
        note,
        body.hidden,
    )
    .execute(&mut *tx)
    .await?;
    let row = one(db::lists::facilities(&mut *tx, scope, Some(id)).await?)?;
    tx.commit().await?;
    Ok(Json(row))
}

/// The facility `from` goes into `into`: its sessions move along, its rate and remark fill gaps
/// of the one that stays.
async fn fold_facility(
    tx: &mut PgConnection,
    scope: InventoryId,
    from: Uuid,
    into: Uuid,
) -> Result<(), ApiError> {
    let source = one(db::lists::facilities(&mut *tx, scope, Some(from)).await?)?;
    let target = one(db::lists::facilities(&mut *tx, scope, Some(into)).await?)?;
    // Its sessions move to the facility that stays (and to its place).
    sqlx::query!(
        "UPDATE range_sessions SET facility_id = $2, place_id = $3, version = version + 1
         WHERE facility_id = $1 AND inventory_id = $4",
        from,
        into,
        target.place_id,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    // Its events too (also final ones: their settlement is the snapshot).
    sqlx::query!(
        "UPDATE events SET facility_id = $2, place_id = $3, version = version + 1
         WHERE facility_id = $1 AND inventory_id = $4",
        from,
        into,
        target.place_id,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "UPDATE facilities SET rate_rappen = coalesce(rate_rappen, $3),
                note = coalesce(note, $4), version = version + 1
         WHERE id = $1 AND inventory_id = $2",
        into,
        scope.get(),
        source.rate_rappen,
        source.note,
    )
    .execute(&mut *tx)
    .await?;
    remove(tx, scope, ListName::Facilities, from).await
}

/// Merging places: the facilities move, one whose name the target has already is merged into
/// that one, and the remark fills a gap of the target.
pub(crate) async fn merge_places(
    tx: &mut PgConnection,
    scope: InventoryId,
    from: Uuid,
    into: Uuid,
) -> Result<(), ApiError> {
    let source = one(db::lists::places(&mut *tx, scope, Some(from)).await?)?;
    // Its sessions and events get another place: their open editors are stale.
    sqlx::query!(
        "UPDATE range_sessions SET version = version + 1 WHERE place_id = $1 AND inventory_id = $2",
        from,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "UPDATE events SET version = version + 1 WHERE place_id = $1 AND inventory_id = $2",
        from,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    let moving = sqlx::query!(
        "SELECT f.id, t.id AS \"twin?\" FROM facilities f
         LEFT JOIN facilities t ON t.place_id = $2 AND t.name_key = f.name_key
         WHERE f.place_id = $1 AND f.inventory_id = $3
         ORDER BY f.name_key, f.id",
        from,
        into,
        scope.get(),
    )
    .fetch_all(&mut *tx)
    .await?;
    for row in moving {
        match row.twin {
            Some(twin) => fold_facility(&mut *tx, scope, row.id, twin).await?,
            None => {
                sqlx::query!(
                    "UPDATE facilities SET place_id = $2, version = version + 1
                     WHERE id = $1 AND inventory_id = $3",
                    row.id,
                    into,
                    scope.get(),
                )
                .execute(&mut *tx)
                .await?;
            }
        }
    }
    // Sessions and events without a facility; those with one followed it (on update cascade).
    sqlx::query!(
        "UPDATE range_sessions SET place_id = $2
         WHERE place_id = $1 AND inventory_id = $3",
        from,
        into,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "UPDATE events SET place_id = $2 WHERE place_id = $1 AND inventory_id = $3",
        from,
        into,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "UPDATE places SET note = coalesce(note, $3), version = version + 1
         WHERE id = $1 AND inventory_id = $2",
        into,
        scope.get(),
        source.note,
    )
    .execute(&mut *tx)
    .await?;
    remove(tx, scope, ListName::Places, from).await
}

/// Merging facilities: within one place only.
pub(crate) async fn merge_facilities(
    tx: &mut PgConnection,
    scope: InventoryId,
    from: Uuid,
    into: Uuid,
) -> Result<(), ApiError> {
    let source = one(db::lists::facilities(&mut *tx, scope, Some(from)).await?)?;
    let target = one(db::lists::facilities(&mut *tx, scope, Some(into)).await?)?;
    if source.place_id != target.place_id {
        return Err(ApiError::Conflict("merge_mismatch"));
    }
    fold_facility(tx, scope, from, into).await
}
