//! Import batches (M1.11, M1.12, M2.7): what the plan needs of the inventory, writing a batch, listing
//! and undoing batches. Every query takes the [`InventoryId`] of the session.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::InventoryId,
    db::{
        self,
        lists::{CategoryScope, ItemKind},
    },
    error::ApiError,
    import::{
        FileType, SheetKind,
        ammo::ExistingProduct,
        plan::{Context, ImportList, ListEntry, NewEntry, Plan, Resolved, RowCounts},
    },
    lists::name_key,
};

/// The tables whose rows a batch creates, in the order undo deletes them. A table that gets
/// `import_batch_id` must be here and in [`undo`] (a test compares this list with the schema).
/// The box numbers (`ammo_box_numbers`) are not: they go with the products the batch created,
/// and stay given in a product that was there before (M1.8: never given twice).
pub const BATCH_TABLES: &[&str] = &[
    "range_sessions",
    "ammo_movements",
    "ammo_boxes",
    "purchases",
    "ammo_types",
    "items",
    "calibre_aliases",
    "subcategories",
    "categories",
    "manufacturers",
    "vendors",
    "calibres",
    "facilities",
    "places",
];

/// Rows a batch created, per table.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct Created {
    pub items: i64,
    pub categories: i64,
    pub subcategories: i64,
    pub manufacturers: i64,
    pub vendors: i64,
    pub calibres: i64,
    /// Spellings recorded as aliases of calibres that were there.
    pub calibre_aliases: i64,
    /// Products (Munitionssorten).
    pub ammo_types: i64,
    pub purchases: i64,
    pub ammo_boxes: i64,
    /// The `opening` movements of the boxes (their Verschleiss).
    pub ammo_movements: i64,
    /// Sessions of the usage rows (history, no stock booked).
    pub range_sessions: i64,
    pub session_lines: i64,
    pub places: i64,
    pub facilities: i64,
}

/// One sheet of a batch.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SheetSummary {
    pub name: String,
    pub kind: SheetKind,
    pub counts: RowCounts,
}

/// What a batch did.
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct BatchSummary {
    pub sheets: Vec<SheetSummary>,
    pub created: Created,
}

/// An import batch.
#[derive(Debug, Serialize, ToSchema)]
pub struct Batch {
    pub id: Uuid,
    pub file_name: String,
    pub file_type: FileType,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
    /// When it was undone; its rows are gone then.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub undone_at: Option<OffsetDateTime>,
    pub summary: BatchSummary,
}

/// The inventory as the plan needs it.
pub async fn context(conn: &mut PgConnection, scope: InventoryId) -> Result<Context, ApiError> {
    let mut context = Context::default();
    categories(conn, scope, &mut context).await?;
    other_lists(conn, scope, &mut context).await?;
    ammo_context(conn, scope, &mut context).await?;
    weapons(conn, scope, &mut context).await?;
    context.today = Some(OffsetDateTime::now_utc().date());
    imported_before(conn, scope, &mut context).await?;
    Ok(context)
}

/// The item and ammunition categories and the subcategories; see [`context`].
async fn categories(
    conn: &mut PgConnection,
    scope: InventoryId,
    context: &mut Context,
) -> Result<(), ApiError> {
    let mut accessories: Vec<(Uuid, ListEntry)> = Vec::new();
    for category in db::lists::categories(&mut *conn, scope, None).await? {
        let entry = ListEntry {
            id: category.id,
            name: category.name,
        };
        match (category.scope, category.kind) {
            (CategoryScope::Item, Some(kind)) => {
                if kind == ItemKind::Shooting {
                    context.weapon_categories.push(entry.clone());
                }
                context.by_id.insert(
                    (ImportList::Category, entry.id),
                    (entry.clone(), None, Some(kind)),
                );
                if kind == ItemKind::Accessory {
                    accessories.push((entry.id, entry.clone()));
                }
                context
                    .categories
                    .insert(name_key(&entry.name), (entry, kind));
            }
            (CategoryScope::Ammo, _) => {
                context.by_id.insert(
                    (ImportList::AmmoCategory, entry.id),
                    (entry.clone(), None, None),
                );
                context.ammo_categories.insert(
                    name_key(&entry.name),
                    (entry, category.reusable.unwrap_or(false)),
                );
            }
            (CategoryScope::Item, None) => {}
        }
    }
    // Keys that more than one accessory category has are left out: no proposal for them.
    let mut accessory_keys: HashMap<String, Vec<(ListEntry, ListEntry)>> = HashMap::new();
    let item_categories: Vec<Uuid> = context.categories.values().map(|(e, _)| e.id).collect();
    for subcategory in db::lists::subcategories(&mut *conn, scope, None).await? {
        if !item_categories.contains(&subcategory.category_id) {
            continue;
        }
        let entry = ListEntry {
            id: subcategory.id,
            name: subcategory.name,
        };
        context.by_id.insert(
            (ImportList::Subcategory, entry.id),
            (entry.clone(), Some(subcategory.category_id), None),
        );
        if let Some((_, category)) = accessories
            .iter()
            .find(|(id, _)| *id == subcategory.category_id)
        {
            accessory_keys
                .entry(name_key(&entry.name))
                .or_default()
                .push((category.clone(), entry.clone()));
        }
        context
            .subcategories
            .insert((subcategory.category_id, name_key(&entry.name)), entry);
    }
    for (key, mut found) in accessory_keys {
        if found.len() == 1
            && let Some(one) = found.pop()
        {
            context.accessory_subcategories.insert(key, one);
        }
    }
    Ok(())
}

