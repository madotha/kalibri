//! `/lists`: the values the user extends (M1.3): categories and subcategories,
//! manufacturers, vendors and calibres, and since M2.1 places and facilities (their create
//! and update routes are in [`crate::api::places`]). All of them are renamed and hidden by an update
//! that names the version it read, merged into another entry, or deleted while nothing
//! refers to them. Delete and merge are under `/lists/entries/{list}/{id}`: a path of their
//! own, since the update routes name each list.
//!
//! Every handler takes [`CurrentInventory`]; an ID of another inventory answers `404`,
//! in the path and in the body. Every write holds the inventory's row
//! ([`db::lists::locked`]), so the checks of the unique keys hold.
//!
//! Later tables that refer to a list (items since M1.5, ammunition since M1.8, sessions since
//! M2.2) use a foreign
//! key without a delete action, which makes `delete` answer `in_use` by itself, and add their
//! `UPDATE` to [`merge`]; `tests/server/lists.rs` pins the references so that neither is
//! forgotten. An item or product whose references a merge changes gets a new `version`: an
//! open editor of it is stale. Merging brands or calibres can make two products the same
//! (brand, calibre, description): they become one, as `POST /ammo/types/{id}/merge` does, and
//! the list merge is refused like that one when their box numbers collide.

use std::collections::HashSet;

use axum::{Json, extract::State, http::StatusCode};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::{CurrentInventory, InventoryId},
    api::{
        extract::{ApiJson, ApiPath},
        places,
    },
    db::{
        self,
        lists::{
            Calibre, Category, CategoryScope, ItemKind, Lists, Manufacturer, Subcategory, Vendor,
            VendorKind,
        },
    },
    error::{ApiError, FieldError, ProblemDoc},
    lists::name_key,
    text,
    web::AppState,
};

/// Longest name or alias, in characters.
pub const NAME_MAX: usize = 100;
/// Longest note and link, in characters.
pub const TEXT_MAX: usize = 500;
/// Most aliases and accepted calibres one update may name (a merge can make more).
pub const ALIASES_MAX: usize = 100;
/// Highest low-stock threshold, in rounds.
pub const LOW_STOCK_MAX: i32 = 1_000_000;

