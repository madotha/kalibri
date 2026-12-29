//! Import batches (M1.11): what the plan needs of the inventory, writing a batch, listing and
//! undoing batches. Every query takes the [`InventoryId`] of the session.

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
        plan::{Context, ImportList, ListEntry, NewEntry, Plan, Resolved, RowCounts},
    },
    lists::name_key,
};

/// The tables whose rows a batch creates, in the order undo deletes them. A table that gets
/// `import_batch_id` must be here and in [`undo`] (a test compares this list with the schema).
pub const BATCH_TABLES: &[&str] = &[
    "items",
    "subcategories",
    "categories",
    "manufacturers",
    "vendors",
    "calibres",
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
    for category in db::lists::categories(&mut *conn, scope, None).await? {
        let (CategoryScope::Item, Some(kind)) = (category.scope, category.kind) else {
            continue;
        };
        let entry = ListEntry {
            id: category.id,
            name: category.name,
        };
        context.by_id.insert(
            (ImportList::Category, entry.id),
            (entry.clone(), None, Some(kind)),
        );
        context
            .categories
            .insert(name_key(&entry.name), (entry, kind));
    }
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
        context
            .subcategories
            .insert((subcategory.category_id, name_key(&entry.name)), entry);
    }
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
        }
        context.calibres.insert(name_key(&entry.name), entry);
    }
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
            _ => continue,
        };
        let Ok(print) = <[u8; 32]>::try_from(row.fingerprint.as_slice()) else {
            continue;
        };
        context.imported.insert((kind, print), (row.count, row.max));
    }
    Ok(context)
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
/// subcategories), each marked with the batch. Their IDs, in the same order.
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
        };
        ids.push(id);
    }
    Ok(ids)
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
/// row of it was changed (its `version`), is gone (deleted, merged away), or is used by a row
/// outside the batch (an item assigned to it, an item of another batch or typed by hand in one
/// of its list entries); `409 already_undone` the second time.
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
    sqlx::query!(
        "DELETE FROM items WHERE inventory_id = $1 AND import_batch_id = $2",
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
