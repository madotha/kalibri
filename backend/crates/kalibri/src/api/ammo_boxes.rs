//! `/ammo/purchases`, `/ammo/boxes` and the stock count (M1.8, `concept/flows.md` 2 and 5.5):
//! a purchase of N boxes per product with consecutive numbers, the boxes oldest first, a box
//! with its ledger, changing a box (its number too), booking rounds out, and the trash.
//!
//! - Every handler takes [`CurrentInventory`]; another inventory's box, purchase or product,
//!   or a list entry of another inventory in the body, answers `404` like an unknown one.
//! - Numbers: a purchase holds the rows of its products (`FOR UPDATE`, in the order of their
//!   IDs) and gives each line the next numbers of its product, one after the other; a second
//!   purchase of the same product waits and continues after them. The database records each
//!   number given and refuses one given before (also after its box was deleted for good).
//! - Stock: every movement goes through [`db::ammo::book`], which refuses what would leave a
//!   box below 0 or above its size; the database keeps `rounds_remaining` from the ledger.
//! - Other writes hold the inventory's row ([`db::lists::locked`]) as items do.

use axum::{Json, extract::State, http::StatusCode};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use time::Date;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::{CurrentInventory, InventoryId},
    api::{
        ammo::{ARTICLE_NO_MAX, BOX_ROUNDS_MAX, one, version_matches},
        extract::{ApiJson, ApiPath, ApiQuery},
        items::Check,
        mounts::today,
    },
    db::{
        self,
        ammo::{AmmoBox, BookingError, BoxFilter, Movement, MovementReason, Purchase, StockFilter},
        items::iso_date,
    },
    error::{ApiError, ProblemDoc, TakenNumber},
    web::AppState,
};

/// Most lines (products) in one purchase.
pub const LINES_MAX: usize = 20;
/// Most boxes in one purchase.
pub const BOXES_MAX: i32 = 1000;
pub const LOT_NO_MAX: usize = 100;
pub const NOTE_MAX: usize = 1000;
pub const MOVEMENT_NOTE_MAX: usize = 500;
/// Highest box number.
pub const BOX_NO_MAX: i32 = 999_999;

/// The price of a line, in one of three forms; the box prices follow from it
/// (`concept/data-model.md` 7.1). Left out or `null`: unknown.
#[derive(Debug, Clone, Copy, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum LinePrice {
    /// Rappen per box.
    PerBox(i64),
    /// Thousandths of a franc per round; each box costs that times its rounds, rounded to
    /// Rappen.
    PerRound(i64),
    /// Rappen for all boxes of the line, split over them by largest remainder in the order of
    /// their numbers (the earlier ones get the Rappen left over).
    Total(i64),
}

/// One product of a purchase: N identical boxes.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PurchaseLine {
    pub ammo_type_id: Uuid,
    /// How many boxes, 1 to 1000.
    pub boxes: i32,
    /// Rounds in a full box.
    pub rounds_per_box: i32,
    pub price: Option<LinePrice>,
    pub lot_no: Option<String>,
    /// The product's if not named.
    pub article_no: Option<String>,
    /// The product's if not named.
    pub url: Option<String>,
    pub note: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PurchaseInput {
    /// Today if not named.
    #[serde(default, with = "iso_date::option")]
    #[schema(value_type = Option<String>, format = Date)]
    pub date: Option<Date>,
    pub vendor_id: Option<Uuid>,
    pub shipping_rappen: Option<i64>,
    pub note: Option<String>,
    /// 1 to 20; the boxes are numbered line by line.
    pub lines: Vec<PurchaseLine>,
}

/// A purchase with its boxes: the result screen, which shows the numbers to write on them.
#[derive(Debug, Serialize, ToSchema)]
pub struct PurchaseDetail {
    pub purchase: Purchase,
    /// Its boxes by product and number, also empty ones.
    pub boxes: Vec<AmmoBox>,
    /// Sum of the box prices that are known.
    pub boxes_rappen: i64,
    pub boxes_without_price: i64,
}

/// A box with its ledger.
#[derive(Debug, Serialize, ToSchema)]
pub struct BoxDetail {
    #[serde(rename = "box")]
    pub ammo_box: AmmoBox,
    /// In the order of their dates.
    pub movements: Vec<Movement>,
}