/// Which list a delete or a merge is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ListName {
    Categories,
    Subcategories,
    Manufacturers,
    Vendors,
    Calibres,
    Places,
    Facilities,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NewCategory {
    /// Fixed once made.
    pub scope: CategoryScope,
    pub name: String,
    /// Items only, required there, fixed once made.
    pub kind: Option<ItemKind>,
    /// Ammunition only; `false` if not named.
    pub reusable: Option<bool>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateCategory {
    pub name: String,
    /// Ammunition only.
    pub reusable: Option<bool>,
    pub hidden: bool,
    pub version: i32,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NewSubcategory {
    pub category_id: Uuid,
    pub name: String,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateSubcategory {
    pub name: String,
    pub hidden: bool,
    pub version: i32,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NewManufacturer {
    pub name: String,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateManufacturer {
    pub name: String,
    pub hidden: bool,
    pub version: i32,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NewVendor {
    pub name: String,
    pub kind: VendorKind,
    pub url: Option<String>,
    pub note: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateVendor {
    pub name: String,
    pub kind: VendorKind,
    pub url: Option<String>,
    pub note: Option<String>,
    pub hidden: bool,
    pub version: i32,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NewCalibre {
    pub name: String,
    pub low_stock_rounds: Option<i32>,
    pub note: Option<String>,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub accepts: Vec<Uuid>,
}

/// The whole calibre: the aliases and accepted calibres named here replace the old ones.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateCalibre {
    pub name: String,
    pub low_stock_rounds: Option<i32>,
    pub note: Option<String>,
    pub aliases: Vec<String>,
    pub accepts: Vec<Uuid>,
    pub hidden: bool,
    pub version: i32,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct MergeEntry {
    /// The entry that stays.
    pub into_id: Uuid,
}

/// Collects every rejected field, so a form shows all at once.
#[derive(Default)]
pub(crate) struct Check(Vec<FieldError>);

impl Check {
    pub(crate) fn reject(&mut self, field: &str, code: &str) {
        self.0.push(FieldError::new(field, code));
    }

    /// A name or alias: trimmed, 1 to [`NAME_MAX`] characters, visible, with at least a
    /// letter or digit.
    pub(crate) fn name(&mut self, field: &str, value: &str) -> String {
        let name = value.trim();
        if name.is_empty() {
            self.reject(field, "required");
        } else if name.chars().count() > NAME_MAX {
            self.reject(field, "too_long");
        } else if text::has_hidden(name) || name_key(name).is_empty() {
            self.reject(field, "invalid");
        }
        name.to_owned()
    }

    /// An optional single line; empty is none.
    pub(crate) fn line(&mut self, field: &str, value: Option<&str>) -> Option<String> {
        let line = value.map(str::trim).filter(|line| !line.is_empty())?;
        if line.chars().count() > TEXT_MAX {
            self.reject(field, "too_long");
        } else if text::has_hidden(line) {
            self.reject(field, "invalid");
        }
        Some(line.to_owned())
    }

    /// A link: `http` or `https` only, so that nothing else is ever opened on a tap.
    fn url(&mut self, value: Option<&str>) -> Option<String> {
        let url = self.line("url", value)?;
        let lower = url.to_ascii_lowercase();
        let rest = lower
            .strip_prefix("https://")
            .or_else(|| lower.strip_prefix("http://"));
        if rest.is_none_or(str::is_empty) || url.contains(char::is_whitespace) {
            self.reject("url", "invalid");
        }
        Some(url)
    }

    pub(crate) fn done(self) -> Result<(), ApiError> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(ApiError::Validation(self.0))
        }
    }
}

pub(crate) fn taken(field: &str) -> ApiError {
    ApiError::field(field, "taken")
}

/// The row of the answer to a write (or a `404`).
pub(crate) fn one<T>(rows: Vec<T>) -> Result<T, ApiError> {
    rows.into_iter().next().ok_or(ApiError::NotFound)
}

/// An update names the version it read; another one is a `409` with the row as it is.
pub(crate) fn same_version<T: Serialize>(
    current: &T,
    version: i32,
    sent: i32,
) -> Result<(), ApiError> {
    if version == sent {
        return Ok(());
    }
    let current = serde_json::to_value(current).map_err(ApiError::internal)?;
    Err(ApiError::VersionConflict(Box::new(current)))
}

/// Seeds the inventory's lists if this is their first use, then locks it for a write.
pub(crate) async fn write(
    state: &AppState,
    scope: InventoryId,
) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, ApiError> {
    db::lists::ensure_seeded(&state.pool, scope).await?;
    Ok(db::lists::locked(&state.pool, scope).await?)
}

/// `GET /lists`: every list of the own inventory. The first call writes the starting values.
#[utoipa::path(
    get,
    path = "/lists",
    tag = "lists",
    responses(
        (status = 200, description = "The lists, hidden entries included", body = Lists),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`password_change_required` or `second_factor_required`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn all(
    State(state): State<AppState>,
    inventory: CurrentInventory,
) -> Result<Json<Lists>, ApiError> {
    let scope = inventory.id();
    db::lists::ensure_seeded(&state.pool, scope).await?;
    let pool = &state.pool;
    Ok(Json(Lists {
        categories: db::lists::categories(pool, scope, None).await?,
        subcategories: db::lists::subcategories(pool, scope, None).await?,
        manufacturers: db::lists::manufacturers(pool, scope, None).await?,
        vendors: db::lists::vendors(pool, scope, None).await?,
        calibres: db::lists::calibres(pool, scope, None).await?,
        places: db::lists::places(pool, scope, None).await?,
        facilities: db::lists::facilities(pool, scope, None).await?,
    }))
}

async fn category_name_free(
    tx: &mut PgConnection,
    scope: InventoryId,
    of: CategoryScope,
    name: &str,
    except: Option<Uuid>,
) -> Result<(), ApiError> {
    let used = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM categories WHERE inventory_id = $1 AND scope = $2
           AND name_key = $3 AND id IS DISTINCT FROM $4) AS "used!""#,
        scope.get(),
        of as CategoryScope,
        name_key(name),
        except,
    )
    .fetch_one(tx)
    .await?;
    if used { Err(taken("name")) } else { Ok(()) }
}

/// `POST /lists/categories`.
#[utoipa::path(
    post,
    path = "/lists/categories",
    tag = "lists",
    request_body = NewCategory,
    responses(
        (status = 201, description = "The new category, last in its order", body = Category),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`name`: `required`, `too_long`, `invalid`, `taken`; `kind`, `reusable`: `required`, `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn create_category(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiJson(body): ApiJson<NewCategory>,
) -> Result<(StatusCode, Json<Category>), ApiError> {
    let mut check = Check::default();
    let name = check.name("name", &body.name);
    match body.scope {
        CategoryScope::Item => {
            if body.kind.is_none() {
                check.reject("kind", "required");
            }
            if body.reusable.is_some() {
                check.reject("reusable", "invalid");
            }
        }
        CategoryScope::Ammo => {
            if body.kind.is_some() {
                check.reject("kind", "invalid");
            }
        }
    }
    check.done()?;
    let reusable = (body.scope == CategoryScope::Ammo).then(|| body.reusable.unwrap_or(false));
    let scope = inventory.id();
    let mut tx = write(&state, scope).await?;
    category_name_free(&mut tx, scope, body.scope, &name, None).await?;
    let id = sqlx::query_scalar!(
        "INSERT INTO categories (inventory_id, scope, name, name_key, kind, reusable, sort)
         VALUES ($1, $2, $3, $4, $5, $6, (SELECT coalesce(max(sort) + 1, 0) FROM categories
                 WHERE inventory_id = $1 AND scope = $2))
         RETURNING id",
        scope.get(),
        body.scope as CategoryScope,
        name,
        name_key(&name),
        body.kind as Option<ItemKind>,
        reusable,
    )
    .fetch_one(&mut *tx)
    .await?;
    let row = one(db::lists::categories(&mut *tx, scope, Some(id)).await?)?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(row)))
}

/// `PUT /lists/categories/{id}`: rename, hide, reusable.
#[utoipa::path(
    put,
    path = "/lists/categories/{id}",
    tag = "lists",
    params(("id" = Uuid, Path, description = "Category ID")),
    request_body = UpdateCategory,
    responses(
        (status = 200, description = "The category", body = Category),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`version_conflict`, with the category as it is", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`name`: `required`, `too_long`, `invalid`, `taken`; `reusable`: `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn update_category(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<UpdateCategory>,
) -> Result<Json<Category>, ApiError> {
    let mut check = Check::default();
    let name = check.name("name", &body.name);
    let scope = inventory.id();
    let mut tx = write(&state, scope).await?;
    let current = one(db::lists::categories(&mut *tx, scope, Some(id)).await?)?;
    if current.scope == CategoryScope::Item && body.reusable.is_some() {
        check.reject("reusable", "invalid");
    }
    check.done()?;
    same_version(&current, current.version, body.version)?;
    category_name_free(&mut tx, scope, current.scope, &name, Some(id)).await?;
    sqlx::query!(
        "UPDATE categories SET name = $3, name_key = $4, reusable = coalesce($5, reusable),
                hidden = $6, version = version + 1
         WHERE id = $1 AND inventory_id = $2",
        id,
        scope.get(),
        name,
        name_key(&name),
        body.reusable,
        body.hidden,
    )
    .execute(&mut *tx)
    .await?;
    let row = one(db::lists::categories(&mut *tx, scope, Some(id)).await?)?;
    tx.commit().await?;
    Ok(Json(row))
}

async fn subcategory_name_free(
    tx: &mut PgConnection,
    scope: InventoryId,
    category: Uuid,
    name: &str,
    except: Option<Uuid>,
) -> Result<(), ApiError> {
    let used = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM subcategories WHERE inventory_id = $1
           AND category_id = $2 AND name_key = $3 AND id IS DISTINCT FROM $4) AS "used!""#,
        scope.get(),
        category,
        name_key(name),
        except,
    )
    .fetch_one(tx)
    .await?;
    if used { Err(taken("name")) } else { Ok(()) }
}

/// `POST /lists/subcategories`.
#[utoipa::path(
    post,
    path = "/lists/subcategories",
    tag = "lists",
    request_body = NewSubcategory,
    responses(
        (status = 201, description = "The new subcategory", body = Subcategory),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: no category of this inventory with `category_id`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`name`: `required`, `too_long`, `invalid`, `taken`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn create_subcategory(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiJson(body): ApiJson<NewSubcategory>,
) -> Result<(StatusCode, Json<Subcategory>), ApiError> {
    let mut check = Check::default();
    let name = check.name("name", &body.name);
    check.done()?;
    let scope = inventory.id();
    let mut tx = write(&state, scope).await?;
    let category = one(db::lists::categories(&mut *tx, scope, Some(body.category_id)).await?)?;
    subcategory_name_free(&mut tx, scope, category.id, &name, None).await?;
    let id = sqlx::query_scalar!(
        "INSERT INTO subcategories (inventory_id, category_id, name, name_key, sort)
         VALUES ($1, $2, $3, $4, (SELECT coalesce(max(sort) + 1, 0) FROM subcategories
                 WHERE category_id = $2))
         RETURNING id",
        scope.get(),
        category.id,
        name,
        name_key(&name),
    )
    .fetch_one(&mut *tx)
    .await?;
    let row = one(db::lists::subcategories(&mut *tx, scope, Some(id)).await?)?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(row)))
}

/// `PUT /lists/subcategories/{id}`: rename, hide.
#[utoipa::path(
    put,
    path = "/lists/subcategories/{id}",
    tag = "lists",
    params(("id" = Uuid, Path, description = "Subcategory ID")),
    request_body = UpdateSubcategory,
    responses(
        (status = 200, description = "The subcategory", body = Subcategory),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`version_conflict`, with the subcategory as it is", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`name`: `required`, `too_long`, `invalid`, `taken`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn update_subcategory(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<UpdateSubcategory>,
) -> Result<Json<Subcategory>, ApiError> {
    let mut check = Check::default();
    let name = check.name("name", &body.name);
    check.done()?;
    let scope = inventory.id();
    let mut tx = write(&state, scope).await?;
    let current = one(db::lists::subcategories(&mut *tx, scope, Some(id)).await?)?;
    same_version(&current, current.version, body.version)?;
    subcategory_name_free(&mut tx, scope, current.category_id, &name, Some(id)).await?;
    sqlx::query!(
        "UPDATE subcategories SET name = $3, name_key = $4, hidden = $5, version = version + 1
         WHERE id = $1 AND inventory_id = $2",
        id,
        scope.get(),
        name,
        name_key(&name),
        body.hidden,
    )
    .execute(&mut *tx)
    .await?;
    let row = one(db::lists::subcategories(&mut *tx, scope, Some(id)).await?)?;
    tx.commit().await?;
    Ok(Json(row))
}

async fn manufacturer_name_free(
    tx: &mut PgConnection,
    scope: InventoryId,
    name: &str,
    except: Option<Uuid>,
) -> Result<(), ApiError> {
    let used = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM manufacturers WHERE inventory_id = $1
           AND name_key = $2 AND id IS DISTINCT FROM $3) AS "used!""#,
        scope.get(),
        name_key(name),
        except,
    )
    .fetch_one(tx)
    .await?;
    if used { Err(taken("name")) } else { Ok(()) }
}

/// `POST /lists/manufacturers`.
#[utoipa::path(
    post,
    path = "/lists/manufacturers",
    tag = "lists",
    request_body = NewManufacturer,
    responses(
        (status = 201, description = "The new manufacturer", body = Manufacturer),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`name`: `required`, `too_long`, `invalid`, `taken`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn create_manufacturer(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiJson(body): ApiJson<NewManufacturer>,
) -> Result<(StatusCode, Json<Manufacturer>), ApiError> {
    let mut check = Check::default();
    let name = check.name("name", &body.name);
    check.done()?;
    let scope = inventory.id();
    let mut tx = write(&state, scope).await?;
    manufacturer_name_free(&mut tx, scope, &name, None).await?;
    let id = sqlx::query_scalar!(
        "INSERT INTO manufacturers (inventory_id, name, name_key) VALUES ($1, $2, $3)
         RETURNING id",
        scope.get(),
        name,
        name_key(&name),
    )
    .fetch_one(&mut *tx)
    .await?;
    let row = one(db::lists::manufacturers(&mut *tx, scope, Some(id)).await?)?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(row)))
}

