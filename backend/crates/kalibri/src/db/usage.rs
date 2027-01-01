//! When and how much an item was used (M2.5): the lines that name it in sessions that are not
//! in the trash, one row per session. Every query takes the [`InventoryId`] of the session.
//! Lines without a stock booking (foreign ammunition, imported history) count like any other.
//! An accessory has no lines of its own: those of the weapon it was on count for it (M4.2, the
//! view `mounted_lines` holds the rule).

use sqlx::PgExecutor;
use time::Date;
use uuid::Uuid;

use crate::access::InventoryId;

/// The lines of one session that count for the item, added up.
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
                  sum(x.shots)::bigint AS "shots!", bool_or(x.approximate) AS "approximate!"
           FROM (SELECT l.session_id, l.shots, l.approximate FROM session_lines l
                 WHERE l.inventory_id = $1 AND l.item_id = $2
                 UNION ALL
                 SELECT a.session_id, a.shots, a.approximate FROM mounted_lines a
                 WHERE a.inventory_id = $1 AND a.accessory_item_id = $2) x
           JOIN range_sessions s ON s.id = x.session_id
           WHERE s.inventory_id = $1 AND s.deleted_at IS NULL
           GROUP BY s.id
           ORDER BY s.date DESC, s.created_at DESC, s.id DESC"#,
        scope.get(),
        item,
    )
    .fetch_all(executor)
    .await
}