/// The whole box as it can be changed, with the `version` that was read.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct BoxInput {
    /// The number written on the box: one the product never gave, or the box's own.
    pub box_no: i32,
    /// Rounds in the full box; not fewer than are used.
    pub rounds_initial: i32,
    pub price_rappen: Option<i64>,
    pub lot_no: Option<String>,
    pub article_no: Option<String>,
    pub url: Option<String>,
    pub note: Option<String>,
    pub version: i32,
}

/// Rounds out of a box (or, for a stock count, back in).
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct MovementInput {
    pub reason: MovementReason,
    /// Signed: negative takes rounds out; only `adjustment` may be positive. Never 0.
    pub rounds: i32,
    /// Today if not named.
    #[serde(default, with = "iso_date::option")]
    #[schema(value_type = Option<String>, format = Date)]
    pub date: Option<Date>,
    pub note: Option<String>,
}

/// One box of a stock count: what the page showed and what is really in it.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CountedBox {
    pub box_id: Uuid,
    /// `rounds_remaining` as the page showed it.
    pub rounds_before: i32,
    pub counted: i32,
}

/// A stock count (Inventur) of one product: one `adjustment` per box that differs.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct StockCountInput {
    /// Today if not named.
    #[serde(default, with = "iso_date::option")]
    #[schema(value_type = Option<String>, format = Date)]
    pub date: Option<Date>,
    pub note: Option<String>,
    pub boxes: Vec<CountedBox>,
}