/// `PUT /lists/manufacturers/{id}`: rename, hide.
#[utoipa::path(
    put,
    path = "/lists/manufacturers/{id}",
    tag = "lists",
    params(("id" = Uuid, Path, description = "Manufacturer ID")),
    request_body = UpdateManufacturer,
    responses(
        (status = 200, description = "The manufacturer", body = Manufacturer),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`version_conflict`, with the manufacturer as it is", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`name`: `required`, `too_long`, `invalid`, `taken`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn update_manufacturer(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<UpdateManufacturer>,
) -> Result<Json<Manufacturer>, ApiError> {
    let mut check = Check::default();
    let name = check.name("name", &body.name);
    check.done()?;
    let scope = inventory.id();
    let mut tx = write(&state, scope).await?;
    let current = one(db::lists::manufacturers(&mut *tx, scope, Some(id)).await?)?;
    same_version(&current, current.version, body.version)?;
    manufacturer_name_free(&mut tx, scope, &name, Some(id)).await?;
    sqlx::query!(
        "UPDATE manufacturers SET name = $3, name_key = $4, hidden = $5, version = version + 1
         WHERE id = $1 AND inventory_id = $2",
        id,
        scope.get(),
        name,
        name_key(&name),
        body.hidden,
    )
    .execute(&mut *tx)
    .await?;
    let row = one(db::lists::manufacturers(&mut *tx, scope, Some(id)).await?)?;
    tx.commit().await?;
    Ok(Json(row))
}

