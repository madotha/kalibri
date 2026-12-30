//! `/ammo/types` and `/ammo/stock` (M1.8): the products of ammunition (Munitionssorte: brand,
//! calibre and description) with their stock, merging a product spelled twice, and the stock
//! per calibre. Purchases, boxes and movements are in [`crate::api::ammo_boxes`].
//!
//! - Every handler takes [`CurrentInventory`]; another inventory's product, or a list entry of
//!   another inventory named in the body, answers `404` like an unknown one.
//! - Writes hold the inventory's row ([`db::lists::locked`]) as items and lists do, and the
//!   product's row where they change it, so a purchase (which holds only its products' rows)
//!   never meets a half-done change.
//! - Merging moves the boxes, and with them their purchases and movements, and is refused
//!   while a box number of the product that goes was given by the other one
//!   (`409 box_number_taken`, listing the numbers): renumber those boxes first.

use axum::{Json, extract::State, http::StatusCode};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::{CurrentInventory, InventoryId},
    api::{
        extract::{ApiJson, ApiPath},
        items::Check,
        lists::MergeEntry,
    },
    db::{
        self,
        ammo::{AmmoType, ProductDefects},
        lists::CategoryScope,
    },
    error::{ApiError, ProblemDoc, TakenNumber},
    lists::name_key,
    web::AppState,
};

pub const NAME_MAX: usize = 100;
pub const BULLET_KIND_MAX: usize = 50;
pub const ARTICLE_NO_MAX: usize = 100;
/// Most rounds in one box; also the bound of a movement.
pub const BOX_ROUNDS_MAX: i32 = 1_000_000;
/// Heaviest bullet in tenths of a grain (9999.9 gr).
pub const BULLET_WEIGHT_MAX: i32 = 99_999;

/// A new product (`POST`), or the whole product (`PUT`, with `version`).
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AmmoTypeInput {
    /// A category of scope `ammo`.
    pub category_id: Uuid,
    pub calibre_id: Uuid,
    /// The brand.
    pub manufacturer_id: Uuid,
    /// The description; unique per brand and calibre (compared by its key).
    pub name: String,
    /// Tenths of a grain, 1 to 99 999.
    pub bullet_weight_tenths_gr: Option<i32>,
    pub bullet_kind: Option<String>,
    /// Pre-fills rounds per box of the next purchase.
    pub default_rounds: Option<i32>,
    pub default_price_rappen: Option<i64>,
    pub default_vendor_id: Option<Uuid>,
    pub article_no: Option<String>,
    /// `http` or `https` only.
    pub url: Option<String>,
    /// The category's if not named (bolts and arrows are).
    pub reusable: Option<bool>,
    #[serde(default)]
    pub hidden: bool,
    /// Required for an update (the version that was read); not for a new product.
    pub version: Option<i32>,
}

/// An [`AmmoTypeInput`] after its checks.
struct Fields {
    category_id: Uuid,
    calibre_id: Uuid,
    manufacturer_id: Uuid,
    name: String,
    bullet_weight_tenths_gr: Option<i32>,
    bullet_kind: Option<String>,
    default_rounds: Option<i32>,
    default_price_rappen: Option<i64>,
    default_vendor_id: Option<Uuid>,
    article_no: Option<String>,
    url: Option<String>,
    reusable: Option<bool>,
    hidden: bool,
}

impl Fields {
    fn new(input: &AmmoTypeInput) -> Result<Self, ApiError> {
        let mut check = Check::default();
        let name = check.required("name", &input.name, NAME_MAX);
        if input
            .bullet_weight_tenths_gr
            .is_some_and(|w| !(1..=BULLET_WEIGHT_MAX).contains(&w))
        {
            check.reject("bullet_weight_tenths_gr", "invalid");
        }
        if input
            .default_rounds
            .is_some_and(|r| !(1..=BOX_ROUNDS_MAX).contains(&r))
        {
            check.reject("default_rounds", "invalid");
        }
        let fields = Self {
            category_id: input.category_id,
            calibre_id: input.calibre_id,
            manufacturer_id: input.manufacturer_id,
            bullet_weight_tenths_gr: input.bullet_weight_tenths_gr,
            bullet_kind: check.text(
                "bullet_kind",
                input.bullet_kind.as_deref(),
                BULLET_KIND_MAX,
                false,
            ),
            default_rounds: input.default_rounds,
            default_price_rappen: check.amount("default_price_rappen", input.default_price_rappen),
            default_vendor_id: input.default_vendor_id,
            article_no: check.text(
                "article_no",
                input.article_no.as_deref(),
                ARTICLE_NO_MAX,
                false,
            ),
            url: check.url("url", input.url.as_deref()),
            reusable: input.reusable,
            hidden: input.hidden,
            name,
        };
        check.done()?;
        Ok(fields)
    }