fn count(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// The box prices of a line, in the order of their numbers.
fn line_prices(
    check: &mut Check,
    field: &str,
    price: Option<LinePrice>,
    boxes: i32,
    size: i32,
) -> Vec<Option<i64>> {
    let n = usize::try_from(boxes).unwrap_or(0);
    let prices = match price {
        None => return vec![None; n],
        Some(LinePrice::PerBox(rappen)) => {
            check.amount(field, Some(rappen));
            Ok(vec![rappen; n])
        }
        Some(LinePrice::PerRound(per_round)) => {
            kalibri_calc::box_price(per_round, i64::from(size)).map(|price| vec![price; n])
        }
        Some(LinePrice::Total(total)) => kalibri_calc::split(total, &vec![1; n]),
    };
    if let Ok(prices) = prices {
        prices.into_iter().map(Some).collect()
    } else {
        check.reject(field, "invalid");
        vec![None; n]
    }
}

/// A checked [`PurchaseLine`].
struct Line {
    ammo_type_id: Uuid,
    boxes: i32,
    rounds_per_box: i32,
    prices: Vec<Option<i64>>,
    lot_no: Option<String>,
    article_no: Option<String>,
    url: Option<String>,
    note: Option<String>,
}

fn checked_lines(check: &mut Check, lines: Vec<PurchaseLine>) -> Vec<Line> {
    if lines.is_empty() {
        check.reject("lines", "required");
    } else if lines.len() > LINES_MAX {
        check.reject("lines", "too_long");
    }
    let mut total = 0;
    let mut checked = Vec::new();
    for (index, line) in lines.into_iter().enumerate() {
        let at = |field: &str| format!("lines[{index}].{field}");
        if !(1..=BOXES_MAX).contains(&line.boxes) {
            check.reject(&at("boxes"), "invalid");
        }
        total += line.boxes.clamp(0, BOXES_MAX);
        let size_ok = (1..=BOX_ROUNDS_MAX).contains(&line.rounds_per_box);
        if !size_ok {
            check.reject(&at("rounds_per_box"), "invalid");
        }
        let prices = if size_ok {
            line_prices(
                check,
                &at("price"),
                line.price,
                line.boxes.clamp(0, BOXES_MAX),
                line.rounds_per_box,
            )
        } else {
            Vec::new()
        };
        checked.push(Line {
            ammo_type_id: line.ammo_type_id,
            boxes: line.boxes,
            rounds_per_box: line.rounds_per_box,
            prices,
            lot_no: check.text(&at("lot_no"), line.lot_no.as_deref(), LOT_NO_MAX, false),
            article_no: check.text(
                &at("article_no"),
                line.article_no.as_deref(),
                ARTICLE_NO_MAX,
                false,
            ),
            url: check.url(&at("url"), line.url.as_deref()),
            note: check.text(&at("note"), line.note.as_deref(), NOTE_MAX, true),
        });
    }
    if total > BOXES_MAX {
        check.reject("lines", "too_many_boxes");
    }
    checked
}

async fn purchase_detail(
    tx: &mut PgConnection,
    scope: InventoryId,
    id: Uuid,
) -> Result<PurchaseDetail, ApiError> {
    let purchase = db::ammo::purchase(&mut *tx, scope, id)
        .await?
        .ok_or(ApiError::NotFound)?;
    let filter = BoxFilter {
        purchase_id: Some(id),
        state: Some(StockFilter::All),
        ..BoxFilter::default()
    };
    let boxes = db::ammo::boxes(&mut *tx, scope, None, &filter).await?;
    let prices: Vec<i64> = boxes.iter().filter_map(|b| b.price_rappen).collect();
    Ok(PurchaseDetail {
        boxes_rappen: kalibri_calc::total(&prices).map_err(ApiError::internal)?,
        boxes_without_price: count(boxes.len() - prices.len()),
        purchase,
        boxes,
    })
}

/// `POST /ammo/purchases`: N boxes per product in one transaction, each line with the next
/// numbers of its product ("#65 bis #74"). The product's values for the next purchase take
/// those of this one.
#[utoipa::path(
    post,
    path = "/ammo/purchases",
    operation_id = "create_purchase",
    tag = "ammo",
    request_body = PurchaseInput,
    responses(
        (status = 201, description = "The purchase with its boxes and their numbers", body = PurchaseDetail),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: a product or vendor that is not one of this inventory", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`lines`: `required`, `too_long` (more than 20), `too_many_boxes` (more than 1000); `lines[i].boxes`, `lines[i].rounds_per_box`, `lines[i].price` (outside the bounds of the calculation), `lines[i].url`, `shipping_rappen`: `invalid`; any text: `too_long`, `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn create_purchase(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiJson(input): ApiJson<PurchaseInput>,
) -> Result<(StatusCode, Json<PurchaseDetail>), ApiError> {
    let mut check = Check::default();
    let shipping = check.amount("shipping_rappen", input.shipping_rappen);
    let note = check.text("note", input.note.as_deref(), NOTE_MAX, true);
    let lines = checked_lines(&mut check, input.lines);
    check.done()?;
    let scope = inventory.id();
    let mut products: Vec<Uuid> = lines.iter().map(|l| l.ammo_type_id).collect();
    products.sort_unstable();
    products.dedup();
    let mut tx = state.pool.begin().await?;
    // Numbers are given one purchase after the other, per product.
    if db::ammo::lock_types(&mut tx, scope, &products).await?.len() != products.len() {
        return Err(ApiError::NotFound);
    }
    if let Some(id) = input.vendor_id {
        one(db::lists::vendors(&mut *tx, scope, Some(id)).await?)?;
    }
    let id = sqlx::query_scalar!(
        "INSERT INTO purchases (inventory_id, date, vendor_id, shipping_rappen, note)
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
        scope.get(),
        input.date.unwrap_or_else(today),
        input.vendor_id,
        shipping,
        note,
    )
    .fetch_one(&mut *tx)
    .await?;
    for line in &lines {
        // One statement: its rows see the product's next_box_no as it was before it, so the
        // boxes get next_box_no … next_box_no + N − 1; the database records each number and
        // moves next_box_no past it.
        sqlx::query!(
            "INSERT INTO ammo_boxes (inventory_id, ammo_type_id, box_no, purchase_id,
                                     rounds_initial, price_rappen, lot_no, article_no, url, note)
             SELECT $1, t.id, t.next_box_no + g.k - 1, $3, $4, ($5::int8[])[g.k], $6,
                    coalesce($7, t.article_no), coalesce($8, t.url), $9
             FROM ammo_types t, generate_series(1, $10::int4) AS g(k)
             WHERE t.id = $2 AND t.inventory_id = $1
             ORDER BY g.k",
            scope.get(),
            line.ammo_type_id,
            id,
            line.rounds_per_box,
            &line.prices as &[Option<i64>],
            line.lot_no,
            line.article_no,
            line.url,
            line.note,
            line.boxes,
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query!(
            "UPDATE ammo_types SET default_rounds = $3,
                    default_price_rappen = coalesce($4, default_price_rappen),
                    default_vendor_id = coalesce($5, default_vendor_id),
                    article_no = coalesce($6, article_no), url = coalesce($7, url),
                    version = version + 1, updated_at = now()
             WHERE id = $1 AND inventory_id = $2",
            line.ammo_type_id,
            scope.get(),
            line.rounds_per_box,
            line.prices.first().copied().flatten(),
            input.vendor_id,
            line.article_no,
            line.url,
        )
        .execute(&mut *tx)
        .await?;
    }
    let detail = purchase_detail(&mut tx, scope, id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(detail)))
}