async fn vendor_name_free(
    tx: &mut PgConnection,
    scope: InventoryId,
    name: &str,
    except: Option<Uuid>,
) -> Result<(), ApiError> {
    let used = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM vendors WHERE inventory_id = $1
           AND name_key = $2 AND id IS DISTINCT FROM $3) AS "used!""#,
        scope.get(),
        name_key(name),
        except,
    )
    .fetch_one(tx)
    .await?;
    if used { Err(taken("name")) } else { Ok(()) }
}

/// `POST /lists/vendors`.
#[utoipa::path(
    post,
    path = "/lists/vendors",
    tag = "lists",
    request_body = NewVendor,
    responses(
        (status = 201, description = "The new vendor", body = Vendor),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`name`: `required`, `too_long`, `invalid`, `taken`; `url`, `note`: `too_long`, `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn create_vendor(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiJson(body): ApiJson<NewVendor>,
) -> Result<(StatusCode, Json<Vendor>), ApiError> {
    let mut check = Check::default();
    let name = check.name("name", &body.name);
    let url = check.url(body.url.as_deref());
    let note = check.line("note", body.note.as_deref());
    check.done()?;
    let scope = inventory.id();
    let mut tx = write(&state, scope).await?;
    vendor_name_free(&mut tx, scope, &name, None).await?;
    let id = sqlx::query_scalar!(
        "INSERT INTO vendors (inventory_id, name, name_key, kind, url, note)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
        scope.get(),
        name,
        name_key(&name),
        body.kind as VendorKind,
        url,
        note,
    )
    .fetch_one(&mut *tx)
    .await?;
    let row = one(db::lists::vendors(&mut *tx, scope, Some(id)).await?)?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(row)))
}

/// `PUT /lists/vendors/{id}`: rename, edit, hide.
#[utoipa::path(
    put,
    path = "/lists/vendors/{id}",
    tag = "lists",
    params(("id" = Uuid, Path, description = "Vendor ID")),
    request_body = UpdateVendor,
    responses(
        (status = 200, description = "The vendor", body = Vendor),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`version_conflict`, with the vendor as it is", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`name`: `required`, `too_long`, `invalid`, `taken`; `url`, `note`: `too_long`, `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn update_vendor(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<UpdateVendor>,
) -> Result<Json<Vendor>, ApiError> {
    let mut check = Check::default();
    let name = check.name("name", &body.name);
    let url = check.url(body.url.as_deref());
    let note = check.line("note", body.note.as_deref());
    check.done()?;
    let scope = inventory.id();
    let mut tx = write(&state, scope).await?;
    let current = one(db::lists::vendors(&mut *tx, scope, Some(id)).await?)?;
    same_version(&current, current.version, body.version)?;
    vendor_name_free(&mut tx, scope, &name, Some(id)).await?;
    sqlx::query!(
        "UPDATE vendors SET name = $3, name_key = $4, kind = $5, url = $6, note = $7,
                hidden = $8, version = version + 1
         WHERE id = $1 AND inventory_id = $2",
        id,
        scope.get(),
        name,
        name_key(&name),
        body.kind as VendorKind,
        url,
        note,
        body.hidden,
    )
    .execute(&mut *tx)
    .await?;
    let row = one(db::lists::vendors(&mut *tx, scope, Some(id)).await?)?;
    tx.commit().await?;
    Ok(Json(row))
}

/// The checked fields of a calibre.
struct CalibreFields {
    name: String,
    low_stock_rounds: Option<i32>,
    note: Option<String>,
    aliases: Vec<String>,
    accepts: Vec<Uuid>,
}

impl CalibreFields {
    /// Aliases that spell the name or an earlier alias are dropped, so are accepted
    /// calibres named twice.
    fn new(
        name: &str,
        low_stock_rounds: Option<i32>,
        note: Option<&str>,
        aliases: &[String],
        accepts: &[Uuid],
    ) -> Result<Self, ApiError> {
        let mut check = Check::default();
        let name = check.name("name", name);
        let note = check.line("note", note);
        if low_stock_rounds.is_some_and(|rounds| !(1..=LOW_STOCK_MAX).contains(&rounds)) {
            check.reject("low_stock_rounds", "invalid");
        }
        if aliases.len() > ALIASES_MAX {
            check.reject("aliases", "too_long");
        }
        if accepts.len() > ALIASES_MAX {
            check.reject("accepts", "too_long");
        }
        check.done()?;
        let mut check = Check::default();
        let mut keys = HashSet::from([name_key(&name)]);
        let aliases = aliases
            .iter()
            .filter(|alias| !alias.trim().is_empty())
            .map(|alias| check.name("aliases", alias))
            .filter(|alias| keys.insert(name_key(alias)))
            .collect();
        check.done()?;
        let mut seen = HashSet::new();
        let accepts = accepts
            .iter()
            .copied()
            .filter(|id| seen.insert(*id))
            .collect();
        Ok(Self {
            name,
            low_stock_rounds,
            note,
            aliases,
            accepts,
        })
    }

    /// The name and every alias are free among the names and aliases of the other
    /// calibres.
    async fn check_keys(
        &self,
        tx: &mut PgConnection,
        scope: InventoryId,
        except: Option<Uuid>,
    ) -> Result<(), ApiError> {
        let spellings = std::iter::once(("name", &self.name))
            .chain(self.aliases.iter().map(|alias| ("aliases", alias)));
        for (field, spelling) in spellings {
            let used = sqlx::query_scalar!(
                r#"SELECT EXISTS (
                     SELECT 1 FROM calibres WHERE inventory_id = $1 AND name_key = $2
                            AND id IS DISTINCT FROM $3
                     UNION ALL
                     SELECT 1 FROM calibre_aliases WHERE inventory_id = $1 AND alias_key = $2
                            AND calibre_id IS DISTINCT FROM $3
                   ) AS "used!""#,
                scope.get(),
                name_key(spelling),
                except,
            )
            .fetch_one(&mut *tx)
            .await?;
            if used {
                return Err(taken(field));
            }
        }
        Ok(())
    }

    /// Replaces the aliases and accepted calibres of `id`. An accepted calibre that is not
    /// in this inventory is `404`, the calibre itself `422`.
    async fn write_links(
        &self,
        tx: &mut PgConnection,
        scope: InventoryId,
        id: Uuid,
    ) -> Result<(), ApiError> {
        sqlx::query!(
            "DELETE FROM calibre_aliases WHERE calibre_id = $1 AND inventory_id = $2",
            id,
            scope.get(),
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query!(
            "DELETE FROM calibre_accepts WHERE chamber_calibre_id = $1 AND inventory_id = $2",
            id,
            scope.get(),
        )
        .execute(&mut *tx)
        .await?;
        for alias in &self.aliases {
            db::lists::insert_alias(&mut *tx, scope, id, alias).await?;
        }
        for accepted in &self.accepts {
            if *accepted == id {
                return Err(ApiError::field("accepts", "invalid"));
            }
            one(db::lists::calibres(&mut *tx, scope, Some(*accepted)).await?)?;
            db::lists::insert_accept(&mut *tx, scope, id, *accepted).await?;
        }
        Ok(())
    }
}

/// `POST /lists/calibres`.
#[utoipa::path(
    post,
    path = "/lists/calibres",
    tag = "lists",
    request_body = NewCalibre,
    responses(
        (status = 201, description = "The new calibre", body = Calibre),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: an accepted calibre is not one of this inventory", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`name`, `aliases`: `required`, `too_long`, `invalid`, `taken` (names and aliases are one namespace); `low_stock_rounds`, `note`, `accepts`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn create_calibre(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiJson(body): ApiJson<NewCalibre>,
) -> Result<(StatusCode, Json<Calibre>), ApiError> {
    let fields = CalibreFields::new(
        &body.name,
        body.low_stock_rounds,
        body.note.as_deref(),
        &body.aliases,
        &body.accepts,
    )?;
    let scope = inventory.id();
    let mut tx = write(&state, scope).await?;
    fields.check_keys(&mut tx, scope, None).await?;
    let id = sqlx::query_scalar!(
        "INSERT INTO calibres (inventory_id, name, name_key, low_stock_rounds, note)
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
        scope.get(),
        fields.name,
        name_key(&fields.name),
        fields.low_stock_rounds,
        fields.note,
    )
    .fetch_one(&mut *tx)
    .await?;
    fields.write_links(&mut tx, scope, id).await?;
    let row = one(db::lists::calibres(&mut *tx, scope, Some(id)).await?)?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(row)))
}

