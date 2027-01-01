//! Items (M1.5): reading them as the API shows them, and their sealed class A values. Every
//! query takes the [`InventoryId`] of the session. Writes are in [`crate::api::items`].
//!
//! [`Item`] never carries a class A value, only whether one is there (`has_…`). The sealed
//! values are read by [`sealed`] alone, for the `/sensitive` route and for updates.

use serde::{Deserialize, Serialize};
use sqlx::PgExecutor;
use time::{Date, OffsetDateTime};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{access::InventoryId, db::lists::ItemKind};

/// Dates of the inventory (no time of day) as `YYYY-MM-DD`.
pub mod iso_date {
    use serde::{Deserialize, Deserializer, Serializer, de::Error as _, ser::Error as _};
    use time::{Date, format_description::BorrowedFormatItem, macros::format_description};

    const FORMAT: &[BorrowedFormatItem<'static>] = format_description!("[year]-[month]-[day]");

    pub fn serialize<S: Serializer>(date: &Date, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&date.format(FORMAT).map_err(S::Error::custom)?)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Date, D::Error> {
        let text = String::deserialize(deserializer)?;
        Date::parse(&text, FORMAT).map_err(|_| D::Error::custom("not a date (YYYY-MM-DD)"))
    }

    pub mod option {
        use serde::{Deserialize, Deserializer, Serializer};
        use time::Date;

        #[allow(clippy::ref_option)] // the signature serde's `with` expects
        pub fn serialize<S: Serializer>(
            date: &Option<Date>,
            serializer: S,
        ) -> Result<S::Ok, S::Error> {
            match date {
                Some(date) => super::serialize(date, serializer),
                None => serializer.serialize_none(),
            }
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(
            deserializer: D,
        ) -> Result<Option<Date>, D::Error> {
            #[derive(Deserialize)]
            struct Wrapped(#[serde(with = "super")] Date);
            Ok(Option::<Wrapped>::deserialize(deserializer)?.map(|Wrapped(date)| date))
        }
    }
}

/// `own` (default) or `borrowed` (Leihwaffe: in sessions like an own item, left out of every
/// count and value total).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::Type,
)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum Ownership {
    #[default]
    Own,
    Borrowed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum Condition {
    New,
    Used,
}

/// `disposed`: archived with its disposal record, hidden from pickers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum ItemStatus {
    Active,
    Disposed,
}

/// How an item left the inventory. `returned` only for a borrowed item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum DisposalKind {
    Sold,
    Given,
    Returned,
    HandedIn,
    Destroyed,
    Lost,
    Stolen,
}

/// The disposal of an item, without its class A values (buyer, remark).
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Disposal {
    pub kind: DisposalKind,
    #[serde(with = "iso_date")]
    #[schema(value_type = String, format = Date)]
    pub date: Date,
    pub price_rappen: Option<i64>,
    pub has_buyer: bool,
    pub has_note: bool,
}

/// The assignment of an accessory to a weapon, as it is now.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Mount {
    /// The weapon.
    pub host_id: Uuid,
    #[serde(with = "iso_date")]
    #[schema(value_type = String, format = Date)]
    pub mounted_on: Date,
    pub note: Option<String>,
}

