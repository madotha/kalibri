//! Ammunition (M1.8): products, boxes, purchases and the ledger, as the API shows them. Every
//! query takes the [`InventoryId`] of the session. Writes are in [`crate::api::ammo`].
//!
//! The database holds the two rules that must never drift (migration `…_ammunition.sql`):
//! a box's remaining rounds are its size plus the sum of its movements, kept by one function
//! before every write of a box and after every movement; and a number is given once per
//! product (`ammo_box_numbers`), `next_box_no` always past it. The code here reads; the one
//! path that books a movement is [`book`].

use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgExecutor};
use time::{Date, OffsetDateTime};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{access::InventoryId, db::items::iso_date};

/// Why rounds left a box or came back (`concept/data-model.md` 4.5). `session` comes with
/// sessions (M2.2), booked through [`book`] as well, with its session line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum MovementReason {
    /// Used before the app (a box bought used or partly empty, or from the import).
    Opening,
    /// A stock count; the only reason that may put rounds back.
    Adjustment,
    /// Given away or sold.
    Given,
    Defective,
    Lost,
}

/// `sealed` (nothing used), `open`, `empty`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum BoxState {
    Sealed,
    Open,
    Empty,
}

impl BoxState {
    #[must_use]
    pub fn of(initial: i32, remaining: i32) -> Self {
        if remaining == 0 {
            Self::Empty
        } else if remaining == initial {
            Self::Sealed
        } else {
            Self::Open
        }
    }
}

/// A product (Munitionssorte) with its stock: brand, calibre and description, the number its
/// next box gets, and the values that pre-fill the next purchase.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AmmoType {
    pub id: Uuid,
    /// A category of scope `ammo`.
    pub category_id: Uuid,
    pub calibre_id: Uuid,
    /// The brand.
    pub manufacturer_id: Uuid,
    /// The description, e.g. "Range & Training VM 124 gr".
    pub name: String,
    /// Tenths of a grain (124.0 gr is 1240).
    pub bullet_weight_tenths_gr: Option<i32>,
    /// FMJ, HP, slug, shot size.
    pub bullet_kind: Option<String>,
    /// The number the next box of this product gets.
    pub next_box_no: i32,
    pub default_rounds: Option<i32>,
    pub default_price_rappen: Option<i64>,
    pub default_vendor_id: Option<Uuid>,
    pub article_no: Option<String>,
    pub url: Option<String>,
    pub reusable: bool,
    /// No longer bought: hidden from the purchase picker.
    pub hidden: bool,
    /// Rounds in the boxes of this product.
    pub rounds: i64,
    /// Boxes with rounds left.
    pub boxes: i64,
    /// Of them, started ones.
    pub open_boxes: i64,
    pub version: i32,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// A product, or all of them (hidden ones too).
pub async fn types(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    id: Option<Uuid>,
) -> Result<Vec<AmmoType>, sqlx::Error> {
    sqlx::query_as!(
        AmmoType,
        r#"SELECT t.id, t.category_id, t.calibre_id, t.manufacturer_id, t.name,
                  (t.bullet_weight_gr * 10)::int4 AS "bullet_weight_tenths_gr?", t.bullet_kind,
                  t.next_box_no, t.default_rounds, t.default_price_rappen, t.default_vendor_id,
                  t.article_no, t.url, t.reusable, t.hidden,
                  coalesce(s.rounds, 0) AS "rounds!", coalesce(s.boxes, 0) AS "boxes!",
                  coalesce(s.open_boxes, 0) AS "open_boxes!",
                  t.version, t.created_at, t.updated_at
           FROM ammo_types t
           JOIN manufacturers m ON m.id = t.manufacturer_id
           JOIN calibres c ON c.id = t.calibre_id
           LEFT JOIN LATERAL (
               SELECT sum(b.rounds_remaining)::int8 AS rounds, count(*) AS boxes,
                      count(*) FILTER (WHERE b.rounds_remaining < b.rounds_initial) AS open_boxes
               FROM ammo_boxes b
               WHERE b.ammo_type_id = t.id AND b.deleted_at IS NULL AND b.rounds_remaining > 0
           ) s ON true
           WHERE t.inventory_id = $1 AND ($2::uuid IS NULL OR t.id = $2)
           ORDER BY c.name_key, m.name_key, t.name_key, t.id"#,
        scope.get(),
        id,
    )
    .fetch_all(executor)
    .await
}

pub async fn one_type(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    id: Uuid,
) -> Result<Option<AmmoType>, sqlx::Error> {
    Ok(types(executor, scope, Some(id)).await?.into_iter().next())
}

