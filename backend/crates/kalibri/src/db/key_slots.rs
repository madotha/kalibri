//! `key_slots`: the data key, wrapped once per way to open it (`file`,
//! `recovery`; `concept/security-and-privacy.md` 3). Only wrapped keys pass
//! through here; [`crate::keys`] wraps and opens them.

use sqlx::PgExecutor;
use time::OffsetDateTime;

pub const FILE: &str = "file";
pub const RECOVERY: &str = "recovery";

/// A slot without its wrapped key, for status displays.
#[derive(Debug, Clone)]
pub struct SlotInfo {
    pub kind: String,
    pub created_at: OffsetDateTime,
    pub confirmed_at: Option<OffsetDateTime>,
}

/// The wrapped key of one slot.
pub async fn wrapped(
    executor: impl PgExecutor<'_>,
    kind: &str,
) -> Result<Option<Vec<u8>>, sqlx::Error> {
    sqlx::query_scalar!("SELECT wrapped_key FROM key_slots WHERE kind = $1", kind)
        .fetch_optional(executor)
        .await
}

/// The first `file` slot of an instance: written only while there is no slot
/// at all, so a new data key never pushes aside one that a recovery slot still
/// holds. False when there was one already (another instance may have just
/// made it).
pub async fn create_first(
    executor: impl PgExecutor<'_>,
    wrapped_key: &[u8],
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        "INSERT INTO key_slots (kind, wrapped_key)
         SELECT 'file', $1 WHERE NOT EXISTS (SELECT 1 FROM key_slots)
         ON CONFLICT (kind) DO NOTHING",
        wrapped_key,
    )
    .execute(executor)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Writes a slot, replacing one of the same kind (a new recovery kit is not
/// confirmed yet). Returns when it was made.
pub async fn put(
    executor: impl PgExecutor<'_>,
    kind: &str,
    wrapped_key: &[u8],
) -> Result<OffsetDateTime, sqlx::Error> {
    sqlx::query_scalar!(
        "INSERT INTO key_slots (kind, wrapped_key) VALUES ($1, $2)
         ON CONFLICT (kind) DO UPDATE
         SET wrapped_key = EXCLUDED.wrapped_key, params = '{}', created_at = now(), confirmed_at = NULL
         RETURNING created_at",
        kind,
        wrapped_key,
    )
    .fetch_one(executor)
    .await
}

/// Every slot, without the wrapped keys.
pub async fn list(executor: impl PgExecutor<'_>) -> Result<Vec<SlotInfo>, sqlx::Error> {
    sqlx::query_as!(
        SlotInfo,
        "SELECT kind, created_at, confirmed_at FROM key_slots ORDER BY kind"
    )
    .fetch_all(executor)
    .await
}

/// The recovery slot, without the wrapped key.
pub async fn recovery(executor: impl PgExecutor<'_>) -> Result<Option<SlotInfo>, sqlx::Error> {
    sqlx::query_as!(
        SlotInfo,
        "SELECT kind, created_at, confirmed_at FROM key_slots WHERE kind = 'recovery'"
    )
    .fetch_optional(executor)
    .await
}

/// Marks the kit as stored away from the server. `None`: there is no kit;
/// `Some((slot, newly))`: `newly` is false when it was confirmed before.
pub async fn confirm_recovery(
    executor: impl PgExecutor<'_>,
) -> Result<Option<(SlotInfo, bool)>, sqlx::Error> {
    let row = sqlx::query!(
        r#"WITH before AS (SELECT confirmed_at FROM key_slots WHERE kind = 'recovery' FOR UPDATE)
           UPDATE key_slots SET confirmed_at = coalesce(key_slots.confirmed_at, now())
           FROM before WHERE kind = 'recovery'
           RETURNING kind, created_at, key_slots.confirmed_at, before.confirmed_at IS NULL AS "newly!""#
    )
    .fetch_optional(executor)
    .await?;
    Ok(row.map(|row| {
        (
            SlotInfo {
                kind: row.kind,
                created_at: row.created_at,
                confirmed_at: row.confirmed_at,
            },
            row.newly,
        )
    }))
}

/// Removes the slot of one kind. Returns whether there was one.
pub async fn delete(executor: impl PgExecutor<'_>, kind: &str) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query!("DELETE FROM key_slots WHERE kind = $1", kind)
        .execute(executor)
        .await?
        .rows_affected()
        == 1)
}

/// Removes every slot (a lost data key is replaced). Returns how many there were.
pub async fn delete_all(executor: impl PgExecutor<'_>) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query!("DELETE FROM key_slots")
        .execute(executor)
        .await?
        .rows_affected())
}