/// The other lists of the context; see [`context`].
async fn other_lists(
    conn: &mut PgConnection,
    scope: InventoryId,
    context: &mut Context,
) -> Result<(), ApiError> {
    for manufacturer in db::lists::manufacturers(&mut *conn, scope, None).await? {
        let entry = ListEntry {
            id: manufacturer.id,
            name: manufacturer.name,
        };
        context.by_id.insert(
            (ImportList::Manufacturer, entry.id),
            (entry.clone(), None, None),
        );
        context.manufacturers.insert(name_key(&entry.name), entry);
    }
    for vendor in db::lists::vendors(&mut *conn, scope, None).await? {
        let entry = ListEntry {
            id: vendor.id,
            name: vendor.name,
        };
        context
            .by_id
            .insert((ImportList::Vendor, entry.id), (entry.clone(), None, None));
        context.vendors.insert(name_key(&entry.name), entry);
    }
    for calibre in db::lists::calibres(&mut *conn, scope, None).await? {
        let entry = ListEntry {
            id: calibre.id,
            name: calibre.name,
        };
        context
            .by_id
            .insert((ImportList::Calibre, entry.id), (entry.clone(), None, None));
        for alias in &calibre.aliases {
            context.calibres.insert(name_key(alias), entry.clone());
            context.calibre_spellings.push((alias.clone(), entry.id));
        }
        context
            .calibre_spellings
            .push((entry.name.clone(), entry.id));
        context.calibres.insert(name_key(&entry.name), entry);
    }
    for place in db::lists::places(&mut *conn, scope, None).await? {
        let entry = ListEntry {
            id: place.id,
            name: place.name,
        };
        context
            .by_id
            .insert((ImportList::Place, entry.id), (entry.clone(), None, None));
        context.places.insert(name_key(&entry.name), entry);
    }
    for facility in db::lists::facilities(&mut *conn, scope, None).await? {
        let entry = ListEntry {
            id: facility.id,
            name: facility.name,
        };
        context.by_id.insert(
            (ImportList::Facility, entry.id),
            (entry.clone(), Some(facility.place_id), None),
        );
        context
            .facilities
            .insert((facility.place_id, name_key(&entry.name)), entry);
    }
    Ok(())
}

/// The weapons usage rows are matched with: items of kind `shooting` not in the trash
/// (disposed ones included: an old session names a weapon sold since).
async fn weapons(
    conn: &mut PgConnection,
    scope: InventoryId,
    context: &mut Context,
) -> Result<(), ApiError> {
    let rows = sqlx::query!(
        r#"SELECT i.id, m.name AS "maker?", i.model, i.label, i.serial_bidx
           FROM items i
           JOIN categories c ON c.id = i.category_id
           LEFT JOIN manufacturers m ON m.id = i.manufacturer_id
           WHERE i.inventory_id = $1 AND i.deleted_at IS NULL AND c.kind = 'shooting'
           ORDER BY i.created_at, i.id"#,
        scope.get(),
    )
    .fetch_all(&mut *conn)
    .await?;
    for row in rows {
        let mut name = String::new();
        if let Some(maker) = &row.maker {
            name.push_str(maker);
            name.push(' ');
        }
        name.push_str(&row.model);
        if let Some(label) = &row.label {
            name.push_str(" (");
            name.push_str(label);
            name.push(')');
        }
        context.weapons.push(crate::import::sessions::KnownWeapon {
            id: row.id,
            name,
            manufacturer_key: row.maker.as_deref().map(name_key),
            model_key: name_key(&row.model),
            serial_index: row
                .serial_bidx
                .and_then(|index| <[u8; 32]>::try_from(index.as_slice()).ok()),
            label: row.label.map(|label| label.to_lowercase()),
        });
    }
    Ok(())
}