    /// The list entries are the inventory's (`404` otherwise) and the category is one of
    /// ammunition. Gives the category's `reusable`.
    async fn check_references(
        &self,
        tx: &mut PgConnection,
        scope: InventoryId,
    ) -> Result<bool, ApiError> {
        let category = one(db::lists::categories(&mut *tx, scope, Some(self.category_id)).await?)?;
        one(db::lists::calibres(&mut *tx, scope, Some(self.calibre_id)).await?)?;
        one(db::lists::manufacturers(&mut *tx, scope, Some(self.manufacturer_id)).await?)?;
        if let Some(id) = self.default_vendor_id {
            one(db::lists::vendors(&mut *tx, scope, Some(id)).await?)?;
        }
        if category.scope != CategoryScope::Ammo {
            return Err(ApiError::field("category_id", "invalid"));
        }
        Ok(category.reusable.unwrap_or(false))
    }

    /// The description is free for this brand and calibre.
    async fn name_free(
        &self,
        tx: &mut PgConnection,
        scope: InventoryId,
        except: Option<Uuid>,
    ) -> Result<(), ApiError> {
        let taken = sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM ammo_types
                WHERE inventory_id = $1 AND manufacturer_id = $2 AND calibre_id = $3
                  AND name_key = $4 AND id IS DISTINCT FROM $5) AS "taken!""#,
            scope.get(),
            self.manufacturer_id,
            self.calibre_id,
            name_key(&self.name),
            except,
        )
        .fetch_one(&mut *tx)
        .await?;
        if taken {
            Err(ApiError::field("name", "taken"))
        } else {
            Ok(())
        }
    }
}

pub(crate) fn one<T>(rows: Vec<T>) -> Result<T, ApiError> {
    rows.into_iter().next().ok_or(ApiError::NotFound)
}

pub(crate) fn version_matches<T: Serialize>(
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

async fn reload(tx: &mut PgConnection, scope: InventoryId, id: Uuid) -> Result<AmmoType, ApiError> {
    db::ammo::one_type(tx, scope, id)
        .await?
        .ok_or(ApiError::NotFound)
}

/// `GET /ammo/types`: every product with its stock, hidden ones too, by calibre, brand and
/// description.
#[utoipa::path(
    get,
    path = "/ammo/types",
    operation_id = "list_ammo_types",
    tag = "ammo",
    responses(
        (status = 200, description = "The products with the rounds and boxes left", body = Vec<AmmoType>),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn list(
    State(state): State<AppState>,
    inventory: CurrentInventory,
) -> Result<Json<Vec<AmmoType>>, ApiError> {
    Ok(Json(
        db::ammo::types(&state.pool, inventory.id(), None).await?,
    ))
}

/// `POST /ammo/types`: a new product. Its first box gets #1.
#[utoipa::path(
    post,
    path = "/ammo/types",
    operation_id = "create_ammo_type",
    tag = "ammo",
    request_body = AmmoTypeInput,
    responses(
        (status = 201, description = "The new product", body = AmmoType),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: a category, calibre, brand or vendor that is not one of this inventory", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`name`: `required`, `taken` (this brand and calibre have it); any text: `too_long`, `invalid`; `category_id` (not of ammunition), `url`, amounts, `default_rounds`, `bullet_weight_tenths_gr`, `version`: `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn create(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiJson(input): ApiJson<AmmoTypeInput>,
) -> Result<(StatusCode, Json<AmmoType>), ApiError> {
    if input.version.is_some() {
        return Err(ApiError::field("version", "invalid"));
    }
    let fields = Fields::new(&input)?;
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    let reusable = fields.check_references(&mut tx, scope).await?;
    fields.name_free(&mut tx, scope, None).await?;
    let id = sqlx::query_scalar!(
        "INSERT INTO ammo_types (inventory_id, category_id, calibre_id, manufacturer_id, name,
                                 name_key, bullet_weight_gr, bullet_kind, default_rounds,
                                 default_price_rappen, default_vendor_id, article_no, url,
                                 reusable, hidden)
         VALUES ($1, $2, $3, $4, $5, $6, $7::int4 / 10.0, $8, $9, $10, $11, $12, $13, $14, $15)
         RETURNING id",
        scope.get(),
        fields.category_id,
        fields.calibre_id,
        fields.manufacturer_id,
        fields.name,
        name_key(&fields.name),
        fields.bullet_weight_tenths_gr,
        fields.bullet_kind,
        fields.default_rounds,
        fields.default_price_rappen,
        fields.default_vendor_id,
        fields.article_no,
        fields.url,
        fields.reusable.unwrap_or(reusable),
        fields.hidden,
    )
    .fetch_one(&mut *tx)
    .await?;
    let created = reload(&mut tx, scope, id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(created)))
}

