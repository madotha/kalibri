//! The trash (M1.14, `concept/data-model.md` 9): deleting items, boxes, sessions and events for good before
//! their 30 days are over. Only rows that are in the trash go; every query takes the
//! [`InventoryId`] of the session. The lazy clean-up after 30 days stays with
//! [`super::items::purge_trash`] and [`super::ammo::purge_trash`].

use sqlx::PgConnection;
use uuid::Uuid;

use crate::access::InventoryId;

/// How many rows are in the trash and can still be restored.
pub struct Counts {
    pub items: i64,
    pub boxes: i64,
    pub sessions: i64,
    pub events: i64,
}

pub async fn counts(conn: &mut PgConnection, scope: InventoryId) -> Result<Counts, sqlx::Error> {
    let row = sqlx::query!(
        r#"SELECT
             (SELECT count(*) FROM items WHERE inventory_id = $1
                AND deleted_at > now() - interval '30 days') AS "items!",
             (SELECT count(*) FROM ammo_boxes WHERE inventory_id = $1
                AND deleted_at > now() - interval '30 days') AS "boxes!",
             (SELECT count(*) FROM range_sessions WHERE inventory_id = $1
                AND deleted_at > now() - interval '30 days') AS "sessions!",
             (SELECT count(*) FROM events WHERE inventory_id = $1
                AND deleted_at > now() - interval '30 days') AS "events!""#,
        scope.get(),
    )
    .fetch_one(conn)
    .await?;
    Ok(Counts {
        items: row.items,
        boxes: row.boxes,
        sessions: row.sessions,
        events: row.events,
    })
}

/// Deletes for good the sessions in the trash: the one named, or all (`None`), with their
/// lines and chosen boxes (the database's cascade; their movements went when they were put
/// there). Returns how many went.
pub async fn delete_sessions(
    conn: &mut PgConnection,
    scope: InventoryId,
    only: Option<Uuid>,
) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query!(
        "DELETE FROM range_sessions
         WHERE inventory_id = $1 AND deleted_at IS NOT NULL AND ($2::uuid IS NULL OR id = $2)",
        scope.get(),
        only,
    )
    .execute(conn)
    .await?
    .rows_affected())
}

/// Deletes for good the events in the trash: the one named, or all (`None`), with their
/// participants, cost lines and the sessions still in the trash with them (the database's
/// cascade; a live session keeps its event out of the trash). Returns how many went.
pub async fn delete_events(
    conn: &mut PgConnection,
    scope: InventoryId,
    only: Option<Uuid>,
) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query!(
        "DELETE FROM events
         WHERE inventory_id = $1 AND deleted_at IS NOT NULL AND ($2::uuid IS NULL OR id = $2)",
        scope.get(),
        only,
    )
    .execute(conn)
    .await?
    .rows_affected())
}

/// Deletes for good the items in the trash: the one named, or all (`None`). Their mounts
/// go with them (the database's cascade). An item that session lines name stays (it is not
/// deleted for good while they exist). Returns how many went.
pub async fn delete_items(
    conn: &mut PgConnection,
    scope: InventoryId,
    only: Option<Uuid>,
) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query!(
        "DELETE FROM items i
         WHERE i.inventory_id = $1 AND i.deleted_at IS NOT NULL AND ($2::uuid IS NULL OR i.id = $2)
           AND NOT EXISTS (SELECT 1 FROM session_lines l WHERE l.item_id = i.id)",
        scope.get(),
        only,
    )
    .execute(conn)
    .await?
    .rows_affected())
}

/// Whether the item in the trash is named by session lines.
pub async fn item_in_sessions(
    conn: &mut PgConnection,
    scope: InventoryId,
    id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM session_lines l JOIN items i ON i.id = l.item_id
           WHERE i.id = $1 AND i.inventory_id = $2 AND i.deleted_at IS NOT NULL) AS "used!""#,
        id,
        scope.get(),
    )
    .fetch_one(conn)
    .await
}

/// Deletes for good the boxes in the trash: the one named, or all (`None`), with their
/// movements; their numbers stay given. A purchase left without a box or an item goes too.
/// Returns how many boxes went.
pub async fn delete_boxes(
    conn: &mut PgConnection,
    scope: InventoryId,
    only: Option<Uuid>,
) -> Result<u64, sqlx::Error> {
    let purchases = sqlx::query_scalar!(
        "DELETE FROM ammo_boxes
         WHERE inventory_id = $1 AND deleted_at IS NOT NULL AND ($2::uuid IS NULL OR id = $2)
         RETURNING purchase_id",
        scope.get(),
        only,
    )
    .fetch_all(&mut *conn)
    .await?;
    sqlx::query!(
        "DELETE FROM purchases p
         WHERE p.inventory_id = $1 AND p.id = ANY($2)
           AND NOT EXISTS (SELECT 1 FROM ammo_boxes b WHERE b.purchase_id = p.id)
           AND NOT EXISTS (SELECT 1 FROM items i WHERE i.purchase_id = p.id)",
        scope.get(),
        &purchases,
    )
    .execute(&mut *conn)
    .await?;
    Ok(u64::try_from(purchases.len()).unwrap_or(u64::MAX))
}
