//! The lists of an inventory (M1.3): reading, the lock all writes take, the starting values.
//! Writes are in [`crate::api::lists`]'s handlers through the functions here; every query
//! takes the [`InventoryId`] of the session.

use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgExecutor, PgPool};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::InventoryId,
    lists::{name_key, seeds},
};

/// A transaction that holds the inventory's row: writes to its lists run one after the
/// other, so a check (is the key free?) still holds when the row is written.
pub async fn locked(
    pool: &PgPool,
    scope: InventoryId,
) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query!(
        "SELECT id FROM inventories WHERE id = $1 FOR NO KEY UPDATE",
        scope.get(),
    )
    .fetch_one(&mut *tx)
    .await?;
    Ok(tx)
}

/// Writes the starting values once per inventory, at the first use of its lists, in the
/// owner's language (else the instance's). Deleting them later does not bring them back.
pub async fn ensure_seeded(pool: &PgPool, scope: InventoryId) -> Result<(), sqlx::Error> {
    let seeded = sqlx::query_scalar!(
        r#"SELECT lists_seeded_at IS NOT NULL AS "seeded!" FROM inventories WHERE id = $1"#,
        scope.get(),
    )
    .fetch_one(pool)
    .await?;
    if seeded {
        return Ok(());
    }
    let mut tx = locked(pool, scope).await?;
    // Again, under the lock: a second request may have been first.
    let owner = sqlx::query!(
        r#"SELECT i.lists_seeded_at IS NOT NULL AS "seeded!",
                  coalesce(u.language, s.default_language) AS "language!"
           FROM inventories i
           JOIN users u ON u.id = i.owner_id
           CROSS JOIN instance_settings s
           WHERE i.id = $1"#,
        scope.get(),
    )
    .fetch_one(&mut *tx)
    .await?;
    if owner.seeded {
        return Ok(());
    }
    seed(&mut tx, scope, owner.language == "en").await?;
    sqlx::query!(
        "UPDATE inventories SET lists_seeded_at = now() WHERE id = $1",
        scope.get(),
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

async fn seed(tx: &mut PgConnection, scope: InventoryId, english: bool) -> Result<(), sqlx::Error> {
    let pick = |name: (&'static str, &'static str)| if english { name.1 } else { name.0 };
    for (sort, category) in (0..).zip(seeds::ITEM_CATEGORIES) {
        let name = pick(category.name);
        let id = sqlx::query_scalar!(
            "INSERT INTO categories (inventory_id, scope, name, name_key, kind, sort)
             VALUES ($1, 'item', $2, $3, $4, $5) RETURNING id",
            scope.get(),
            name,
            name_key(name),
            category.kind,
            sort,
        )
        .fetch_one(&mut *tx)
        .await?;
        for (sort, names) in (0..).zip(category.subcategories) {
            let name = pick(*names);
            sqlx::query!(
                "INSERT INTO subcategories (inventory_id, category_id, name, name_key, sort)
                 VALUES ($1, $2, $3, $4, $5)",
                scope.get(),
                id,
                name,
                name_key(name),
                sort,
            )
            .execute(&mut *tx)
            .await?;
        }
    }
    for (sort, category) in (0..).zip(seeds::AMMO_CATEGORIES) {
        let name = pick(category.name);
        sqlx::query!(
            "INSERT INTO categories (inventory_id, scope, name, name_key, reusable, sort)
             VALUES ($1, 'ammo', $2, $3, $4, $5)",
            scope.get(),
            name,
            name_key(name),
            category.reusable,
            sort,
        )
        .execute(&mut *tx)
        .await?;
    }
    let mut ids: Vec<(&str, Uuid)> = Vec::new();
    for calibre in seeds::CALIBRES {
        let id = sqlx::query_scalar!(
            "INSERT INTO calibres (inventory_id, name, name_key) VALUES ($1, $2, $3) RETURNING id",
            scope.get(),
            calibre.name,
            name_key(calibre.name),
        )
        .fetch_one(&mut *tx)
        .await?;
        for alias in calibre.aliases {
            insert_alias(&mut *tx, scope, id, alias).await?;
        }
        ids.push((calibre.name, id));
    }
    let id_of = |name: &str| ids.iter().find(|(n, _)| *n == name).map(|(_, id)| *id);
    for calibre in seeds::CALIBRES {
        for accepted in calibre.accepts {
            if let (Some(chamber), Some(ammo)) = (id_of(calibre.name), id_of(accepted)) {
                insert_accept(&mut *tx, scope, chamber, ammo).await?;
            }
        }
    }
    Ok(())
}

pub async fn insert_alias(
    tx: &mut PgConnection,
    scope: InventoryId,
    calibre: Uuid,
    alias: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO calibre_aliases (inventory_id, calibre_id, alias, alias_key)
         VALUES ($1, $2, $3, $4)",
        scope.get(),
        calibre,
        alias,
        name_key(alias),
    )
    .execute(tx)
    .await?;
    Ok(())
}

pub async fn insert_accept(
    tx: &mut PgConnection,
    scope: InventoryId,
    chamber: Uuid,
    ammo: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO calibre_accepts (inventory_id, chamber_calibre_id, ammo_calibre_id)
         VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
        scope.get(),
        chamber,
        ammo,
    )
    .execute(tx)
    .await?;
    Ok(())
}