/// An item as lists and details show it. Class A (serial number, notes, lender, buyer and
/// remark of a disposal) is never part of it: `has_…` only says whether a value is stored.
#[allow(clippy::struct_excessive_bools)] // flags of the answer, not states of a machine
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Item {
    pub id: Uuid,
    pub category_id: Uuid,
    /// The category's kind: what the app does with the item.
    pub kind: ItemKind,
    pub subcategory_id: Option<Uuid>,
    pub manufacturer_id: Option<Uuid>,
    pub model: String,
    pub description: Option<String>,
    /// Own short code, unique per inventory.
    pub label: Option<String>,
    pub quantity: i32,
    /// The primary calibre first.
    pub calibre_ids: Vec<Uuid>,
    pub ownership: Ownership,
    pub has_serial_number: bool,
    /// Other items of the inventory with the same serial number (compared through its keyed
    /// hash, after normalising): a hint, not an error.
    pub serial_duplicates: Vec<Uuid>,
    pub has_notes: bool,
    pub has_lender: bool,
    pub list_price_rappen: Option<i64>,
    pub paid_price_rappen: Option<i64>,
    /// For a borrowed item: since when.
    #[serde(with = "iso_date::option")]
    #[schema(value_type = Option<String>, format = Date)]
    pub purchase_date: Option<Date>,
    pub vendor_id: Option<Uuid>,
    pub purchase_url: Option<String>,
    pub article_no: Option<String>,
    pub condition: Option<Condition>,
    /// Known shots before the app.
    pub round_count_start: i32,
    /// "Vorgeschichte unbekannt".
    pub history_unknown: bool,
    /// "Zu ergänzen": created by an import from a usage row with only what that row says;
    /// cleared when the item is saved.
    pub to_complete: bool,
    /// Known shots: the starting value and the shots of its sessions (not those in the trash).
    /// For an accessory: the shots of the weapons it was on, while it was on them.
    pub round_count: i64,
    /// One of those sessions has a line marked "approximately".
    pub rounds_approximate: bool,
    /// Date of the newest session that names it (an accessory: that counts for it).
    #[serde(with = "iso_date::option")]
    #[schema(value_type = Option<String>, format = Date)]
    pub last_used: Option<Date>,
    /// Default amount for "Material bereitstellen / Reinigung" at an event.
    pub prep_rate_rappen: Option<i64>,
    pub status: ItemStatus,
    pub disposal: Option<Disposal>,
    /// For an accessory: the weapon it is assigned to now.
    pub mount: Option<Mount>,
    /// For a weapon: how many accessories are assigned to it now.
    pub accessory_count: i64,
    /// Only for an item in the trash: since when (it is gone for good 30 days later).
    #[serde(with = "time::serde::rfc3339::option")]
    pub deleted_at: Option<OffsetDateTime>,
    pub version: i32,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
}

/// The status filter of the list: pickers ask for the default, so a disposed item is never
/// offered by mistake.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum StatusFilter {
    #[default]
    Active,
    Disposed,
    All,
}

/// What `GET /items` shows.
#[derive(Debug, Default, Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct ItemFilter {
    /// Part of the manufacturer, model, description or own label (any case). Never searches
    /// the sensitive fields: a full serial number is found by `POST /items/serial-search`.
    pub q: Option<String>,
    pub category_id: Option<Uuid>,
    pub subcategory_id: Option<Uuid>,
    /// Items with this calibre (primary or not).
    pub calibre_id: Option<Uuid>,
    /// The kind of the item's category (a picker of weapons asks for `shooting`).
    pub kind: Option<ItemKind>,
    /// `active` (default), `disposed` or `all`.
    pub status: Option<StatusFilter>,
    pub ownership: Option<Ownership>,
    /// `true`: only accessories that are not assigned to a weapon (with `status` left out,
    /// the open task "Zubehör zuordnen").
    pub unassigned: Option<bool>,
    /// `true`: only items "zu ergänzen" (made by an import of usage rows, not saved since).
    pub to_complete: Option<bool>,
}

/// Which rows [`select`] reads.
#[derive(Debug, Default)]
pub struct Selection<'a> {
    /// One item.
    pub id: Option<Uuid>,
    /// Items in the trash (not older than 30 days) instead of live ones.
    pub trash: bool,
    pub filter: Option<&'a ItemFilter>,
    /// The accessories assigned to this weapon now.
    pub host: Option<Uuid>,
}

