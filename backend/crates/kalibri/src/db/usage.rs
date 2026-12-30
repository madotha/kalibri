//! When and how much an item was used (M2.5): the lines that name it in sessions that are not
//! in the trash, one row per session. Every query takes the [`InventoryId`] of the session.
//! Lines without a stock booking (foreign ammunition, imported history) count like any other.

use sqlx::PgExecutor;
use time::Date;
use uuid::Uuid;

use crate::access::InventoryId;

/// The lines of one session that name the item, added up.
pub struct Used {
    pub session_id: Uuid,
    pub date: Date,
    pub place_id: Option<Uuid>,
    pub facility_id: Option<Uuid>,
    pub shots: i64,
    pub approximate: bool,
}

/// The sessions of an item, newest first.
pub async fn of_item(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    item: Uuid,
) -> Result<Vec<Used>, sqlx::Error> {
    sqlx::query_as!(
        Used,
        r#"SELECT s.id AS session_id, s.date, s.place_id, s.facility_id,
                  sum(l.shots)::bigint AS "shots!", bool_or(l.approximate) AS "approximate!"
           FROM session_lines l
           JOIN range_sessions s ON s.id = l.session_id
           WHERE l.inventory_id = $1 AND s.inventory_id = $1 AND l.item_id = $2
             AND s.deleted_at IS NULL
           GROUP BY s.id
           ORDER BY s.date DESC, s.created_at DESC, s.id DESC"#,
        scope.get(),
        item,
    )
    .fetch_all(executor)
    .await
}