/// The products with the numbers they gave, and the serial numbers of the items.
async fn ammo_context(
    conn: &mut PgConnection,
    scope: InventoryId,
    context: &mut Context,
) -> Result<(), ApiError> {
    let products = sqlx::query!(
        r#"SELECT t.id, t.manufacturer_id, t.calibre_id, t.name, t.name_key, t.next_box_no,
                  coalesce(array_agg(n.box_no) FILTER (WHERE n.box_no IS NOT NULL), '{}')
                    AS "numbers!"
           FROM ammo_types t LEFT JOIN ammo_box_numbers n ON n.ammo_type_id = t.id
           WHERE t.inventory_id = $1
           GROUP BY t.id"#,
        scope.get(),
    )
    .fetch_all(&mut *conn)
    .await?;
    for product in products {
        context.products.insert(
            (
                product.manufacturer_id,
                product.calibre_id,
                product.name_key,
            ),
            ExistingProduct {
                entry: ListEntry {
                    id: product.id,
                    name: product.name,
                },
                next_box_no: product.next_box_no,
                numbers: product.numbers.into_iter().collect(),
            },
        );
    }
    context.serials = sqlx::query_scalar!(
        r#"SELECT serial_bidx AS "serial_bidx!" FROM items
           WHERE inventory_id = $1 AND serial_bidx IS NOT NULL"#,
        scope.get(),
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .filter_map(|index| <[u8; 32]>::try_from(index.as_slice()).ok())
    .collect();
    Ok(())
}

/// The own labels of the items, and the fingerprints of the rows that batches not undone
/// imported.
async fn imported_before(
    conn: &mut PgConnection,
    scope: InventoryId,
    context: &mut Context,
) -> Result<(), ApiError> {
    context.labels = sqlx::query_scalar!(
        r#"SELECT lower(label) AS "label!" FROM items
           WHERE inventory_id = $1 AND label IS NOT NULL"#,
        scope.get(),
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .collect();
    let imported = sqlx::query!(
        r#"SELECT r.sheet_kind, r.fingerprint, count(*) AS "count!", max(r.occurrence) AS "max!"
           FROM import_rows r
           WHERE r.inventory_id = $1
           GROUP BY r.sheet_kind, r.fingerprint"#,
        scope.get(),
    )
    .fetch_all(&mut *conn)
    .await?;
    for row in imported {
        let kind = match row.sheet_kind.as_str() {
            "items" => SheetKind::Items,
            "ammo" => SheetKind::Ammo,
            "sessions" => SheetKind::Sessions,
            _ => continue,
        };
        let Ok(print) = <[u8; 32]>::try_from(row.fingerprint.as_slice()) else {
            continue;
        };
        context.imported.insert((kind, print), (row.count, row.max));
    }
    Ok(())
}

/// Writes the batch row; its summary follows with [`finish`].
pub async fn insert_batch(
    conn: &mut PgConnection,
    scope: InventoryId,
    file_name: &str,
    file_type: FileType,
) -> Result<Uuid, ApiError> {
    Ok(sqlx::query_scalar!(
        "INSERT INTO import_batches (inventory_id, file_name, file_type, summary)
         VALUES ($1, $2, $3, '{}') RETURNING id",
        scope.get(),
        file_name,
        file_type.as_str(),
    )
    .fetch_one(conn)
    .await?)
}

/// Creates the new list entries of a plan, in its order (categories before their
/// subcategories), each marked with the batch, and the aliases it records. The IDs of the new
/// entries, in their order.
#[allow(clippy::too_many_lines)] // one insert per list
pub async fn create_entries(
    conn: &mut PgConnection,
    scope: InventoryId,
    batch: Uuid,
    plan: &Plan,
) -> Result<Vec<Uuid>, ApiError> {
    let mut ids: Vec<Uuid> = Vec::with_capacity(plan.new_entries.len());
    for NewEntry {
        value,
        category_kind,
        vendor_kind,
    } in &plan.new_entries
    {
        let name = value.name.as_str();
        let key = name_key(name);
        let id = match value.list {
            ImportList::Category => {
                sqlx::query_scalar!(
                    "INSERT INTO categories (inventory_id, scope, name, name_key, kind, sort,
                                         import_batch_id)
                 VALUES ($1, 'item', $2, $3, $4, (SELECT coalesce(max(sort) + 1, 0)
                         FROM categories WHERE inventory_id = $1 AND scope = 'item'), $5)
                 RETURNING id",
                    scope.get(),
                    name,
                    key,
                    category_kind.unwrap_or(ItemKind::Other) as ItemKind,
                    batch,
                )
                .fetch_one(&mut *conn)
                .await?
            }
            ImportList::Subcategory => {
                let parent = value.parent.clone().unwrap_or_default();
                let category = match plan.resolved.get(&(ImportList::Category, None, parent)) {
                    Some(Resolved::Existing(id)) => *id,
                    Some(Resolved::New(n)) => *ids.get(*n).ok_or_else(|| {
                        ApiError::Internal("a subcategory before its category".into())
                    })?,
                    None => {
                        return Err(ApiError::Internal(
                            "a subcategory without its category".into(),
                        ));
                    }
                };
                sqlx::query_scalar!(
                    "INSERT INTO subcategories (inventory_id, category_id, name, name_key, sort,
                                                import_batch_id)
                     VALUES ($1, $2, $3, $4, (SELECT coalesce(max(sort) + 1, 0)
                             FROM subcategories WHERE category_id = $2), $5)
                     RETURNING id",
                    scope.get(),
                    category,
                    name,
                    key,
                    batch,
                )
                .fetch_one(&mut *conn)
                .await?
            }
            ImportList::Manufacturer => {
                sqlx::query_scalar!(
                    "INSERT INTO manufacturers (inventory_id, name, name_key, import_batch_id)
                 VALUES ($1, $2, $3, $4) RETURNING id",
                    scope.get(),
                    name,
                    key,
                    batch,
                )
                .fetch_one(&mut *conn)
                .await?
            }
            ImportList::Vendor => {
                sqlx::query_scalar!(
                    "INSERT INTO vendors (inventory_id, name, name_key, kind, import_batch_id)
                 VALUES ($1, $2, $3, $4, $5) RETURNING id",
                    scope.get(),
                    name,
                    key,
                    vendor_kind.unwrap_or(db::lists::VendorKind::Shop) as db::lists::VendorKind,
                    batch,
                )
                .fetch_one(&mut *conn)
                .await?
            }
            ImportList::Calibre => {
                sqlx::query_scalar!(
                    "INSERT INTO calibres (inventory_id, name, name_key, import_batch_id)
                 VALUES ($1, $2, $3, $4) RETURNING id",
                    scope.get(),
                    name,
                    key,
                    batch,
                )
                .fetch_one(&mut *conn)
                .await?
            }
            ImportList::AmmoCategory => {
                sqlx::query_scalar!(
                    "INSERT INTO categories (inventory_id, scope, name, name_key, reusable, sort,
                                             import_batch_id)
                     VALUES ($1, 'ammo', $2, $3, false, (SELECT coalesce(max(sort) + 1, 0)
                             FROM categories WHERE inventory_id = $1 AND scope = 'ammo'), $4)
                     RETURNING id",
                    scope.get(),
                    name,
                    key,
                    batch,
                )
                .fetch_one(&mut *conn)
                .await?
            }
            ImportList::Place => {
                sqlx::query_scalar!(
                    "INSERT INTO places (inventory_id, name, name_key, import_batch_id)
                     VALUES ($1, $2, $3, $4) RETURNING id",
                    scope.get(),
                    name,
                    key,
                    batch,
                )
                .fetch_one(&mut *conn)
                .await?
            }
            ImportList::Facility => {
                let parent = value.parent.clone().unwrap_or_default();
                let place = match plan.resolved.get(&(ImportList::Place, None, parent)) {
                    Some(Resolved::Existing(id)) => *id,
                    Some(Resolved::New(n)) => *ids
                        .get(*n)
                        .ok_or_else(|| ApiError::Internal("a facility before its place".into()))?,
                    None => {
                        return Err(ApiError::Internal("a facility without its place".into()));
                    }
                };
                sqlx::query_scalar!(
                    "INSERT INTO facilities (inventory_id, place_id, name, name_key,
                                             import_batch_id)
                     VALUES ($1, $2, $3, $4, $5) RETURNING id",
                    scope.get(),
                    place,
                    name,
                    key,
                    batch,
                )
                .fetch_one(&mut *conn)
                .await?
            }
        };
        ids.push(id);
    }
    for alias in &plan.aliases {
        sqlx::query!(
            "INSERT INTO calibre_aliases (inventory_id, calibre_id, alias, alias_key,
                                          import_batch_id)
             VALUES ($1, $2, $3, $4, $5)",
            scope.get(),
            alias.calibre,
            alias.alias,
            name_key(&alias.alias),
            batch,
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(ids)
}