/// Holds every product row of the inventory (in the order of their IDs, like [`lock_types`])
/// until the transaction ends: an import gives numbers in many products at once.
pub async fn lock_all_types(tx: &mut PgConnection, scope: InventoryId) -> Result<(), sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT id FROM ammo_types WHERE inventory_id = $1 ORDER BY id FOR UPDATE",
        scope.get(),
    )
    .fetch_all(tx)
    .await?;
    Ok(())
}

/// Holds the products' rows (in the order of their IDs, so that two writers never wait for
/// each other in a circle) until the transaction ends: numbers are given one purchase after
/// the other. Returns the IDs found in the inventory.
pub async fn lock_types(
    tx: &mut PgConnection,
    scope: InventoryId,
    ids: &[Uuid],
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT id FROM ammo_types WHERE inventory_id = $1 AND id = ANY($2)
         ORDER BY id FOR UPDATE",
        scope.get(),
        ids,
    )
    .fetch_all(tx)
    .await
}

/// A box as lists and details show it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AmmoBox {
    pub id: Uuid,
    pub ammo_type_id: Uuid,
    /// The product's calibre, for the stock per calibre.
    pub calibre_id: Uuid,
    /// The inventory number, unique per product ("#64").
    pub box_no: i32,
    pub purchase_id: Uuid,
    #[serde(with = "iso_date")]
    #[schema(value_type = String, format = Date)]
    pub purchase_date: Date,
    pub vendor_id: Option<Uuid>,
    /// Stück.
    pub rounds_initial: i32,
    pub rounds_remaining: i32,
    /// Verschleiss: `rounds_initial - rounds_remaining`.
    pub rounds_used: i32,
    pub state: BoxState,
    /// `null`: unknown.
    pub price_rappen: Option<i64>,
    /// In thousandths of a franc, never stored (`calc::price_per_round`).
    pub price_per_round: Option<i64>,
    pub lot_no: Option<String>,
    pub article_no: Option<String>,
    pub url: Option<String>,
    pub note: Option<String>,
    #[serde(with = "iso_date::option")]
    #[schema(value_type = Option<String>, format = Date)]
    pub opened_on: Option<Date>,
    #[serde(with = "iso_date::option")]
    #[schema(value_type = Option<String>, format = Date)]
    pub emptied_on: Option<Date>,
    /// Only for a box in the trash: since when (it is gone for good 30 days later).
    #[serde(with = "time::serde::rfc3339::option")]
    pub deleted_at: Option<OffsetDateTime>,
    pub version: i32,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