/// `PUT /lists/calibres/{id}`: rename, edit, aliases, accepted calibres, hide.
#[utoipa::path(
    put,
    path = "/lists/calibres/{id}",
    tag = "lists",
    params(("id" = Uuid, Path, description = "Calibre ID")),
    request_body = UpdateCalibre,
    responses(
        (status = 200, description = "The calibre", body = Calibre),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`version_conflict`, with the calibre as it is", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`name`, `aliases`: `required`, `too_long`, `invalid`, `taken`; `low_stock_rounds`, `note`, `accepts`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn update_calibre(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<UpdateCalibre>,
) -> Result<Json<Calibre>, ApiError> {
    let fields = CalibreFields::new(
        &body.name,
        body.low_stock_rounds,
        body.note.as_deref(),
        &body.aliases,
        &body.accepts,
    )?;
    let scope = inventory.id();
    let mut tx = write(&state, scope).await?;
    let current = one(db::lists::calibres(&mut *tx, scope, Some(id)).await?)?;
    same_version(&current, current.version, body.version)?;
    fields.check_keys(&mut tx, scope, Some(id)).await?;
    sqlx::query!(
        "UPDATE calibres SET name = $3, name_key = $4, low_stock_rounds = $5, note = $6,
                hidden = $7, version = version + 1
         WHERE id = $1 AND inventory_id = $2",
        id,
        scope.get(),
        fields.name,
        name_key(&fields.name),
        fields.low_stock_rounds,
        fields.note,
        body.hidden,
    )
    .execute(&mut *tx)
    .await?;
    fields.write_links(&mut tx, scope, id).await?;
    let row = one(db::lists::calibres(&mut *tx, scope, Some(id)).await?)?;
    tx.commit().await?;
    Ok(Json(row))
}