#[utoipa::path(
    get,
    path = "/ammo/purchases/{id}",
    operation_id = "get_purchase",
    tag = "ammo",
    params(("id" = Uuid, Path, description = "Purchase ID")),
    responses(
        (status = 200, description = "The purchase with its boxes (not those in the trash)", body = PurchaseDetail),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn get_purchase(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<PurchaseDetail>, ApiError> {
    let mut tx = state.pool.begin().await?;
    let detail = purchase_detail(&mut tx, inventory.id(), id).await?;
    tx.commit().await?;
    Ok(Json(detail))
}

/// `GET /ammo/boxes`: the boxes, oldest first.
#[utoipa::path(
    get,
    path = "/ammo/boxes",
    operation_id = "list_ammo_boxes",
    tag = "ammo",
    params(BoxFilter),
    responses(
        (status = 200, description = "Boxes per product (calibre, brand, description), open ones before sealed ones, then by purchase date and number; empty ones last", body = Vec<AmmoBox>),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`query`: `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn list_boxes(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiQuery(filter): ApiQuery<BoxFilter>,
) -> Result<Json<Vec<AmmoBox>>, ApiError> {
    Ok(Json(
        db::ammo::boxes(&state.pool, inventory.id(), None, &filter).await?,
    ))
}

async fn box_detail(
    tx: &mut PgConnection,
    scope: InventoryId,
    id: Uuid,
) -> Result<BoxDetail, ApiError> {
    let ammo_box = db::ammo::one_box(&mut *tx, scope, id)
        .await?
        .ok_or(ApiError::NotFound)?;
    let movements = db::ammo::movements(&mut *tx, scope, id).await?;
    Ok(BoxDetail {
        ammo_box,
        movements,
    })
}

#[utoipa::path(
    get,
    path = "/ammo/boxes/{id}",
    operation_id = "get_ammo_box",
    tag = "ammo",
    params(("id" = Uuid, Path, description = "Box ID")),
    responses(
        (status = 200, description = "The box with its movements", body = BoxDetail),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found` (also in the trash)", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn get_box(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<BoxDetail>, ApiError> {
    let mut tx = state.pool.begin().await?;
    let detail = box_detail(&mut tx, inventory.id(), id).await?;
    tx.commit().await?;
    Ok(Json(detail))
}

/// The number is free in the product: never given, or given to this box.
async fn number_free(
    tx: &mut PgConnection,
    ammo_type_id: Uuid,
    box_no: i32,
) -> Result<(), ApiError> {
    let taken = sqlx::query_as!(
        TakenNumber,
        r#"SELECT n.box_no, b.id AS "box_id?" FROM ammo_box_numbers n
           LEFT JOIN ammo_boxes b ON b.ammo_type_id = n.ammo_type_id AND b.box_no = n.box_no
           WHERE n.ammo_type_id = $1 AND n.box_no = $2"#,
        ammo_type_id,
        box_no,
    )
    .fetch_all(&mut *tx)
    .await?;
    if taken.is_empty() {
        Ok(())
    } else {
        Err(ApiError::BoxNumberTaken(taken))
    }
}

/// `PUT /ammo/boxes/{id}`: changes the box: its number (one the product never gave; a number
/// at or past the product's next one moves that past it), its size, price and texts. The
/// remaining rounds follow from the ledger.
#[utoipa::path(
    put,
    path = "/ammo/boxes/{id}",
    operation_id = "update_ammo_box",
    tag = "ammo",
    params(("id" = Uuid, Path, description = "Box ID")),
    request_body = BoxInput,
    responses(
        (status = 200, description = "The box with its movements", body = BoxDetail),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`box_number_taken`: the product gave the number before, with the box that has it in `taken`; `version_conflict`, with the box as it is", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`box_no`, `price_rappen`, `url`: `invalid`; `rounds_initial`: `invalid` (fewer than are used, or outside 1 to 1 000 000); any text: `too_long`, `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn update_box(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<BoxInput>,
) -> Result<Json<BoxDetail>, ApiError> {
    let mut check = Check::default();
    if !(1..=BOX_NO_MAX).contains(&input.box_no) {
        check.reject("box_no", "invalid");
    }
    if !(1..=BOX_ROUNDS_MAX).contains(&input.rounds_initial) {
        check.reject("rounds_initial", "invalid");
    }
    let price = check.amount("price_rappen", input.price_rappen);
    let lot_no = check.text("lot_no", input.lot_no.as_deref(), LOT_NO_MAX, false);
    let article_no = check.text(
        "article_no",
        input.article_no.as_deref(),
        ARTICLE_NO_MAX,
        false,
    );
    let url = check.url("url", input.url.as_deref());
    let note = check.text("note", input.note.as_deref(), NOTE_MAX, true);
    check.done()?;
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    let current = box_detail(&mut tx, scope, id).await?;
    let ammo_box = &current.ammo_box;
    // A purchase of the product waits until the number is checked and given.
    db::ammo::lock_types(&mut tx, scope, &[ammo_box.ammo_type_id]).await?;
    version_matches(&current, ammo_box.version, input.version)?;
    if input.box_no != ammo_box.box_no {
        number_free(&mut tx, ammo_box.ammo_type_id, input.box_no).await?;
    }
    if input.rounds_initial < ammo_box.rounds_used {
        return Err(ApiError::field("rounds_initial", "invalid"));
    }
    sqlx::query!(
        "UPDATE ammo_boxes SET box_no = $3, rounds_initial = $4, price_rappen = $5, lot_no = $6,
                article_no = $7, url = $8, note = $9, version = version + 1, updated_at = now()
         WHERE id = $1 AND inventory_id = $2",
        id,
        scope.get(),
        input.box_no,
        input.rounds_initial,
        price,
        lot_no,
        article_no,
        url,
        note,
    )
    .execute(&mut *tx)
    .await?;
    let detail = box_detail(&mut tx, scope, id).await?;
    tx.commit().await?;
    Ok(Json(detail))
}

/// `DELETE /ammo/boxes/{id}`: to the trash (for mistakes; rounds that left are booked out).
/// Restorable for 30 days, then deleted for good with its movements; its number stays given.
/// A box that sessions took rounds from stays: it is emptied or corrected instead.
#[utoipa::path(
    delete,
    path = "/ammo/boxes/{id}",
    operation_id = "trash_ammo_box",
    tag = "ammo",
    params(("id" = Uuid, Path, description = "Box ID")),
    responses(
        (status = 204, description = "In the trash"),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found` (also when it is in the trash already)", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`used_in_sessions`: a session took rounds from it; book a correction instead", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn trash_box(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    let in_sessions = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM ammo_movements WHERE box_id = $1 AND inventory_id = $2
           AND session_line_id IS NOT NULL) AS "used!""#,
        id,
        scope.get(),
    )
    .fetch_one(&mut *tx)
    .await?;
    if in_sessions {
        return Err(ApiError::Conflict("used_in_sessions"));
    }
    let done = sqlx::query!(
        "UPDATE ammo_boxes SET deleted_at = now(), version = version + 1, updated_at = now()
         WHERE id = $1 AND inventory_id = $2 AND deleted_at IS NULL",
        id,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    if done.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    db::ammo::purge_trash(&mut tx, scope).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /ammo/boxes/{id}/restore`: back from the trash, with its number and movements.
#[utoipa::path(
    post,
    path = "/ammo/boxes/{id}/restore",
    operation_id = "restore_ammo_box",
    tag = "ammo",
    params(("id" = Uuid, Path, description = "Box ID")),
    responses(
        (status = 200, description = "The box with its movements", body = BoxDetail),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: not in the trash (or longer than 30 days)", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn restore_box(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<BoxDetail>, ApiError> {
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    let done = sqlx::query!(
        "UPDATE ammo_boxes SET deleted_at = NULL, version = version + 1, updated_at = now()
         WHERE id = $1 AND inventory_id = $2 AND deleted_at > now() - interval '30 days'",
        id,
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    if done.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    let detail = box_detail(&mut tx, scope, id).await?;
    tx.commit().await?;
    Ok(Json(detail))
}

fn booking_error(error: BookingError, field: &str) -> ApiError {
    match error {
        BookingError::NotFound => ApiError::NotFound,
        BookingError::OutOfBox => ApiError::field(field, "out_of_box"),
        BookingError::Database(error) => error.into(),
    }
}

/// `POST /ammo/boxes/{id}/movements`: books rounds out of the box (`opening`, `given`,
/// `defective`, `lost`) or corrects it (`adjustment`). Movements are never changed; a mistake
/// is corrected by another one.
#[utoipa::path(
    post,
    path = "/ammo/boxes/{id}/movements",
    operation_id = "book_ammo_movement",
    tag = "ammo",
    params(("id" = Uuid, Path, description = "Box ID")),
    request_body = MovementInput,
    responses(
        (status = 201, description = "The box with its movements", body = BoxDetail),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found` (also in the trash)", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`reason`: `invalid` (`session`: only a session books those); `rounds`: `invalid` (0, too large, or positive for another reason than `adjustment`), `out_of_box` (the box would hold fewer than none or more than its size); `note`: `too_long`, `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn book(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<MovementInput>,
) -> Result<(StatusCode, Json<BoxDetail>), ApiError> {
    let mut check = Check::default();
    if input.reason == MovementReason::Session {
        check.reject("reason", "invalid");
    }
    let out = input.reason != MovementReason::Adjustment;
    if input.rounds == 0 || input.rounds.abs() > BOX_ROUNDS_MAX || (out && input.rounds > 0) {
        check.reject("rounds", "invalid");
    }
    let note = check.text("note", input.note.as_deref(), MOVEMENT_NOTE_MAX, false);
    check.done()?;
    let scope = inventory.id();
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    let booking = db::ammo::Booking {
        box_id: id,
        reason: input.reason,
        rounds: input.rounds,
        date: input.date.unwrap_or_else(today),
        note: note.as_deref(),
        import_batch_id: None,
        session_line_id: None,
    };
    db::ammo::book(&mut tx, scope, &booking)
        .await
        .map_err(|e| booking_error(e, "rounds"))?;
    let detail = box_detail(&mut tx, scope, id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(detail)))
}

/// `POST /ammo/types/{id}/stock-count`: the stock count of a product (Inventur). Every box
/// named whose count differs from what the page showed gets one `adjustment`, all in one
/// transaction; refused as a whole when a box changed since the page showed it.
#[utoipa::path(
    post,
    path = "/ammo/types/{id}/stock-count",
    operation_id = "count_ammo_stock",
    tag = "ammo",
    params(("id" = Uuid, Path, description = "Product ID")),
    request_body = StockCountInput,
    responses(
        (status = 200, description = "The boxes named, as they are now", body = Vec<AmmoBox>),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 404, description = "`not_found`: the product, or a box that is not one of its live boxes", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`stock_changed`: a box holds another count than `rounds_before` by now; nothing was booked", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`boxes`: `required`, `invalid` (a box twice); `boxes[i].counted`: `out_of_box` (below 0 or above its size); `note`: `too_long`, `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn stock_count(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(input): ApiJson<StockCountInput>,
) -> Result<Json<Vec<AmmoBox>>, ApiError> {
    let mut check = Check::default();
    let note = check.text("note", input.note.as_deref(), MOVEMENT_NOTE_MAX, false);
    let mut seen = Vec::new();
    for counted in &input.boxes {
        if seen.contains(&counted.box_id) {
            check.reject("boxes", "invalid");
        }
        seen.push(counted.box_id);
    }
    if input.boxes.is_empty() {
        check.reject("boxes", "required");
    }
    check.done()?;
    let scope = inventory.id();
    let date = input.date.unwrap_or_else(today);
    let mut tx = db::lists::locked(&state.pool, scope).await?;
    db::ammo::one_type(&mut *tx, scope, id)
        .await?
        .ok_or(ApiError::NotFound)?;
    let mut result = Vec::new();
    for (index, counted) in input.boxes.iter().enumerate() {
        let ammo_box = db::ammo::one_box(&mut *tx, scope, counted.box_id)
            .await?
            .filter(|b| b.ammo_type_id == id)
            .ok_or(ApiError::NotFound)?;
        if ammo_box.rounds_remaining != counted.rounds_before {
            return Err(ApiError::Conflict("stock_changed"));
        }
        let field = format!("boxes[{index}].counted");
        if !(0..=ammo_box.rounds_initial).contains(&counted.counted) {
            return Err(ApiError::field(&field, "out_of_box"));
        }
        let rounds = counted.counted - counted.rounds_before;
        if rounds != 0 {
            let booking = db::ammo::Booking {
                box_id: counted.box_id,
                reason: MovementReason::Adjustment,
                rounds,
                date,
                note: note.as_deref(),
                import_batch_id: None,
                session_line_id: None,
            };
            db::ammo::book(&mut tx, scope, &booking)
                .await
                .map_err(|e| booking_error(e, &field))?;
        }
        result.push(counted.box_id);
    }
    let mut boxes = Vec::new();
    for box_id in result {
        boxes.push(
            db::ammo::one_box(&mut *tx, scope, box_id)
                .await?
                .ok_or(ApiError::NotFound)?,
        );
    }
    tx.commit().await?;
    Ok(Json(boxes))
}