/// Whether the rounds of the ammunition categories are used again, by ID (new ones: no).
pub async fn reusable_categories(
    conn: &mut PgConnection,
    scope: InventoryId,
) -> Result<HashMap<Uuid, bool>, ApiError> {
    Ok(sqlx::query!(
        r#"SELECT id, reusable AS "reusable!" FROM categories
           WHERE inventory_id = $1 AND scope = 'ammo'"#,
        scope.get(),
    )
    .fetch_all(conn)
    .await?
    .into_iter()
    .map(|row| (row.id, row.reusable))
    .collect())
}

/// Remembers a file row the batch imported.
pub async fn insert_row(
    conn: &mut PgConnection,
    scope: InventoryId,
    batch: Uuid,
    kind: SheetKind,
    fingerprint: &[u8; 32],
    occurrence: i32,
) -> Result<(), ApiError> {
    sqlx::query!(
        "INSERT INTO import_rows (inventory_id, batch_id, sheet_kind, fingerprint, occurrence)
         VALUES ($1, $2, $3, $4, $5)",
        scope.get(),
        batch,
        kind.as_str(),
        fingerprint.as_slice(),
        occurrence,
    )
    .execute(conn)
    .await?;
    Ok(())
}

/// What the batch created, counted in the database.
pub async fn created(
    conn: &mut PgConnection,
    scope: InventoryId,
    batch: Uuid,
) -> Result<(Created, i64), ApiError> {
    let row = sqlx::query!(
        r#"SELECT
             (SELECT count(*) FROM items WHERE inventory_id = $1 AND import_batch_id = $2)
               AS "items!",
             (SELECT count(*) FROM calibre_aliases WHERE inventory_id = $1
                AND import_batch_id = $2) AS "calibre_aliases!",
             (SELECT count(*) FROM ammo_types WHERE inventory_id = $1 AND import_batch_id = $2)
               AS "ammo_types!",
             (SELECT count(*) FROM purchases WHERE inventory_id = $1 AND import_batch_id = $2)
               AS "purchases!",
             (SELECT count(*) FROM ammo_boxes WHERE inventory_id = $1 AND import_batch_id = $2)
               AS "ammo_boxes!",
             (SELECT count(*) FROM ammo_movements WHERE inventory_id = $1
                AND import_batch_id = $2) AS "ammo_movements!",
             (SELECT count(*) FROM categories WHERE inventory_id = $1 AND import_batch_id = $2)
               AS "categories!",
             (SELECT count(*) FROM subcategories WHERE inventory_id = $1 AND import_batch_id = $2)
               AS "subcategories!",
             (SELECT count(*) FROM manufacturers WHERE inventory_id = $1 AND import_batch_id = $2)
               AS "manufacturers!",
             (SELECT count(*) FROM vendors WHERE inventory_id = $1 AND import_batch_id = $2)
               AS "vendors!",
             (SELECT count(*) FROM calibres WHERE inventory_id = $1 AND import_batch_id = $2)
               AS "calibres!",
             (SELECT count(*) FROM range_sessions WHERE inventory_id = $1
                AND import_batch_id = $2) AS "range_sessions!",
             (SELECT count(*) FROM session_lines l JOIN range_sessions s ON s.id = l.session_id
                WHERE s.inventory_id = $1 AND s.import_batch_id = $2) AS "session_lines!",
             (SELECT count(*) FROM places WHERE inventory_id = $1 AND import_batch_id = $2)
               AS "places!",
             (SELECT count(*) FROM facilities WHERE inventory_id = $1 AND import_batch_id = $2)
               AS "facilities!",
             (SELECT count(*) FROM items WHERE inventory_id = $1 AND import_batch_id = $2
                AND version <> 1)
             + (SELECT count(*) FROM categories WHERE inventory_id = $1 AND import_batch_id = $2
                AND version <> 1)
             + (SELECT count(*) FROM subcategories WHERE inventory_id = $1
                AND import_batch_id = $2 AND version <> 1)
             + (SELECT count(*) FROM manufacturers WHERE inventory_id = $1
                AND import_batch_id = $2 AND version <> 1)
             + (SELECT count(*) FROM vendors WHERE inventory_id = $1 AND import_batch_id = $2
                AND version <> 1)
             + (SELECT count(*) FROM calibres WHERE inventory_id = $1 AND import_batch_id = $2
                AND version <> 1)
             + (SELECT count(*) FROM ammo_types WHERE inventory_id = $1
                AND import_batch_id = $2 AND version <> 1)
             + (SELECT count(*) FROM purchases WHERE inventory_id = $1
                AND import_batch_id = $2 AND version <> 1)
             + (SELECT count(*) FROM ammo_boxes WHERE inventory_id = $1
                AND import_batch_id = $2 AND (version <> 1 OR deleted_at IS NOT NULL))
             + (SELECT count(*) FROM ammo_movements m JOIN ammo_boxes b ON b.id = m.box_id
                WHERE b.inventory_id = $1 AND b.import_batch_id = $2
                  AND m.import_batch_id IS DISTINCT FROM $2)
             + (SELECT count(*) FROM range_sessions WHERE inventory_id = $1
                AND import_batch_id = $2 AND (version <> 1 OR deleted_at IS NOT NULL))
             + (SELECT count(*) FROM places WHERE inventory_id = $1 AND import_batch_id = $2
                AND version <> 1)
             + (SELECT count(*) FROM facilities WHERE inventory_id = $1
                AND import_batch_id = $2 AND version <> 1)
               AS "changed!""#,
        scope.get(),
        batch,
    )
    .fetch_one(conn)
    .await?;
    Ok((
        Created {
            items: row.items,
            categories: row.categories,
            subcategories: row.subcategories,
            manufacturers: row.manufacturers,
            vendors: row.vendors,
            calibres: row.calibres,
            calibre_aliases: row.calibre_aliases,
            ammo_types: row.ammo_types,
            purchases: row.purchases,
            ammo_boxes: row.ammo_boxes,
            ammo_movements: row.ammo_movements,
            range_sessions: row.range_sessions,
            session_lines: row.session_lines,
            places: row.places,
            facilities: row.facilities,
        },
        row.changed,
    ))
}