/// `404` unless the entry is one of this inventory's list.
async fn exists(
    tx: &mut PgConnection,
    scope: InventoryId,
    list: ListName,
    id: Uuid,
) -> Result<(), ApiError> {
    let id = Some(id);
    let found = match list {
        ListName::Categories => !db::lists::categories(tx, scope, id).await?.is_empty(),
        ListName::Subcategories => !db::lists::subcategories(tx, scope, id).await?.is_empty(),
        ListName::Manufacturers => !db::lists::manufacturers(tx, scope, id).await?.is_empty(),
        ListName::Vendors => !db::lists::vendors(tx, scope, id).await?.is_empty(),
        ListName::Calibres => !db::lists::calibres(tx, scope, id).await?.is_empty(),
        ListName::Places => !db::lists::places(tx, scope, id).await?.is_empty(),
        ListName::Facilities => !db::lists::facilities(tx, scope, id).await?.is_empty(),
    };
    if found {
        Ok(())
    } else {
        Err(ApiError::NotFound)
    }
}

/// Deletes the row. A reference to it (a foreign key without a delete action) refuses with
/// `409 in_use`.
pub(crate) async fn remove(
    tx: &mut PgConnection,
    scope: InventoryId,
    list: ListName,
    id: Uuid,
) -> Result<(), ApiError> {
    let scope = scope.get();
    let deleted = match list {
        ListName::Categories => {
            sqlx::query!(
                "DELETE FROM categories WHERE id = $1 AND inventory_id = $2",
                id,
                scope
            )
            .execute(tx)
            .await
        }
        ListName::Subcategories => {
            sqlx::query!(
                "DELETE FROM subcategories WHERE id = $1 AND inventory_id = $2",
                id,
                scope
            )
            .execute(tx)
            .await
        }
        ListName::Manufacturers => {
            sqlx::query!(
                "DELETE FROM manufacturers WHERE id = $1 AND inventory_id = $2",
                id,
                scope
            )
            .execute(tx)
            .await
        }
        ListName::Vendors => {
            sqlx::query!(
                "DELETE FROM vendors WHERE id = $1 AND inventory_id = $2",
                id,
                scope
            )
            .execute(tx)
            .await
        }
        ListName::Calibres => {
            sqlx::query!(
                "DELETE FROM calibres WHERE id = $1 AND inventory_id = $2",
                id,
                scope
            )
            .execute(tx)
            .await
        }
        ListName::Places => {
            sqlx::query!(
                "DELETE FROM places WHERE id = $1 AND inventory_id = $2",
                id,
                scope
            )
            .execute(tx)
            .await
        }
        ListName::Facilities => {
            sqlx::query!(
                "DELETE FROM facilities WHERE id = $1 AND inventory_id = $2",
                id,
                scope
            )
            .execute(tx)
            .await
        }
    };
    match deleted {
        Ok(done) if done.rows_affected() == 1 => Ok(()),
        Ok(_) => Err(ApiError::NotFound),
        Err(sqlx::Error::Database(error))
            if matches!(error.code().as_deref(), Some("23001" | "23503")) =>
        {
            Err(ApiError::Conflict("in_use"))
        }
        Err(error) => Err(error.into()),
    }
}

