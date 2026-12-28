//! `inventories`: one per user, made with the account (a trigger in the
//! migration), the scope of every domain query.
//!
//! Domain queries take an [`InventoryId`], which only the session gives
//! ([`crate::access::CurrentInventory`]), never a bare ID from the request.

use sqlx::PgExecutor;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::access::InventoryId;

/// What the app shows of an inventory.
#[derive(Debug, Clone)]
pub struct Summary {
    pub id: Uuid,
    pub name: String,
    pub created_at: OffsetDateTime,
}

/// The inventory `id`, if it is the session's own: another inventory's ID
/// gives `None`, exactly like an unknown one. The pattern of every later
/// lookup by ID: `WHERE id = $1 AND inventory_id = $scope`.
pub async fn get(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    id: Uuid,
) -> Result<Option<Summary>, sqlx::Error> {
    sqlx::query_as!(
        Summary,
        "SELECT id, name, created_at FROM inventories WHERE id = $1 AND id = $2",
        id,
        scope.get(),
    )
    .fetch_optional(executor)
    .await
}