/// Stores the summary of a batch.
pub async fn finish(
    conn: &mut PgConnection,
    scope: InventoryId,
    batch: Uuid,
    summary: &BatchSummary,
) -> Result<(), ApiError> {
    let summary = serde_json::to_value(summary).map_err(ApiError::internal)?;
    sqlx::query!(
        "UPDATE import_batches SET summary = $3 WHERE id = $1 AND inventory_id = $2",
        batch,
        scope.get(),
        summary,
    )
    .execute(conn)
    .await?;
    Ok(())
}

struct BatchRow {
    id: Uuid,
    file_name: String,
    file_type: String,
    created_at: OffsetDateTime,
    undone_at: Option<OffsetDateTime>,
    summary: serde_json::Value,
}

impl BatchRow {
    fn into_batch(self) -> Batch {
        Batch {
            id: self.id,
            file_name: self.file_name,
            file_type: if self.file_type == "csv" {
                FileType::Csv
            } else {
                FileType::Xlsx
            },
            created_at: self.created_at,
            undone_at: self.undone_at,
            summary: serde_json::from_value(self.summary).unwrap_or_default(),
        }
    }
}

/// The batches of the inventory, newest first; or the one with this ID.
pub async fn batches(
    conn: &mut PgConnection,
    scope: InventoryId,
    id: Option<Uuid>,
) -> Result<Vec<Batch>, ApiError> {
    let rows = sqlx::query_as!(
        BatchRow,
        "SELECT id, file_name, file_type, created_at, undone_at, summary FROM import_batches
         WHERE inventory_id = $1 AND ($2::uuid IS NULL OR id = $2)
         ORDER BY created_at DESC, id DESC",
        scope.get(),
        id,
    )
    .fetch_all(conn)
    .await?;
    Ok(rows.into_iter().map(BatchRow::into_batch).collect())
}