/// `DELETE /lists/entries/{list}/{id}`: only an entry that nothing refers to. A calibre takes its
/// aliases and its own list of accepted calibres with it.
#[utoipa::path(
    delete,
    path = "/lists/entries/{list}/{id}",
    tag = "lists",
    params(
        ("list" = ListName, Path, description = "The list"),
        ("id" = Uuid, Path, description = "Entry ID"),
    ),
    responses(
        (status = 204, description = "Deleted"),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`in_use`: something refers to it; merge or hide it", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn delete(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath((list, id)): ApiPath<(ListName, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let scope = inventory.id();
    let mut tx = write(&state, scope).await?;
    remove(&mut tx, scope, list, id).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Merging categories: the same scope and, for items, the same kind. Its subcategories
/// move; one whose name the target has already is merged into that one.
async fn merge_categories(
    tx: &mut PgConnection,
    scope: InventoryId,
    from: Uuid,
    into: Uuid,
) -> Result<(), ApiError> {
    let source = one(db::lists::categories(&mut *tx, scope, Some(from)).await?)?;
    let target = one(db::lists::categories(&mut *tx, scope, Some(into)).await?)?;
    if source.scope != target.scope || source.kind != target.kind {
        return Err(ApiError::Conflict("merge_mismatch"));
    }
    sqlx::query!(
        "UPDATE items SET version = version + 1 WHERE category_id = $1 AND inventory_id = $2",
        from,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    let moving = sqlx::query!(
        "SELECT s.id, t.id AS \"twin?\" FROM subcategories s
         LEFT JOIN subcategories t ON t.category_id = $2 AND t.name_key = s.name_key
         WHERE s.category_id = $1 AND s.inventory_id = $3
         ORDER BY s.sort, s.name_key",
        from,
        into,
        scope.get(),
    )
    .fetch_all(&mut *tx)
    .await?;
    for row in moving {
        match row.twin {
            Some(twin) => {
                sqlx::query!(
                    "UPDATE items SET subcategory_id = $2, category_id = $3
                     WHERE subcategory_id = $1 AND inventory_id = $4",
                    row.id,
                    twin,
                    into,
                    scope.get(),
                )
                .execute(&mut *tx)
                .await?;
                remove(&mut *tx, scope, ListName::Subcategories, row.id).await?;
            }
            // Its items follow (ON UPDATE CASCADE of their (subcategory, category) reference).
            None => {
                sqlx::query!(
                    "UPDATE subcategories SET category_id = $2, version = version + 1,
                            sort = (SELECT coalesce(max(sort) + 1, 0) FROM subcategories
                                    WHERE category_id = $2)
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
    sqlx::query!(
        "UPDATE items SET category_id = $2 WHERE category_id = $1 AND inventory_id = $3",
        from,
        into,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "UPDATE ammo_types SET category_id = $2, version = version + 1
         WHERE category_id = $1 AND inventory_id = $3",
        from,
        into,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// Products of brand or calibre `from` that `into` would make equal to another product
/// (same brand, calibre and description) are merged into that one first (refused on a box
/// number collision); the others get `into`.
async fn merge_ammo_types(
    tx: &mut PgConnection,
    scope: InventoryId,
    list: ListName,
    from: Uuid,
    into: Uuid,
) -> Result<(), ApiError> {
    let brand = list == ListName::Manufacturers;
    let twins = sqlx::query!(
        "SELECT s.id, t.id AS twin FROM ammo_types s
         JOIN ammo_types t ON t.inventory_id = s.inventory_id AND t.name_key = s.name_key
              AND t.manufacturer_id = CASE WHEN $3 THEN $2 ELSE s.manufacturer_id END
              AND t.calibre_id = CASE WHEN $3 THEN s.calibre_id ELSE $2 END
         WHERE s.inventory_id = $4
           AND CASE WHEN $3 THEN s.manufacturer_id ELSE s.calibre_id END = $1
         ORDER BY s.id",
        from,
        into,
        brand,
        scope.get(),
    )
    .fetch_all(&mut *tx)
    .await?;
    for row in twins {
        crate::api::ammo::merge_into(&mut *tx, scope, row.id, row.twin).await?;
    }
    sqlx::query!(
        "UPDATE ammo_types SET
                manufacturer_id = CASE WHEN $3 THEN $2 ELSE manufacturer_id END,
                calibre_id = CASE WHEN $3 THEN calibre_id ELSE $2 END,
                version = version + 1
         WHERE inventory_id = $4
           AND CASE WHEN $3 THEN manufacturer_id ELSE calibre_id END = $1",
        from,
        into,
        brand,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// Items with the calibre `from` get `into` instead; one that has both keeps `into`, primary
/// when `from` was.
async fn merge_item_calibres(
    tx: &mut PgConnection,
    scope: InventoryId,
    from: Uuid,
    into: Uuid,
) -> Result<(), ApiError> {
    let scope = scope.get();
    sqlx::query!(
        "UPDATE items SET version = version + 1 WHERE inventory_id = $2
         AND id IN (SELECT item_id FROM item_calibres WHERE calibre_id = $1)",
        from,
        scope,
    )
    .execute(&mut *tx)
    .await?;
    let promoted = sqlx::query_scalar!(
        "DELETE FROM item_calibres WHERE calibre_id = $1 AND inventory_id = $3
         AND item_id IN (SELECT item_id FROM item_calibres WHERE calibre_id = $2)
         RETURNING CASE WHEN is_primary THEN item_id END",
        from,
        into,
        scope,
    )
    .fetch_all(&mut *tx)
    .await?;
    let promoted: Vec<Uuid> = promoted.into_iter().flatten().collect();
    sqlx::query!(
        "UPDATE item_calibres SET is_primary = true WHERE calibre_id = $1 AND item_id = ANY($2)",
        into,
        &promoted,
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "UPDATE item_calibres SET calibre_id = $2 WHERE calibre_id = $1 AND inventory_id = $3",
        from,
        into,
        scope,
    )
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// Merging calibres: the aliases move, the name of the source becomes an alias, accepted
/// calibres move on both sides, and the threshold and note fill gaps of the target.
async fn merge_calibres(
    tx: &mut PgConnection,
    scope: InventoryId,
    from: Uuid,
    into: Uuid,
) -> Result<(), ApiError> {
    let source = one(db::lists::calibres(&mut *tx, scope, Some(from)).await?)?;
    one(db::lists::calibres(&mut *tx, scope, Some(into)).await?)?;
    let scope_id = scope.get();
    sqlx::query!(
        "UPDATE calibre_aliases SET calibre_id = $2 WHERE calibre_id = $1 AND inventory_id = $3",
        from,
        into,
        scope_id,
    )
    .execute(&mut *tx)
    .await?;
    // Chambers that accepted the source show another list: their open editors are stale.
    sqlx::query!(
        "UPDATE calibres SET version = version + 1 WHERE inventory_id = $3 AND id <> $2
         AND id IN (SELECT chamber_calibre_id FROM calibre_accepts WHERE ammo_calibre_id = $1)",
        from,
        into,
        scope_id,
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "INSERT INTO calibre_accepts (inventory_id, chamber_calibre_id, ammo_calibre_id)
         SELECT inventory_id,
                CASE WHEN chamber_calibre_id = $1 THEN $2 ELSE chamber_calibre_id END,
                CASE WHEN ammo_calibre_id = $1 THEN $2 ELSE ammo_calibre_id END
         FROM calibre_accepts
         WHERE inventory_id = $3 AND (chamber_calibre_id = $1 OR ammo_calibre_id = $1)
           AND NOT (chamber_calibre_id IN ($1, $2) AND ammo_calibre_id IN ($1, $2))
         ON CONFLICT DO NOTHING",
        from,
        into,
        scope_id,
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "DELETE FROM calibre_accepts
         WHERE inventory_id = $2 AND (chamber_calibre_id = $1 OR ammo_calibre_id = $1)",
        from,
        scope_id,
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "UPDATE calibres SET low_stock_rounds = coalesce(low_stock_rounds, $3),
                note = coalesce(note, $4), version = version + 1
         WHERE id = $1 AND inventory_id = $2",
        into,
        scope_id,
        source.low_stock_rounds,
        source.note,
    )
    .execute(&mut *tx)
    .await?;
    merge_item_calibres(&mut *tx, scope, from, into).await?;
    sqlx::query!(
        "UPDATE range_sessions SET version = version + 1 WHERE inventory_id = $2
         AND id IN (SELECT session_id FROM session_lines WHERE foreign_calibre_id = $1)",
        from,
        scope_id,
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "UPDATE session_lines SET foreign_calibre_id = $2
         WHERE foreign_calibre_id = $1 AND inventory_id = $3",
        from,
        into,
        scope_id,
    )
    .execute(&mut *tx)
    .await?;
    merge_ammo_types(&mut *tx, scope, ListName::Calibres, from, into).await?;
    remove(&mut *tx, scope, ListName::Calibres, from).await?;
    db::lists::insert_alias(&mut *tx, scope, into, &source.name).await?;
    Ok(())
}

/// `POST /lists/entries/{list}/{id}/merge`: everything that refers to `{id}` refers to `into_id`
/// afterwards, and `{id}` is gone.
#[utoipa::path(
    post,
    path = "/lists/entries/{list}/{id}/merge",
    tag = "lists",
    params(
        ("list" = ListName, Path, description = "The list"),
        ("id" = Uuid, Path, description = "The entry that goes"),
    ),
    request_body = MergeEntry,
    responses(
        (status = 204, description = "Merged"),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: either entry is not one of this list in this inventory", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`merge_mismatch`: categories of another scope or kind, subcategories of another category, facilities of another place; `box_number_taken`: brands or calibres whose merge makes two products one while their box numbers collide (in `taken`)", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`into_id`: `invalid` (the entry itself)", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn merge(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath((list, id)): ApiPath<(ListName, Uuid)>,
    ApiJson(body): ApiJson<MergeEntry>,
) -> Result<StatusCode, ApiError> {
    let scope = inventory.id();
    let into = body.into_id;
    let mut tx = write(&state, scope).await?;
    exists(&mut tx, scope, list, id).await?;
    exists(&mut tx, scope, list, into).await?;
    if id == into {
        return Err(ApiError::field("into_id", "invalid"));
    }
    match list {
        ListName::Categories => {
            merge_categories(&mut tx, scope, id, into).await?;
            remove(&mut tx, scope, list, id).await?;
        }
        ListName::Subcategories => {
            let source = one(db::lists::subcategories(&mut *tx, scope, Some(id)).await?)?;
            let target = one(db::lists::subcategories(&mut *tx, scope, Some(into)).await?)?;
            if source.category_id != target.category_id {
                return Err(ApiError::Conflict("merge_mismatch"));
            }
            sqlx::query!(
                "UPDATE items SET subcategory_id = $2, version = version + 1
                 WHERE subcategory_id = $1 AND inventory_id = $3",
                id,
                into,
                scope.get(),
            )
            .execute(&mut *tx)
            .await?;
            remove(&mut tx, scope, list, id).await?;
        }
        ListName::Manufacturers => {
            sqlx::query!(
                "UPDATE items SET manufacturer_id = $2, version = version + 1
                 WHERE manufacturer_id = $1 AND inventory_id = $3",
                id,
                into,
                scope.get(),
            )
            .execute(&mut *tx)
            .await?;
            merge_ammo_types(&mut tx, scope, list, id, into).await?;
            remove(&mut tx, scope, list, id).await?;
        }
        ListName::Vendors => {
            sqlx::query!(
                "UPDATE items SET vendor_id = $2, version = version + 1
                 WHERE vendor_id = $1 AND inventory_id = $3",
                id,
                into,
                scope.get(),
            )
            .execute(&mut *tx)
            .await?;
            sqlx::query!(
                "UPDATE ammo_types SET default_vendor_id = $2, version = version + 1
                 WHERE default_vendor_id = $1 AND inventory_id = $3",
                id,
                into,
                scope.get(),
            )
            .execute(&mut *tx)
            .await?;
            sqlx::query!(
                "UPDATE purchases SET vendor_id = $2, version = version + 1
                 WHERE vendor_id = $1 AND inventory_id = $3",
                id,
                into,
                scope.get(),
            )
            .execute(&mut *tx)
            .await?;
            remove(&mut tx, scope, list, id).await?;
        }
        ListName::Calibres => merge_calibres(&mut tx, scope, id, into).await?,
        ListName::Places => places::merge_places(&mut tx, scope, id, into).await?,
        ListName::Facilities => places::merge_facilities(&mut tx, scope, id, into).await?,
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