/// What a category is for: ammunition or items.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum CategoryScope {
    Item,
    Ammo,
}

/// What the app does with items of a category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum ItemKind {
    Shooting,
    Blade,
    Tool,
    Accessory,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum VendorKind {
    Shop,
    Club,
    Person,
    Other,
}

/// The Art of an item or of ammunition.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Category {
    pub id: Uuid,
    pub scope: CategoryScope,
    pub name: String,
    /// Only for items.
    pub kind: Option<ItemKind>,
    /// Only for ammunition: rounds are used again (bolts, arrows).
    pub reusable: Option<bool>,
    pub hidden: bool,
    pub version: i32,
}

/// The Unterklasse.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Subcategory {
    pub id: Uuid,
    pub category_id: Uuid,
    pub name: String,
    pub hidden: bool,
    pub version: i32,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Manufacturer {
    pub id: Uuid,
    pub name: String,
    pub hidden: bool,
    pub version: i32,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Vendor {
    pub id: Uuid,
    pub name: String,
    pub kind: VendorKind,
    /// `http` or `https` only.
    pub url: Option<String>,
    pub note: Option<String>,
    pub hidden: bool,
    pub version: i32,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Calibre {
    pub id: Uuid,
    pub name: String,
    /// Low stock below this many rounds; unset at first.
    pub low_stock_rounds: Option<i32>,
    pub note: Option<String>,
    /// Other spellings.
    pub aliases: Vec<String>,
    /// Calibres that this chamber also takes.
    pub accepts: Vec<Uuid>,
    pub hidden: bool,
    pub version: i32,
}

/// The Ort where sessions happen.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Place {
    pub id: Uuid,
    pub name: String,
    pub note: Option<String>,
    pub hidden: bool,
    pub version: i32,
}

/// The Anlage inside a place.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Facility {
    pub id: Uuid,
    pub place_id: Uuid,
    pub name: String,
    /// Rent per hour in whole Rappen; pre-fills the range rent of an event.
    pub rate_rappen: Option<i64>,
    pub note: Option<String>,
    pub hidden: bool,
    pub version: i32,
}

/// All lists of an inventory, hidden entries included.
#[derive(Debug, Serialize, ToSchema)]
pub struct Lists {
    /// Items first, then ammunition, each in its order.
    pub categories: Vec<Category>,
    pub subcategories: Vec<Subcategory>,
    pub manufacturers: Vec<Manufacturer>,
    pub vendors: Vec<Vendor>,
    pub calibres: Vec<Calibre>,
    pub places: Vec<Place>,
    pub facilities: Vec<Facility>,
}