/// Undoes a batch in the caller's transaction: deletes exactly the rows it created and its
/// fingerprints, and marks it undone. Refused with `409 batch_changed`, nothing deleted, when a
/// row of it was changed (its `version`; a box also in the trash or with a movement booked
/// since), is gone (deleted, merged away), or is used by a row outside the batch (an item
/// assigned to it, an item, box or purchase line of another batch or typed by hand in one of
/// its list entries or products); `409 already_undone` the second time.
///
/// Box numbers: the products the batch created go with every number they gave; a box it added
/// to a product that was there before leaves its number given in that product (`next_box_no`
/// stays past it), so a later import or purchase never gives it again (M1.8).
#[allow(clippy::too_many_lines)] // one delete per table, in their order
pub async fn undo(
    conn: &mut PgConnection,
    scope: InventoryId,
    batch: Uuid,
) -> Result<Batch, ApiError> {
    let row = sqlx::query!(
        r#"SELECT undone_at, summary FROM import_batches
           WHERE id = $1 AND inventory_id = $2 FOR UPDATE"#,
        batch,
        scope.get(),
    )
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(ApiError::NotFound)?;
    if row.undone_at.is_some() {
        return Err(ApiError::Conflict("already_undone"));
    }
    let summary: BatchSummary = serde_json::from_value(row.summary).unwrap_or_default();
    let (now, changed) = created(&mut *conn, scope, batch).await?;
    if changed > 0 || now != summary.created {
        return Err(ApiError::Conflict("batch_changed"));
    }
    let in_use = |error: sqlx::Error| match &error {
        sqlx::Error::Database(db) if db.code().as_deref() == Some("23503") => {
            ApiError::Conflict("batch_changed")
        }
        _ => ApiError::from(error),
    };
    // The sessions first (their lines go with them: they name items, products, calibres,
    // places of the batch), then the boxes' movements (each recomputes its box), the boxes,
    // their purchases and products (with the numbers of those products).
    sqlx::query!(
        "DELETE FROM range_sessions WHERE inventory_id = $1 AND import_batch_id = $2",
        scope.get(),
        batch,
    )
    .execute(&mut *conn)
    .await
    .map_err(in_use)?;
    sqlx::query!(
        "DELETE FROM ammo_movements WHERE inventory_id = $1 AND import_batch_id = $2",
        scope.get(),
        batch,
    )
    .execute(&mut *conn)
    .await
    .map_err(in_use)?;
    sqlx::query!(
        "DELETE FROM ammo_boxes WHERE inventory_id = $1 AND import_batch_id = $2",
        scope.get(),
        batch,
    )
    .execute(&mut *conn)
    .await
    .map_err(in_use)?;
    sqlx::query!(
        "DELETE FROM purchases WHERE inventory_id = $1 AND import_batch_id = $2",
        scope.get(),
        batch,
    )
    .execute(&mut *conn)
    .await
    .map_err(in_use)?;
    sqlx::query!(
        "DELETE FROM ammo_types WHERE inventory_id = $1 AND import_batch_id = $2",
        scope.get(),
        batch,
    )
    .execute(&mut *conn)
    .await
    .map_err(in_use)?;
    sqlx::query!(
        "DELETE FROM items WHERE inventory_id = $1 AND import_batch_id = $2",
        scope.get(),
        batch,
    )
    .execute(&mut *conn)
    .await
    .map_err(in_use)?;
    sqlx::query!(
        "DELETE FROM calibre_aliases WHERE inventory_id = $1 AND import_batch_id = $2",
        scope.get(),
        batch,
    )
    .execute(&mut *conn)
    .await
    .map_err(in_use)?;
    sqlx::query!(
        "DELETE FROM subcategories WHERE inventory_id = $1 AND import_batch_id = $2",
        scope.get(),
        batch,
    )
    .execute(&mut *conn)
    .await
    .map_err(in_use)?;
    sqlx::query!(
        "DELETE FROM categories WHERE inventory_id = $1 AND import_batch_id = $2",
        scope.get(),
        batch,
    )
    .execute(&mut *conn)
    .await
    .map_err(in_use)?;
    sqlx::query!(
        "DELETE FROM manufacturers WHERE inventory_id = $1 AND import_batch_id = $2",
        scope.get(),
        batch,
    )
    .execute(&mut *conn)
    .await
    .map_err(in_use)?;
    sqlx::query!(
        "DELETE FROM vendors WHERE inventory_id = $1 AND import_batch_id = $2",
        scope.get(),
        batch,
    )
    .execute(&mut *conn)
    .await
    .map_err(in_use)?;
    sqlx::query!(
        "DELETE FROM calibres WHERE inventory_id = $1 AND import_batch_id = $2",
        scope.get(),
        batch,
    )
    .execute(&mut *conn)
    .await
    .map_err(in_use)?;
    sqlx::query!(
        "DELETE FROM facilities WHERE inventory_id = $1 AND import_batch_id = $2",
        scope.get(),
        batch,
    )
    .execute(&mut *conn)
    .await
    .map_err(in_use)?;
    sqlx::query!(
        "DELETE FROM places WHERE inventory_id = $1 AND import_batch_id = $2",
        scope.get(),
        batch,
    )
    .execute(&mut *conn)
    .await
    .map_err(in_use)?;
    sqlx::query!(
        "DELETE FROM import_rows WHERE inventory_id = $1 AND batch_id = $2",
        scope.get(),
        batch,
    )
    .execute(&mut *conn)
    .await?;
    sqlx::query!(
        "UPDATE import_batches SET undone_at = now() WHERE id = $1 AND inventory_id = $2",
        batch,
        scope.get(),
    )
    .execute(&mut *conn)
    .await?;
    batches(conn, scope, Some(batch))
        .await?
        .pop()
        .ok_or(ApiError::NotFound)
}

