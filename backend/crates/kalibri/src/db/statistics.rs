//! What the statistics are counted from (M4.1, `concept/data-model.md` 7.6): the live sessions of a period with
//! their shots, the session movements of those sessions (their cost comes from
//! [`db::range_sessions::movement_costs`], the one cost rule), the shots per calibre and month, the rounds of the
//! own products consumed per calibre, and the boxes with a price per purchase. Every query takes the
//! [`InventoryId`] of the session; sessions and boxes in the trash count for nothing.
//!
//! [`db::range_sessions::movement_costs`]: crate::db::range_sessions::movement_costs

use sqlx::PgExecutor;
use time::Date;
use uuid::Uuid;

use crate::access::InventoryId;

/// A live session of the period, its lines added up.
pub struct SessionRow {
    pub id: Uuid,
    pub date: Date,
    pub place_id: Option<Uuid>,
    pub facility_id: Option<Uuid>,
    /// Shots of all lines.
    pub shots: i64,
    /// Shots of the lines that book stock (a product of the stock, not imported history).
    pub stock_shots: i64,
    pub defective: i64,
    pub unallocated: i64,
}

/// The live sessions dated `from` to `until` (both included), newest first.
pub async fn sessions(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    from: Date,
    until: Date,
) -> Result<Vec<SessionRow>, sqlx::Error> {
    sqlx::query_as!(
        SessionRow,
        r#"SELECT s.id, s.date, s.place_id, s.facility_id,
                  coalesce(sum(l.shots), 0)::int8 AS "shots!",
                  coalesce(sum(l.shots) FILTER (WHERE l.books_stock), 0)::int8 AS "stock_shots!",
                  coalesce(sum(l.defective), 0)::int8 AS "defective!",
                  coalesce(sum(l.unallocated), 0)::int8 AS "unallocated!"
           FROM range_sessions s
           LEFT JOIN session_lines l ON l.session_id = s.id AND l.inventory_id = $1
           WHERE s.inventory_id = $1 AND s.deleted_at IS NULL AND s.date BETWEEN $2 AND $3
           GROUP BY s.id
           ORDER BY s.date DESC, s.created_at DESC, s.id DESC"#,
        scope.get(),
        from,
        until,
    )
    .fetch_all(executor)
    .await
}

/// A `session` movement of a live session of the period.
pub struct SessionMovement {
    pub id: Uuid,
    pub box_id: Uuid,
    pub session_id: Uuid,
}

/// The movements of the live sessions dated `from` to `until`.
pub async fn session_movements(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    from: Date,
    until: Date,
) -> Result<Vec<SessionMovement>, sqlx::Error> {
    sqlx::query_as!(
        SessionMovement,
        "SELECT m.id, m.box_id, l.session_id
         FROM ammo_movements m
         JOIN session_lines l ON l.id = m.session_line_id
         JOIN range_sessions s ON s.id = l.session_id
         WHERE m.inventory_id = $1 AND l.inventory_id = $1 AND s.inventory_id = $1
           AND s.deleted_at IS NULL AND s.date BETWEEN $2 AND $3
         ORDER BY m.id",
        scope.get(),
        from,
        until,
    )
    .fetch_all(executor)
    .await
}

/// Shots of one calibre in one month.
pub struct CalibreMonth {
    /// The first day of the month.
    pub month: Date,
    /// The product's calibre, or that named for foreign ammunition; `None`: foreign ammunition
    /// without a calibre.
    pub calibre_id: Option<Uuid>,
    pub shots: i64,
}

/// The shots of the live sessions dated `from` to `until` per month and calibre, all lines
/// (foreign ammunition and imported history too); months and calibres without shots are left
/// out.
pub async fn shots_by_calibre(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    from: Date,
    until: Date,
) -> Result<Vec<CalibreMonth>, sqlx::Error> {
    sqlx::query_as!(
        CalibreMonth,
        r#"SELECT date_trunc('month', s.date)::date AS "month!",
                  coalesce(t.calibre_id, l.foreign_calibre_id) AS calibre_id,
                  sum(l.shots)::int8 AS "shots!"
           FROM session_lines l
           JOIN range_sessions s ON s.id = l.session_id
           LEFT JOIN ammo_types t ON t.id = l.ammo_type_id AND t.inventory_id = $1
           WHERE l.inventory_id = $1 AND s.inventory_id = $1 AND s.deleted_at IS NULL
             AND s.date BETWEEN $2 AND $3 AND l.shots > 0
           GROUP BY 1, 2
           ORDER BY 1, 2"#,
        scope.get(),
        from,
        until,
    )
    .fetch_all(executor)
    .await
}

/// Rounds of the own products of one calibre that the sessions consumed.
pub struct CalibreConsumed {
    pub calibre_id: Uuid,
    pub consumed: i64,
}

/// What the lines of the live sessions dated `from` to `until` consumed of the inventory's
/// products, per calibre of the product: defective and unallocated rounds and imported history
/// included, foreign ammunition not (it never was in the stock).
pub async fn consumed_by_calibre(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    from: Date,
    until: Date,
) -> Result<Vec<CalibreConsumed>, sqlx::Error> {
    sqlx::query_as!(
        CalibreConsumed,
        r#"SELECT t.calibre_id, sum(l.consumed)::int8 AS "consumed!"
           FROM session_lines l
           JOIN range_sessions s ON s.id = l.session_id
           JOIN ammo_types t ON t.id = l.ammo_type_id
           WHERE l.inventory_id = $1 AND s.inventory_id = $1 AND t.inventory_id = $1
             AND s.deleted_at IS NULL AND s.date BETWEEN $2 AND $3
           GROUP BY t.calibre_id
           HAVING sum(l.consumed) > 0"#,
        scope.get(),
        from,
        until,
    )
    .fetch_all(executor)
    .await
}

/// The boxes with a price of one product in one purchase.
pub struct PricedPurchase {
    pub ammo_type_id: Uuid,
    pub purchase_id: Uuid,
    pub date: Date,
    pub prices: Vec<i64>,
    pub sizes: Vec<i32>,
}

/// Per product and purchase, the live boxes with a price; oldest purchase first.
pub async fn priced_purchases(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
) -> Result<Vec<PricedPurchase>, sqlx::Error> {
    sqlx::query_as!(
        PricedPurchase,
        r#"SELECT b.ammo_type_id, p.id AS purchase_id, p.date,
                  array_agg(b.price_rappen ORDER BY b.box_no) AS "prices!: Vec<i64>",
                  array_agg(b.rounds_initial ORDER BY b.box_no) AS "sizes!"
           FROM ammo_boxes b
           JOIN purchases p ON p.id = b.purchase_id
           WHERE b.inventory_id = $1 AND p.inventory_id = $1 AND b.deleted_at IS NULL
             AND b.price_rappen IS NOT NULL
           GROUP BY b.ammo_type_id, p.id
           ORDER BY b.ammo_type_id, p.date, p.created_at, p.id"#,
        scope.get(),
    )
    .fetch_all(executor)
    .await
}

/// The years with live sessions, newest first.
pub async fn years(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
) -> Result<Vec<i32>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT DISTINCT extract(year FROM date)::int4 AS "year!"
           FROM range_sessions
           WHERE inventory_id = $1 AND deleted_at IS NULL
           ORDER BY 1 DESC"#,
        scope.get(),
    )
    .fetch_all(executor)
    .await
}