/// `pattern` for ILIKE: the text anywhere, `%`, `_` and `\` taken literally.
fn contains_pattern(text: &str) -> String {
    let mut pattern = String::with_capacity(text.len() + 2);
    pattern.push('%');
    for c in text.chars() {
        if matches!(c, '%' | '_' | '\\') {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    pattern.push('%');
    pattern
}

/// A row of [`select`], before the disposal is put together.
#[allow(clippy::struct_excessive_bools)]
struct Row {
    id: Uuid,
    category_id: Uuid,
    kind: ItemKind,
    subcategory_id: Option<Uuid>,
    manufacturer_id: Option<Uuid>,
    model: String,
    description: Option<String>,
    label: Option<String>,
    quantity: i32,
    calibre_ids: Vec<Uuid>,
    ownership: Ownership,
    has_serial_number: bool,
    serial_duplicates: Vec<Uuid>,
    has_notes: bool,
    has_lender: bool,
    list_price_rappen: Option<i64>,
    paid_price_rappen: Option<i64>,
    purchase_date: Option<Date>,
    vendor_id: Option<Uuid>,
    purchase_url: Option<String>,
    article_no: Option<String>,
    condition: Option<Condition>,
    round_count_start: i32,
    history_unknown: bool,
    to_complete: bool,
    round_count: i64,
    rounds_approximate: bool,
    last_used: Option<Date>,
    prep_rate_rappen: Option<i64>,
    status: ItemStatus,
    disposal_kind: Option<DisposalKind>,
    disposal_date: Option<Date>,
    disposal_price_rappen: Option<i64>,
    has_disposal_buyer: bool,
    has_disposal_note: bool,
    mount_host_id: Option<Uuid>,
    mounted_on: Option<Date>,
    mount_note: Option<String>,
    accessory_count: i64,
    deleted_at: Option<OffsetDateTime>,
    version: i32,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

impl From<Row> for Item {
    fn from(row: Row) -> Self {
        Self {
            id: row.id,
            category_id: row.category_id,
            kind: row.kind,
            subcategory_id: row.subcategory_id,
            manufacturer_id: row.manufacturer_id,
            model: row.model,
            description: row.description,
            label: row.label,
            quantity: row.quantity,
            calibre_ids: row.calibre_ids,
            ownership: row.ownership,
            has_serial_number: row.has_serial_number,
            serial_duplicates: row.serial_duplicates,
            has_notes: row.has_notes,
            has_lender: row.has_lender,
            list_price_rappen: row.list_price_rappen,
            paid_price_rappen: row.paid_price_rappen,
            purchase_date: row.purchase_date,
            vendor_id: row.vendor_id,
            purchase_url: row.purchase_url,
            article_no: row.article_no,
            condition: row.condition,
            round_count_start: row.round_count_start,
            history_unknown: row.history_unknown,
            to_complete: row.to_complete,
            round_count: row.round_count,
            rounds_approximate: row.rounds_approximate,
            last_used: row.last_used,
            prep_rate_rappen: row.prep_rate_rappen,
            status: row.status,
            disposal: row
                .disposal_kind
                .zip(row.disposal_date)
                .map(|(kind, date)| Disposal {
                    kind,
                    date,
                    price_rappen: row.disposal_price_rappen,
                    has_buyer: row.has_disposal_buyer,
                    has_note: row.has_disposal_note,
                }),
            mount: row
                .mount_host_id
                .zip(row.mounted_on)
                .map(|(host_id, mounted_on)| Mount {
                    host_id,
                    mounted_on,
                    note: row.mount_note,
                }),
            accessory_count: row.accessory_count,
            deleted_at: row.deleted_at,
            version: row.version,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

/// Items of the inventory as the API shows them, by manufacturer and model (the trash: the
/// last deleted first).
#[allow(clippy::too_many_lines)] // one query and the bindings of its filter
pub async fn select(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    selection: &Selection<'_>,
) -> Result<Vec<Item>, sqlx::Error> {
    let filter = selection.filter;
    let q = filter
        .and_then(|f| f.q.as_deref())
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map(contains_pattern);
    let status = match filter.map(|f| f.status.unwrap_or_default()) {
        Some(StatusFilter::Active) => Some(ItemStatus::Active),
        Some(StatusFilter::Disposed) => Some(ItemStatus::Disposed),
        Some(StatusFilter::All) | None => None,
    };
    let rows = sqlx::query_as!(
        Row,
        r#"SELECT i.id, i.category_id, c.kind AS "kind!: ItemKind", i.subcategory_id,
                  i.manufacturer_id, i.model, i.description, i.label, i.quantity,
                  ARRAY(SELECT x.calibre_id FROM item_calibres x
                        JOIN calibres k ON k.id = x.calibre_id
                        WHERE x.item_id = i.id
                        ORDER BY x.is_primary DESC, k.name_key) AS "calibre_ids!",
                  i.ownership AS "ownership: Ownership",
                  i.serial_number_enc IS NOT NULL AS "has_serial_number!",
                  ARRAY(SELECT o.id FROM items o
                        WHERE o.inventory_id = i.inventory_id AND o.serial_bidx = i.serial_bidx
                          AND o.id <> i.id AND o.deleted_at IS NULL
                        ORDER BY o.id) AS "serial_duplicates!",
                  i.notes_enc IS NOT NULL AS "has_notes!",
                  i.lender_enc IS NOT NULL AS "has_lender!",
                  i.list_price_rappen, i.paid_price_rappen, i.purchase_date, i.vendor_id,
                  i.purchase_url, i.article_no, i.condition AS "condition: Condition",
                  i.round_count_start, i.history_unknown, i.to_complete, i.prep_rate_rappen,
                  CASE WHEN c.kind = 'accessory' THEN 0 ELSE i.round_count_start END
                      + u.shots AS "round_count!",
                  u.approximate AS "rounds_approximate!", u.last_used AS "last_used?",
                  i.status AS "status: ItemStatus",
                  i.disposal_kind AS "disposal_kind: DisposalKind", i.disposal_date,
                  i.disposal_price_rappen,
                  i.disposal_buyer_enc IS NOT NULL AS "has_disposal_buyer!",
                  i.disposal_note_enc IS NOT NULL AS "has_disposal_note!",
                  mo.host_item_id AS "mount_host_id?", mo.mounted_on AS "mounted_on?",
                  mo.note AS "mount_note?",
                  (SELECT count(*) FROM mounts x
                   JOIN items a ON a.id = x.accessory_item_id AND a.deleted_at IS NULL
                   WHERE x.host_item_id = i.id AND x.removed_on IS NULL) AS "accessory_count!",
                  i.deleted_at, i.version, i.created_at, i.updated_at
           FROM items i
           JOIN categories c ON c.id = i.category_id
           LEFT JOIN manufacturers m ON m.id = i.manufacturer_id
           LEFT JOIN LATERAL (
               SELECT x.host_item_id, x.mounted_on, x.note FROM mounts x
               JOIN items h ON h.id = x.host_item_id AND h.deleted_at IS NULL
               WHERE x.accessory_item_id = i.id AND x.removed_on IS NULL
           ) mo ON true
           CROSS JOIN LATERAL (
               SELECT coalesce(sum(x.shots), 0)::bigint AS shots,
                      coalesce(bool_or(x.approximate), false) AS approximate,
                      max(x.date) AS last_used
               FROM (SELECT l.shots, l.approximate, s.date
                     FROM session_lines l
                     JOIN range_sessions s ON s.id = l.session_id AND s.deleted_at IS NULL
                     WHERE l.item_id = i.id AND l.inventory_id = i.inventory_id
                     UNION ALL
                     SELECT a.shots, a.approximate, a.date FROM mounted_lines a
                     WHERE a.accessory_item_id = i.id AND a.inventory_id = i.inventory_id) x
           ) u
           WHERE i.inventory_id = $1
             AND ($2::uuid IS NULL OR i.id = $2)
             AND CASE WHEN $3 THEN i.deleted_at > now() - interval '30 days'
                      ELSE i.deleted_at IS NULL END
             AND ($4::text IS NULL OR m.name ILIKE $4 OR i.model ILIKE $4
                  OR i.description ILIKE $4 OR i.label ILIKE $4)
             AND ($5::uuid IS NULL OR i.category_id = $5)
             AND ($6::uuid IS NULL OR i.subcategory_id = $6)
             AND ($7::uuid IS NULL OR EXISTS (SELECT 1 FROM item_calibres x
                                              WHERE x.item_id = i.id AND x.calibre_id = $7))
             AND ($8::text IS NULL OR c.kind = $8)
             AND ($9::text IS NULL OR i.status = $9)
             AND ($10::text IS NULL OR i.ownership = $10)
             AND (NOT $11 OR (c.kind = 'accessory' AND mo.host_item_id IS NULL))
             AND ($12::uuid IS NULL OR mo.host_item_id = $12)
             AND (NOT $13 OR i.to_complete)
           ORDER BY CASE WHEN $3 THEN i.deleted_at END DESC,
                    lower(coalesce(m.name, '')), lower(i.model), i.id"#,
        scope.get(),
        selection.id,
        selection.trash,
        q,
        filter.and_then(|f| f.category_id),
        filter.and_then(|f| f.subcategory_id),
        filter.and_then(|f| f.calibre_id),
        filter.and_then(|f| f.kind) as Option<ItemKind>,
        status as Option<ItemStatus>,
        filter.and_then(|f| f.ownership) as Option<Ownership>,
        filter.and_then(|f| f.unassigned).unwrap_or(false),
        selection.host,
        filter.and_then(|f| f.to_complete).unwrap_or(false),
    )
    .fetch_all(executor)
    .await?;
    Ok(rows.into_iter().map(Item::from).collect())
}

/// One live item (not in the trash).
pub async fn one(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    id: Uuid,
) -> Result<Option<Item>, sqlx::Error> {
    let selection = Selection {
        id: Some(id),
        ..Selection::default()
    };
    Ok(select(executor, scope, &selection)
        .await?
        .into_iter()
        .next())
}

/// The sealed class A values of a live item, and the hash of its serial number.
#[derive(Default)]
pub struct Sealed {
    pub serial_number: Option<Vec<u8>>,
    pub serial_bidx: Option<Vec<u8>>,
    pub notes: Option<Vec<u8>>,
    pub lender: Option<Vec<u8>>,
    pub disposal_buyer: Option<Vec<u8>>,
    pub disposal_note: Option<Vec<u8>>,
}

impl std::fmt::Debug for Sealed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Sealed([redacted])")
    }
}

/// The sealed values of a live item of the inventory. Writes read them under the
/// inventory's lock ([`crate::db::lists::locked`]), which every write of items takes.
pub async fn sealed(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    id: Uuid,
) -> Result<Option<Sealed>, sqlx::Error> {
    sqlx::query_as!(
        Sealed,
        "SELECT serial_number_enc AS serial_number, serial_bidx, notes_enc AS notes,
                lender_enc AS lender, disposal_buyer_enc AS disposal_buyer,
                disposal_note_enc AS disposal_note
         FROM items WHERE id = $1 AND inventory_id = $2 AND deleted_at IS NULL",
        id,
        scope.get(),
    )
    .fetch_optional(executor)
    .await
}

/// Live items of the inventory whose serial number has this keyed hash.
pub async fn with_serial_index(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
    index: &[u8],
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT id FROM items
         WHERE inventory_id = $1 AND serial_bidx = $2 AND deleted_at IS NULL ORDER BY id",
        scope.get(),
        index,
    )
    .fetch_all(executor)
    .await
}

/// Deletes for good what has been in the trash for more than 30 days (there is no job runner
/// yet: it runs whenever an item goes to the trash); an item that session lines name stays.
/// Returns how many went.
pub async fn purge_trash(
    executor: impl PgExecutor<'_>,
    scope: InventoryId,
) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query!(
        "DELETE FROM items i
         WHERE i.inventory_id = $1 AND i.deleted_at <= now() - interval '30 days'
           AND NOT EXISTS (SELECT 1 FROM session_lines l WHERE l.item_id = i.id)",
        scope.get(),
    )
    .execute(executor)
    .await?
    .rows_affected())
}

#[cfg(test)]
mod tests {
    use super::contains_pattern;

    #[test]
    fn search_text_is_taken_literally() {
        assert_eq!(contains_pattern("G19"), "%G19%");
        assert_eq!(contains_pattern("50%_a\\b"), "%50\\%\\_a\\\\b%");
    }
}