struct BoxRow {
    id: Uuid,
    ammo_type_id: Uuid,
    calibre_id: Uuid,
    box_no: i32,
    purchase_id: Uuid,
    purchase_date: Date,
    vendor_id: Option<Uuid>,
    rounds_initial: i32,
    rounds_remaining: i32,
    price_rappen: Option<i64>,
    lot_no: Option<String>,
    article_no: Option<String>,
    url: Option<String>,
    note: Option<String>,
    opened_on: Option<Date>,
    emptied_on: Option<Date>,
    deleted_at: Option<OffsetDateTime>,
    version: i32,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl From<BoxRow> for AmmoBox {
    fn from(row: BoxRow) -> Self {
        let size = i64::from(row.rounds_initial);
        Self {
            price_per_round: row
                .price_rappen
                .and_then(|price| kalibri_calc::price_per_round(price, size).ok()),
            rounds_used: row.rounds_initial - row.rounds_remaining,
            state: BoxState::of(row.rounds_initial, row.rounds_remaining),
            id: row.id,
            ammo_type_id: row.ammo_type_id,
            calibre_id: row.calibre_id,
            box_no: row.box_no,
            purchase_id: row.purchase_id,
            purchase_date: row.purchase_date,
            vendor_id: row.vendor_id,
            rounds_initial: row.rounds_initial,
            rounds_remaining: row.rounds_remaining,
            price_rappen: row.price_rappen,
            lot_no: row.lot_no,
            article_no: row.article_no,
            url: row.url,
            note: row.note,
            opened_on: row.opened_on,
            emptied_on: row.emptied_on,
            deleted_at: row.deleted_at,
            version: row.version,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

/// Which boxes `GET /ammo/boxes` shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum StockFilter {
    /// Boxes with rounds left (default).
    #[default]
    Stock,
    Empty,
    All,
}

#[derive(Debug, Default, Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct BoxFilter {
    pub ammo_type_id: Option<Uuid>,
    pub calibre_id: Option<Uuid>,
    pub purchase_id: Option<Uuid>,
    /// `stock` if not named.
    pub state: Option<StockFilter>,
}

/// Live boxes (not in the trash), oldest first: per product (calibre, brand, description),
/// open boxes before sealed ones (a started box is finished first), then purchase date, then
/// number; empty boxes last.
pub async fn boxes(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    id: Option<Uuid>,
    filter: &BoxFilter,
) -> Result<Vec<AmmoBox>, sqlx::Error> {
    select_boxes(executor, scope, id, filter, false).await
}

/// The boxes in the trash (not older than 30 days), the last deleted first.
pub async fn trash_boxes(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
) -> Result<Vec<AmmoBox>, sqlx::Error> {
    let filter = BoxFilter {
        state: Some(StockFilter::All),
        ..BoxFilter::default()
    };
    select_boxes(executor, scope, None, &filter, true).await
}

async fn select_boxes(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    id: Option<Uuid>,
    filter: &BoxFilter,
    trash: bool,
) -> Result<Vec<AmmoBox>, sqlx::Error> {
    let state = match (id, filter.state.unwrap_or_default()) {
        (Some(_), _) | (None, StockFilter::All) => None,
        (None, StockFilter::Stock) => Some(true),
        (None, StockFilter::Empty) => Some(false),
    };
    let rows = sqlx::query_as!(
        BoxRow,
        r#"SELECT b.id, b.ammo_type_id, t.calibre_id, b.box_no, b.purchase_id,
                  p.date AS purchase_date, p.vendor_id, b.rounds_initial, b.rounds_remaining,
                  b.price_rappen, b.lot_no, b.article_no, b.url, b.note, b.opened_on,
                  b.emptied_on, b.deleted_at, b.version, b.created_at, b.updated_at
           FROM ammo_boxes b
           JOIN ammo_types t ON t.id = b.ammo_type_id
           JOIN manufacturers m ON m.id = t.manufacturer_id
           JOIN calibres c ON c.id = t.calibre_id
           JOIN purchases p ON p.id = b.purchase_id
           WHERE b.inventory_id = $1
             AND CASE WHEN $7 THEN b.deleted_at > now() - interval '30 days'
                      ELSE b.deleted_at IS NULL END
             AND ($2::uuid IS NULL OR b.id = $2)
             AND ($3::uuid IS NULL OR b.ammo_type_id = $3)
             AND ($4::uuid IS NULL OR t.calibre_id = $4)
             AND ($5::uuid IS NULL OR b.purchase_id = $5)
             AND ($6::bool IS NULL OR (b.rounds_remaining > 0) = $6)
           ORDER BY CASE WHEN $7 THEN b.deleted_at END DESC,
                    b.rounds_remaining = 0, c.name_key, m.name_key, t.name_key, t.id,
                    b.rounds_remaining = b.rounds_initial, p.date, b.box_no, b.id"#,
        scope.get(),
        id,
        filter.ammo_type_id,
        filter.calibre_id,
        filter.purchase_id,
        state,
        trash,
    )
    .fetch_all(executor)
    .await?;
    Ok(rows.into_iter().map(AmmoBox::from).collect())
}

/// One live box.
pub async fn one_box(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    id: Uuid,
) -> Result<Option<AmmoBox>, sqlx::Error> {
    Ok(boxes(executor, scope, Some(id), &BoxFilter::default())
        .await?
        .into_iter()
        .next())
}

/// One entry of a box's ledger.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Movement {
    pub id: Uuid,
    /// Signed: negative takes rounds out, positive puts them back.
    pub rounds: i32,
    pub reason: MovementReason,
    #[serde(with = "iso_date")]
    #[schema(value_type = String, format = Date)]
    pub date: Date,
    pub note: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// The ledger of a box, in the order it was booked.
pub async fn movements(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    box_id: Uuid,
) -> Result<Vec<Movement>, sqlx::Error> {
    sqlx::query_as!(
        Movement,
        r#"SELECT id, rounds, reason AS "reason: MovementReason", date, note, created_at
           FROM ammo_movements WHERE box_id = $1 AND inventory_id = $2
           ORDER BY date, created_at, id"#,
        box_id,
        scope.get(),
    )
    .fetch_all(executor)
    .await
}

/// A movement to book.
#[derive(Debug, Clone)]
pub struct Booking<'a> {
    pub box_id: Uuid,
    pub reason: MovementReason,
    pub rounds: i32,
    pub date: Date,
    pub note: Option<&'a str>,
    /// The import batch that books it (the `opening` movement of an imported box), so that
    /// undo knows its own movements from later ones.
    pub import_batch_id: Option<Uuid>,
}

/// Why a booking was refused.
#[derive(Debug)]
pub enum BookingError {
    /// No live box of the inventory.
    NotFound,
    /// The box would hold fewer than none or more than its size.
    OutOfBox,
    Database(sqlx::Error),
}

impl From<sqlx::Error> for BookingError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

/// The one path that books a movement (every reason, and sessions from M2.2): locks the box,
/// refuses what would leave it below 0 or above its size, and inserts the movement; the
/// database recomputes the box in the same statement and refuses the same as a last guard.
pub async fn book(
    tx: &mut PgConnection,
    scope: InventoryId,
    booking: &Booking<'_>,
) -> Result<(), BookingError> {
    let found = sqlx::query!(
        "SELECT rounds_initial, rounds_remaining FROM ammo_boxes
         WHERE id = $1 AND inventory_id = $2 AND deleted_at IS NULL FOR UPDATE",
        booking.box_id,
        scope.get(),
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(BookingError::NotFound)?;
    let after = i64::from(found.rounds_remaining) + i64::from(booking.rounds);
    if !(0..=i64::from(found.rounds_initial)).contains(&after) {
        return Err(BookingError::OutOfBox);
    }
    let inserted = sqlx::query!(
        "INSERT INTO ammo_movements (inventory_id, box_id, rounds, reason, date, note,
                                     import_batch_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
        scope.get(),
        booking.box_id,
        booking.rounds,
        booking.reason as MovementReason,
        booking.date,
        booking.note,
        booking.import_batch_id,
    )
    .execute(&mut *tx)
    .await;
    match inserted {
        Ok(_) => Ok(()),
        Err(sqlx::Error::Database(error))
            if error.constraint() == Some("ammo_boxes_remaining_in_box") =>
        {
            Err(BookingError::OutOfBox)
        }
        Err(error) => Err(error.into()),
    }
}

/// A purchase as its result screen shows it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Purchase {
    pub id: Uuid,
    #[serde(with = "iso_date")]
    #[schema(value_type = String, format = Date)]
    pub date: Date,
    pub vendor_id: Option<Uuid>,
    pub shipping_rappen: Option<i64>,
    pub note: Option<String>,
    pub version: i32,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

pub async fn purchase(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    id: Uuid,
) -> Result<Option<Purchase>, sqlx::Error> {
    sqlx::query_as!(
        Purchase,
        "SELECT id, date, vendor_id, shipping_rappen, note, version, created_at
         FROM purchases WHERE id = $1 AND inventory_id = $2",
        id,
        scope.get(),
    )
    .fetch_optional(executor)
    .await
}

/// A box of the stock, for the totals per calibre.
pub struct StockBox {
    pub calibre_id: Uuid,
    pub rounds_initial: i32,
    pub rounds_remaining: i32,
    pub price_rappen: Option<i64>,
}

/// Live boxes with rounds left.
pub async fn stock_boxes(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
) -> Result<Vec<StockBox>, sqlx::Error> {
    sqlx::query_as!(
        StockBox,
        "SELECT t.calibre_id, b.rounds_initial, b.rounds_remaining, b.price_rappen
         FROM ammo_boxes b JOIN ammo_types t ON t.id = b.ammo_type_id
         WHERE b.inventory_id = $1 AND b.deleted_at IS NULL AND b.rounds_remaining > 0",
        scope.get(),
    )
    .fetch_all(executor)
    .await
}

/// Deletes for good the boxes that have been in the trash for more than 30 days (with their
/// movements), and the purchases left without a box or an item. There is no job runner yet:
/// it runs whenever a box goes to the trash. The numbers stay given.
pub async fn purge_trash(tx: &mut PgConnection, scope: InventoryId) -> Result<(), sqlx::Error> {
    let purchases = sqlx::query_scalar!(
        "DELETE FROM ammo_boxes
         WHERE inventory_id = $1 AND deleted_at <= now() - interval '30 days'
         RETURNING purchase_id",
        scope.get(),
    )
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query!(
        "DELETE FROM purchases p
         WHERE p.inventory_id = $1 AND p.id = ANY($2)
           AND NOT EXISTS (SELECT 1 FROM ammo_boxes b WHERE b.purchase_id = p.id)
           AND NOT EXISTS (SELECT 1 FROM items i WHERE i.purchase_id = p.id)",
        scope.get(),
        &purchases,
    )
    .execute(&mut *tx)
    .await?;
    Ok(())
}