/// The categories, or only the one with this ID.
pub async fn categories(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    id: Option<Uuid>,
) -> Result<Vec<Category>, sqlx::Error> {
    sqlx::query_as!(
        Category,
        r#"SELECT id, scope AS "scope: CategoryScope", name, kind AS "kind: ItemKind", reusable,
                  hidden, version
           FROM categories
           WHERE inventory_id = $1 AND ($2::uuid IS NULL OR id = $2)
           ORDER BY scope DESC, sort, name_key"#,
        scope.get(),
        id,
    )
    .fetch_all(executor)
    .await
}

pub async fn subcategories(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    id: Option<Uuid>,
) -> Result<Vec<Subcategory>, sqlx::Error> {
    sqlx::query_as!(
        Subcategory,
        "SELECT id, category_id, name, hidden, version FROM subcategories
         WHERE inventory_id = $1 AND ($2::uuid IS NULL OR id = $2)
         ORDER BY sort, name_key",
        scope.get(),
        id,
    )
    .fetch_all(executor)
    .await
}

pub async fn manufacturers(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    id: Option<Uuid>,
) -> Result<Vec<Manufacturer>, sqlx::Error> {
    sqlx::query_as!(
        Manufacturer,
        "SELECT id, name, hidden, version FROM manufacturers
         WHERE inventory_id = $1 AND ($2::uuid IS NULL OR id = $2)
         ORDER BY name_key",
        scope.get(),
        id,
    )
    .fetch_all(executor)
    .await
}

pub async fn vendors(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    id: Option<Uuid>,
) -> Result<Vec<Vendor>, sqlx::Error> {
    sqlx::query_as!(
        Vendor,
        r#"SELECT id, name, kind AS "kind: VendorKind", url, note, hidden, version FROM vendors
           WHERE inventory_id = $1 AND ($2::uuid IS NULL OR id = $2)
           ORDER BY name_key"#,
        scope.get(),
        id,
    )
    .fetch_all(executor)
    .await
}

pub async fn calibres(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    id: Option<Uuid>,
) -> Result<Vec<Calibre>, sqlx::Error> {
    sqlx::query_as!(
        Calibre,
        r#"SELECT c.id, c.name, c.low_stock_rounds, c.note,
                  ARRAY(SELECT a.alias FROM calibre_aliases a
                        WHERE a.calibre_id = c.id ORDER BY a.alias_key) AS "aliases!",
                  ARRAY(SELECT x.ammo_calibre_id FROM calibre_accepts x
                        JOIN calibres t ON t.id = x.ammo_calibre_id
                        WHERE x.chamber_calibre_id = c.id ORDER BY t.name_key) AS "accepts!",
                  c.hidden, c.version
           FROM calibres c
           WHERE c.inventory_id = $1 AND ($2::uuid IS NULL OR c.id = $2)
           ORDER BY c.name_key"#,
        scope.get(),
        id,
    )
    .fetch_all(executor)
    .await
}

pub async fn places(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    id: Option<Uuid>,
) -> Result<Vec<Place>, sqlx::Error> {
    sqlx::query_as!(
        Place,
        "SELECT id, name, note, hidden, version FROM places
         WHERE inventory_id = $1 AND ($2::uuid IS NULL OR id = $2)
         ORDER BY name_key",
        scope.get(),
        id,
    )
    .fetch_all(executor)
    .await
}

pub async fn facilities(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    id: Option<Uuid>,
) -> Result<Vec<Facility>, sqlx::Error> {
    sqlx::query_as!(
        Facility,
        "SELECT id, place_id, name, rate_rappen, note, hidden, version FROM facilities
         WHERE inventory_id = $1 AND ($2::uuid IS NULL OR id = $2)
         ORDER BY name_key, id",
        scope.get(),
        id,
    )
    .fetch_all(executor)
    .await
}