/// The IDs of a plan's list values after its new entries were created.
pub struct EntryIds<'a> {
    pub plan: &'a Plan,
    pub created: &'a [Uuid],
}

impl crate::import::items::Ids for EntryIds<'_> {
    fn id(&self, value: &crate::import::plan::ListRef) -> Result<Uuid, ApiError> {
        match self.plan.resolution(value)? {
            Resolved::Existing(id) => Ok(id),
            Resolved::New(n) => self
                .created
                .get(n)
                .copied()
                .ok_or_else(|| ApiError::Internal("a new list entry not created".into())),
        }
    }

    fn moved_to(&self, subcategory: &crate::import::plan::ListRef) -> Option<Uuid> {
        self.plan.moved_to(subcategory)
    }
}

/// The IDs of a commit: the list entries, the items of the item rows (by their row) and the
/// products of the boxes, for the usage rows.
pub struct WrittenIds<'a> {
    pub entries: EntryIds<'a>,
    pub items: HashMap<crate::import::ammo::RowRef, Uuid>,
    pub products: Vec<Uuid>,
}

impl crate::import::items::Ids for WrittenIds<'_> {
    fn id(&self, value: &crate::import::plan::ListRef) -> Result<Uuid, ApiError> {
        self.entries.id(value)
    }

    fn moved_to(&self, subcategory: &crate::import::plan::ListRef) -> Option<Uuid> {
        self.entries.moved_to(subcategory)
    }
}

impl crate::import::sessions::Written for WrittenIds<'_> {
    fn item(&self, at: crate::import::ammo::RowRef) -> Result<Uuid, ApiError> {
        self.items
            .get(&at)
            .copied()
            .ok_or_else(|| ApiError::Internal("a weapon of the import not written".into()))
    }

    fn product(&self, n: usize) -> Result<Uuid, ApiError> {
        self.products
            .get(n)
            .copied()
            .ok_or_else(|| ApiError::Internal("a product of the import not written".into()))
    }
}

/// Counts of a plan's sheets, for the summary.
#[must_use]
pub fn summary(plan: &Plan, created: Created) -> BatchSummary {
    BatchSummary {
        sheets: plan
            .preview
            .sheets
            .iter()
            .map(|sheet| SheetSummary {
                name: sheet.name.clone(),
                kind: sheet.kind,
                counts: sheet.counts,
            })
            .collect(),
        created,
    }
}