#[utoipa::path(
    get,
    path = "/ammo/types/{id}",
    operation_id = "get_ammo_type",
    tag = "ammo",
    params(("id" = Uuid, Path, description = "Product ID")),
    responses(
        (status = 200, description = "The product with its stock", body = AmmoType),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn get(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<AmmoType>, ApiError> {
    db::ammo::one_type(&state.pool, inventory.id(), id)
        .await?
        .map(Json)
        .ok_or(ApiError::NotFound)
}

/// `GET /ammo/types/{id}/defects`: the product's defective rounds, from sessions (not in the
/// trash) and from `defective` movements of its boxes (not in the trash), with their causes.
#[utoipa::path(
    get,
    path = "/ammo/types/{id}/defects",
    operation_id = "ammo_type_defects",
    tag = "ammo",
    params(("id" = Uuid, Path, description = "Product ID")),
    responses(
        (status = 200, description = "The defective rounds of the product, newest first", body = ProductDefects),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn defects(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<ProductDefects>, ApiError> {
    let scope = inventory.id();
    if db::ammo::one_type(&state.pool, scope, id).await?.is_none() {
        return Err(ApiError::NotFound);
    }
    Ok(Json(db::ammo::defects(&state.pool, scope, id).await?))
}

/// Holds the product's row: a purchase of it waits, and one before has given its numbers.
async fn lock_type(tx: &mut PgConnection, scope: InventoryId, id: Uuid) -> Result<(), ApiError> {
    if db::ammo::lock_types(tx, scope, &[id]).await?.is_empty() {
        return Err(ApiError::NotFound);
    }
    Ok(())
}

/// `PUT /ammo/types/{id}`: changes the product. Its boxes and their numbers stay.
#[utoipa::path(
    put,
    path = "/ammo/types/{id}",
    operation_id = "update_ammo_type",
    tag = "ammo",
    params(("id" = Uuid, Path, description = "Product ID")),
    request_body = AmmoTypeInput,
    responses(
        (status = 200, description = "The product", body = AmmoType),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: the product, or a list entry named, is not one of this inventory", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`version_conflict`, with the product as it is (a purchase also changes the values for the next one)", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "As for a new product; `version`: `required`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn update(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<AmmoTypeInput>,
) -> Result<Json<AmmoType>, ApiError> {
    let Some(version) = input.version else {
        return Err(ApiError::field("version", "required"));
    };
    let fields = Fields::new(&input)?;
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    lock_type(&mut tx, scope, id).await?;
    let current = reload(&mut tx, scope, id).await?;
    version_matches(&current, current.version, version)?;
    fields.check_references(&mut tx, scope).await?;
    fields.name_free(&mut tx, scope, Some(id)).await?;
    sqlx::query!(
        "UPDATE ammo_types SET category_id = $3, calibre_id = $4, manufacturer_id = $5, name = $6,
                name_key = $7, bullet_weight_gr = $8::int4 / 10.0, bullet_kind = $9,
                default_rounds = $10, default_price_rappen = $11, default_vendor_id = $12,
                article_no = $13, url = $14, reusable = $15, hidden = $16,
                version = version + 1, updated_at = now()
         WHERE id = $1 AND inventory_id = $2",
        id,
        scope.get(),
        fields.category_id,
        fields.calibre_id,
        fields.manufacturer_id,
        fields.name,
        name_key(&fields.name),
        fields.bullet_weight_tenths_gr,
        fields.bullet_kind,
        fields.default_rounds,
        fields.default_price_rappen,
        fields.default_vendor_id,
        fields.article_no,
        fields.url,
        fields.reusable.unwrap_or(current.reusable),
        fields.hidden,
    )
    .execute(&mut *tx)
    .await?;
    let updated = reload(&mut tx, scope, id).await?;
    tx.commit().await?;
    Ok(Json(updated))
}

/// `DELETE /ammo/types/{id}`: only a product without boxes (also none in the trash); one that
/// is no longer bought is hidden instead.
#[utoipa::path(
    delete,
    path = "/ammo/types/{id}",
    operation_id = "delete_ammo_type",
    tag = "ammo",
    params(("id" = Uuid, Path, description = "Product ID")),
    responses(
        (status = 204, description = "Deleted"),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`in_use`: it has boxes or session lines; merge or hide it", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn delete(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    lock_type(&mut tx, scope, id).await?;
    let deleted = sqlx::query!(
        "DELETE FROM ammo_types WHERE id = $1 AND inventory_id = $2",
        id,
        scope.get(),
    )
    .execute(&mut *tx)
    .await;
    match deleted {
        Ok(_) => {}
        Err(sqlx::Error::Database(error)) if error.code().as_deref() == Some("23503") => {
            return Err(ApiError::Conflict("in_use"));
        }
        Err(error) => return Err(error.into()),
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Moves everything of product `from` to `into` and deletes `from`: its boxes (with their
/// purchases and movements, which hang on the boxes), the numbers it gave and the session lines
/// that name it. Refused with
/// the colliding numbers while a box of `from` has a number `into` gave. The values of `from`
/// fill gaps of `into`; the moved boxes and `into` get a new `version`. The caller holds the
/// inventory's lock; this takes both products' rows.
pub(crate) async fn merge_into(
    tx: &mut PgConnection,
    scope: InventoryId,
    from: Uuid,
    into: Uuid,
) -> Result<(), ApiError> {
    if db::ammo::lock_types(tx, scope, &[from, into]).await?.len() != 2 {
        return Err(ApiError::NotFound);
    }
    let taken: Vec<TakenNumber> = sqlx::query_as!(
        TakenNumber,
        r#"SELECT s.box_no AS "box_no!", t.id AS "box_id?"
           FROM ammo_boxes s
           JOIN ammo_box_numbers n ON n.ammo_type_id = $2 AND n.box_no = s.box_no
           LEFT JOIN ammo_boxes t ON t.ammo_type_id = $2 AND t.box_no = s.box_no
           WHERE s.ammo_type_id = $1 AND s.inventory_id = $3
           ORDER BY s.box_no"#,
        from,
        into,
        scope.get(),
    )
    .fetch_all(&mut *tx)
    .await?;
    if !taken.is_empty() {
        return Err(ApiError::BoxNumberTaken(taken));
    }
    // Each moved box records its number for `into` (the database does, see the migration).
    sqlx::query!(
        "UPDATE ammo_boxes SET ammo_type_id = $2, version = version + 1, updated_at = now()
         WHERE ammo_type_id = $1 AND inventory_id = $3",
        from,
        into,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    // Numbers `from` gave to boxes that are gone stay given in `into` as well.
    sqlx::query!(
        "INSERT INTO ammo_box_numbers (inventory_id, ammo_type_id, box_no)
         SELECT inventory_id, $2, box_no FROM ammo_box_numbers WHERE ammo_type_id = $1
         ON CONFLICT DO NOTHING",
        from,
        into,
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "UPDATE ammo_types t SET
                next_box_no = greatest(t.next_box_no, f.next_box_no),
                bullet_weight_gr = coalesce(t.bullet_weight_gr, f.bullet_weight_gr),
                bullet_kind = coalesce(t.bullet_kind, f.bullet_kind),
                default_rounds = coalesce(t.default_rounds, f.default_rounds),
                default_price_rappen = coalesce(t.default_price_rappen, f.default_price_rappen),
                default_vendor_id = coalesce(t.default_vendor_id, f.default_vendor_id),
                article_no = coalesce(t.article_no, f.article_no),
                url = coalesce(t.url, f.url),
                version = t.version + 1, updated_at = now()
         FROM ammo_types f
         WHERE t.id = $2 AND f.id = $1 AND t.inventory_id = $3",
        from,
        into,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    // Session lines of `from` name `into`; their open editors are stale.
    sqlx::query!(
        "UPDATE range_sessions SET version = version + 1 WHERE inventory_id = $2
         AND id IN (SELECT session_id FROM session_lines WHERE ammo_type_id = $1)",
        from,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "UPDATE session_lines SET ammo_type_id = $2 WHERE ammo_type_id = $1 AND inventory_id = $3",
        from,
        into,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "DELETE FROM ammo_types WHERE id = $1 AND inventory_id = $2",
        from,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// `POST /ammo/types/{id}/merge`: the same product spelled twice. `{id}` goes; its boxes, with
/// their numbers, purchases and movements, belong to `into_id` afterwards.
#[utoipa::path(
    post,
    path = "/ammo/types/{id}/merge",
    operation_id = "merge_ammo_type",
    tag = "ammo",
    params(("id" = Uuid, Path, description = "The product that goes")),
    request_body = MergeEntry,
    responses(
        (status = 200, description = "The product that stays", body = AmmoType),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: either product is not one of this inventory", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`box_number_taken`: boxes whose numbers the other product gave, in `taken` (renumber them first); `merge_mismatch`: another calibre", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`into_id`: `invalid` (the product itself)", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn merge(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<MergeEntry>,
) -> Result<Json<AmmoType>, ApiError> {
    let scope = inventory.id();
    let into = body.into_id;
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    let source = reload(&mut tx, scope, id).await?;
    let target = reload(&mut tx, scope, into).await?;
    if id == into {
        return Err(ApiError::field("into_id", "invalid"));
    }
    if source.calibre_id != target.calibre_id {
        return Err(ApiError::Conflict("merge_mismatch"));
    }
    merge_into(&mut tx, scope, id, into).await?;
    let merged = reload(&mut tx, scope, into).await?;
    tx.commit().await?;
    Ok(Json(merged))
}

/// The stock of one calibre (`concept/data-model.md` 7.4).
#[derive(Debug, Serialize, ToSchema)]
pub struct CalibreStock {
    pub calibre_id: Uuid,
    /// Rounds left in all boxes of all products of the calibre.
    pub rounds: i64,
    /// Boxes with rounds left.
    pub boxes: i64,
    pub open_boxes: i64,
    /// The cost of the rounds left, box by box (`calc::cost_of_rounds` from 0), of the boxes
    /// with a price.
    pub value_rappen: i64,
    /// Boxes with rounds left and without a price: not in the value.
    pub boxes_without_price: i64,
    /// The calibre's threshold, if set.
    pub low_stock_rounds: Option<i32>,
    /// Fewer rounds than the threshold.
    pub low: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AmmoStock {
    /// Calibres with stock or with a threshold, in the order of the list of calibres.
    pub calibres: Vec<CalibreStock>,
}

/// `GET /ammo/stock`: the stock per calibre. Per product it is part of `GET /ammo/types`, per
/// box of `GET /ammo/boxes`.
#[utoipa::path(
    get,
    path = "/ammo/stock",
    operation_id = "get_ammo_stock",
    tag = "ammo",
    responses(
        (status = 200, description = "Stock per calibre", body = AmmoStock),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn stock(
    State(state): State<AppState>,
    inventory: CurrentInventory,
) -> Result<Json<AmmoStock>, ApiError> {
    let mut tx = state.pool.begin().await?;
    let stock = stock_of(&mut tx, inventory.id()).await?;
    tx.commit().await?;
    Ok(Json(stock))
}

/// The stock per calibre of the inventory (also for the overview).
pub async fn stock_of(tx: &mut PgConnection, scope: InventoryId) -> Result<AmmoStock, ApiError> {
    let calibres = db::lists::calibres(&mut *tx, scope, None).await?;
    let boxes = db::ammo::stock_boxes(&mut *tx, scope).await?;
    let mut result = Vec::new();
    for calibre in calibres {
        let of: Vec<_> = boxes
            .iter()
            .filter(|b| b.calibre_id == calibre.id)
            .collect();
        if of.is_empty() && calibre.low_stock_rounds.is_none() {
            continue;
        }
        let rounds: i64 = of.iter().map(|b| i64::from(b.rounds_remaining)).sum();
        let mut values = Vec::new();
        for b in &of {
            if let Some(price) = b.price_rappen {
                values.push(
                    kalibri_calc::cost_of_rounds(
                        price,
                        i64::from(b.rounds_initial),
                        0,
                        i64::from(b.rounds_remaining),
                    )
                    .map_err(ApiError::internal)?,
                );
            }
        }
        let count = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
        result.push(CalibreStock {
            calibre_id: calibre.id,
            rounds,
            boxes: count(of.len()),
            open_boxes: count(
                of.iter()
                    .filter(|b| b.rounds_remaining < b.rounds_initial)
                    .count(),
            ),
            value_rappen: kalibri_calc::total(&values).map_err(ApiError::internal)?,
            boxes_without_price: count(of.len() - values.len()),
            low_stock_rounds: calibre.low_stock_rounds,
            low: calibre
                .low_stock_rounds
                .is_some_and(|threshold| rounds < i64::from(threshold)),
        });
    }
    Ok(AmmoStock { calibres: result })
}
