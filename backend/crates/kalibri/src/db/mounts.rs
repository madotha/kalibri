//! Mounts (M1.7): which accessory is assigned to which weapon, from when to when. Every query
//! takes the [`InventoryId`] of the session. Writes run under the inventory's lock
//! ([`crate::db::lists::locked`]), which every write of items takes, so two moves of one
//! accessory run one after the other.
//!
//! An open mount (`removed_on` empty) counts only while both its items are out of the trash.

use sqlx::{PgConnection, PgExecutor};
use time::Date;
use uuid::Uuid;

use crate::access::InventoryId;

/// The open mount of an accessory, also one whose weapon is in the trash.
pub struct Open {
    pub host_item_id: Uuid,
    pub mounted_on: Date,
    /// The weapon is in the trash: the assignment does not show and counts as none.
    pub host_deleted: bool,
}

pub async fn open(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    accessory: Uuid,
) -> Result<Option<Open>, sqlx::Error> {
    sqlx::query_as!(
        Open,
        r#"SELECT m.host_item_id, m.mounted_on, h.deleted_at IS NOT NULL AS "host_deleted!"
           FROM mounts m JOIN items h ON h.id = m.host_item_id
           WHERE m.accessory_item_id = $1 AND m.inventory_id = $2 AND m.removed_on IS NULL"#,
        accessory,
        scope.get(),
    )
    .fetch_optional(executor)
    .await
}

/// The last day an ended assignment of the accessory reaches.
pub async fn last_end(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    accessory: Uuid,
) -> Result<Option<Date>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT max(removed_on) FROM mounts WHERE accessory_item_id = $1 AND inventory_id = $2",
        accessory,
        scope.get(),
    )
    .fetch_one(executor)
    .await
}

/// Whether the item ever had an assignment, as accessory or as weapon.
pub async fn any(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    item: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM mounts WHERE inventory_id = $2
                          AND (accessory_item_id = $1 OR host_item_id = $1)) AS "any!""#,
        item,
        scope.get(),
    )
    .fetch_one(executor)
    .await
}

pub async fn insert(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    accessory: Uuid,
    host: Uuid,
    mounted_on: Date,
    note: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO mounts (inventory_id, accessory_item_id, host_item_id, mounted_on, note)
         VALUES ($1, $2, $3, $4, $5)",
        scope.get(),
        accessory,
        host,
        mounted_on,
        note,
    )
    .execute(executor)
    .await?;
    Ok(())
}

/// Ends the open mount of the accessory, if any, on `on` (not before it started).
pub async fn close(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    accessory: Uuid,
    on: Date,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE mounts SET removed_on = $3
         WHERE accessory_item_id = $1 AND inventory_id = $2 AND removed_on IS NULL",
        accessory,
        scope.get(),
        on,
    )
    .execute(executor)
    .await?;
    Ok(())
}

/// The disposal of `item` ends its open mounts on the disposal date (on their start, if that
/// is later). A change of the disposal (`changed`) moves the ends it made along.
pub async fn close_for_disposal(
    tx: &mut PgConnection,
    scope: InventoryId,
    item: Uuid,
    date: Date,
    changed: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE mounts m SET removed_on = greatest($3, m.mounted_on), ended_by_disposal_of = $1
         WHERE m.inventory_id = $2
           AND ((m.removed_on IS NULL AND (m.accessory_item_id = $1 OR m.host_item_id = $1))
                OR ($4 AND m.ended_by_disposal_of = $1
                    AND NOT EXISTS (SELECT 1 FROM mounts n
                                    WHERE n.accessory_item_id = m.accessory_item_id
                                      AND n.created_at > m.created_at)))",
        item,
        scope.get(),
        date,
        changed,
    )
    .execute(tx)
    .await?;
    Ok(())
}

/// Undoing the disposal of `item` reopens what a disposal ended, where both items are active
/// again and the accessory was not assigned anew since.
pub async fn reopen_after_undo(
    tx: &mut PgConnection,
    scope: InventoryId,
    item: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE mounts m SET removed_on = NULL, ended_by_disposal_of = NULL
         FROM items a, items h
         WHERE m.inventory_id = $2 AND (m.accessory_item_id = $1 OR m.host_item_id = $1)
           AND m.ended_by_disposal_of IS NOT NULL
           AND a.id = m.accessory_item_id AND a.status = 'active'
           AND h.id = m.host_item_id AND h.status = 'active'
           AND NOT EXISTS (SELECT 1 FROM mounts n
                           WHERE n.accessory_item_id = m.accessory_item_id
                             AND n.created_at > m.created_at)",
        item,
        scope.get(),
    )
    .execute(tx)
    .await?;
    Ok(())
}

/// One assignment that names the item, with the shots that count for the accessory in it.
pub struct Period {
    pub accessory_item_id: Uuid,
    pub host_item_id: Uuid,
    pub mounted_on: Date,
    pub removed_on: Option<Date>,
    pub note: Option<String>,
    pub shots: i64,
    pub approximate: bool,
}

/// The assignments of an item, as accessory or as weapon, the newest first. One whose other
/// item is in the trash does not show.
pub async fn periods(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    item: Uuid,
) -> Result<Vec<Period>, sqlx::Error> {
    sqlx::query_as!(
        Period,
        r#"SELECT m.accessory_item_id, m.host_item_id, m.mounted_on, m.removed_on, m.note,
                  u.shots AS "shots!", u.approximate AS "approximate!"
           FROM mounts m
           JOIN items a ON a.id = m.accessory_item_id AND a.deleted_at IS NULL
           JOIN items h ON h.id = m.host_item_id AND h.deleted_at IS NULL
           CROSS JOIN LATERAL (
               SELECT coalesce(sum(v.shots), 0)::bigint AS shots,
                      coalesce(bool_or(v.approximate), false) AS approximate
               FROM mounted_lines v WHERE v.mount_id = m.id AND v.inventory_id = m.inventory_id
           ) u
           WHERE m.inventory_id = $1 AND (m.accessory_item_id = $2 OR m.host_item_id = $2)
           ORDER BY m.mounted_on DESC, m.created_at DESC, m.id DESC"#,
        scope.get(),
        item,
    )
    .fetch_all(executor)
    .await
}

/// Active accessories without an assignment that shows: the open task "Zubehör zuordnen".
pub async fn unassigned_count(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM items i
           JOIN categories c ON c.id = i.category_id
           WHERE i.inventory_id = $1 AND i.deleted_at IS NULL AND i.status = 'active'
             AND c.kind = 'accessory'
             AND NOT EXISTS (SELECT 1 FROM mounts m JOIN items h ON h.id = m.host_item_id
                             WHERE m.accessory_item_id = i.id AND m.removed_on IS NULL
                               AND h.deleted_at IS NULL)"#,
        scope.get(),
    )
    .fetch_one(executor)
    .await
}
