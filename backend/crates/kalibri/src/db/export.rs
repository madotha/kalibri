//! Everything of one inventory, read for an export (M1.10): the rows as they are stored, the
//! trash included, in one read-only snapshot. Every query filters by the session's
//! [`InventoryId`]. The sealed class A values of the items are read only when the export asks
//! for them; otherwise they never leave the database.
//!
//! These types are the documented format of the JSON export (`ExportDocument` in
//! `backend/openapi.json`): the rows of the database without `inventory_id`, versions and
//! name keys. Class A values are added by the route, opened with the data key.

use serde::Serialize;
use sqlx::PgConnection;
use time::{Date, OffsetDateTime};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::InventoryId,
    db::{
        self,
        ammo::MovementReason,
        events::{CostSection, CostSplit, EventStatus, SettlementView},
        items::{Condition, DisposalKind, ItemStatus, Ownership, Sealed, iso_date},
        lists::Lists,
        range_sessions::ChosenBox,
    },
};

/// An item as stored, class A left out (the route adds `sensitive` when asked).
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExportItem {
    pub id: Uuid,
    pub category_id: Uuid,
    pub subcategory_id: Option<Uuid>,
    pub manufacturer_id: Option<Uuid>,
    pub model: String,
    pub description: Option<String>,
    pub label: Option<String>,
    pub quantity: i32,
    /// The primary calibre first.
    pub calibre_ids: Vec<Uuid>,
    pub ownership: Ownership,
    pub list_price_rappen: Option<i64>,
    pub paid_price_rappen: Option<i64>,
    #[serde(with = "iso_date::option")]
    #[schema(value_type = Option<String>, format = Date)]
    pub purchase_date: Option<Date>,
    pub vendor_id: Option<Uuid>,
    pub purchase_id: Option<Uuid>,
    pub purchase_url: Option<String>,
    pub article_no: Option<String>,
    pub condition: Option<Condition>,
    pub round_count_start: i32,
    pub history_unknown: bool,
    /// Created by an import from a usage row ("zu ergänzen") and not saved since.
    pub to_complete: bool,
    pub prep_rate_rappen: Option<i64>,
    pub status: ItemStatus,
    pub disposal_kind: Option<DisposalKind>,
    #[serde(with = "iso_date::option")]
    #[schema(value_type = Option<String>, format = Date)]
    pub disposal_date: Option<Date>,
    pub disposal_price_rappen: Option<i64>,
    /// The class A values, only in an export with the sensitive fields.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sensitive: Option<ItemSecrets>,
    /// Set for an item in the trash.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub deleted_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub updated_at: OffsetDateTime,
}

/// The class A values of an item, in clear (an export with the sensitive fields only).
/// `null`: no value. A value that does not open with the data key is `null` and named in
/// `unreadable`.
#[derive(Clone, Default, Serialize, ToSchema)]
pub struct ItemSecrets {
    pub serial_number: Option<String>,
    pub notes: Option<String>,
    pub lender: Option<String>,
    pub disposal_buyer: Option<String>,
    pub disposal_note: Option<String>,
    /// The fields whose stored value could not be opened (`serial_number`, `notes`, …).
    pub unreadable: Vec<String>,
}

impl std::fmt::Debug for ItemSecrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ItemSecrets([redacted])")
    }
}

/// The assignment of an accessory to a weapon, ended ones included.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExportMount {
    pub id: Uuid,
    pub accessory_item_id: Uuid,
    pub host_item_id: Uuid,
    #[serde(with = "iso_date")]
    #[schema(value_type = String, format = Date)]
    pub mounted_on: Date,
    #[serde(with = "iso_date::option")]
    #[schema(value_type = Option<String>, format = Date)]
    pub removed_on: Option<Date>,
    /// The item whose disposal ended it.
    pub ended_by_disposal_of: Option<Uuid>,
    pub note: Option<String>,
}

/// A product (Munitionssorte).
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExportAmmoType {
    pub id: Uuid,
    pub category_id: Uuid,
    pub calibre_id: Uuid,
    pub manufacturer_id: Uuid,
    pub name: String,
    pub bullet_weight_tenths_gr: Option<i32>,
    pub bullet_kind: Option<String>,
    /// The number the next box gets.
    pub next_box_no: i32,
    /// Every number the product has given, also to boxes deleted for good since.
    pub given_box_numbers: Vec<i32>,
    pub default_rounds: Option<i32>,
    pub default_price_rappen: Option<i64>,
    pub default_vendor_id: Option<Uuid>,
    pub article_no: Option<String>,
    pub url: Option<String>,
    pub reusable: bool,
    pub hidden: bool,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExportPurchase {
    pub id: Uuid,
    #[serde(with = "iso_date")]
    #[schema(value_type = String, format = Date)]
    pub date: Date,
    pub vendor_id: Option<Uuid>,
    pub shipping_rappen: Option<i64>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExportBox {
    pub id: Uuid,
    pub ammo_type_id: Uuid,
    pub box_no: i32,
    pub purchase_id: Uuid,
    pub rounds_initial: i32,
    pub rounds_remaining: i32,
    pub price_rappen: Option<i64>,
    pub lot_no: Option<String>,
    pub article_no: Option<String>,
    pub url: Option<String>,
    pub note: Option<String>,
    #[serde(with = "iso_date::option")]
    #[schema(value_type = Option<String>, format = Date)]
    pub opened_on: Option<Date>,
    #[serde(with = "iso_date::option")]
    #[schema(value_type = Option<String>, format = Date)]
    pub emptied_on: Option<Date>,
    /// Set for a box in the trash.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub deleted_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
}

/// One entry of the ledger.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExportMovement {
    pub id: Uuid,
    pub box_id: Uuid,
    /// Signed: negative takes rounds out, positive puts them back.
    pub rounds: i32,
    pub reason: MovementReason,
    #[serde(with = "iso_date")]
    #[schema(value_type = String, format = Date)]
    pub date: Date,
    pub note: Option<String>,
    /// The session line of a `session` movement.
    pub session_line_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
}

/// A shooting session (its lines are in `session_lines`).
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExportSession {
    pub id: Uuid,
    #[serde(with = "iso_date")]
    #[schema(value_type = String, format = Date)]
    pub date: Date,
    pub place_id: Option<Uuid>,
    pub facility_id: Option<Uuid>,
    pub note: Option<String>,
    /// A session of the past (imported): its lines book no stock.
    pub history: bool,
    /// The event the session belongs to (since 0.4.0).
    pub event_id: Option<Uuid>,
    /// Set for a session in the trash (its movements are gone until it is restored).
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub deleted_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
}

/// A line of a session; its movements name it with `session_line_id`.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExportSessionLine {
    pub id: Uuid,
    pub session_id: Uuid,
    /// The order within the session, from 0.
    pub sort: i32,
    pub item_id: Option<Uuid>,
    pub foreign_weapon: Option<String>,
    pub ammo_type_id: Option<Uuid>,
    pub foreign_ammo: Option<String>,
    pub foreign_calibre_id: Option<Uuid>,
    pub shots: i32,
    /// Rounds that did not fire or could not be used (part of `consumed`, not of `shots`).
    pub defective: i32,
    /// Why they failed; empty: unknown.
    pub defect_cause: Option<String>,
    pub consumed: i32,
    pub approximate: bool,
    pub books_stock: bool,
    pub unallocated: i32,
    /// The boxes the user chose; empty: the app chose.
    pub chosen_boxes: Vec<ChosenBox>,
    pub note: Option<String>,
    /// Who shot it, in a session of an event (since 0.4.0).
    pub participant_id: Option<Uuid>,
    /// The price of foreign ammunition, for the settlement.
    pub foreign_price_rappen: Option<i64>,
}

/// An event (Anlass, since 0.4.0); its sessions are those with its `event_id`.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExportEvent {
    pub id: Uuid,
    pub name: String,
    #[serde(with = "iso_date")]
    #[schema(value_type = String, format = Date)]
    pub date: Date,
    pub place_id: Option<Uuid>,
    pub facility_id: Option<Uuid>,
    pub note: Option<String>,
    pub status: EventStatus,
    /// "Mich einbeziehen".
    pub prep_include_self: bool,
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub finalised_at: Option<OffsetDateTime>,
    /// The settlement of a final event as it was frozen (stored as is); `null` for a draft,
    /// whose settlement is calculated from the rows.
    #[schema(value_type = Option<SettlementView>)]
    pub snapshot: Option<serde_json::Value>,
    /// Set for an event in the trash.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub deleted_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
}

/// A participant of an event: a name typed for that event.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExportParticipant {
    pub id: Uuid,
    pub event_id: Uuid,
    /// `null` for the user ("Ich").
    pub name: Option<String>,
    pub is_self: bool,
    /// "bezahlt".
    #[serde(with = "iso_date::option")]
    #[schema(value_type = Option<String>, format = Date)]
    pub paid_on: Option<Date>,
    /// The order within the event, from 0.
    pub sort: i32,
}

/// The preparation amount of a weapon used at an event.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExportPrepRate {
    pub event_id: Uuid,
    pub item_id: Uuid,
    pub rate_rappen: i64,
}

/// A cost line of an event; who shares it is in `cost_shares`.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExportCostLine {
    pub id: Uuid,
    pub event_id: Uuid,
    pub section: CostSection,
    pub description: String,
    /// Thousandths (1.5 h is 1500).
    pub quantity_milli: i64,
    pub unit_price_rappen: i64,
    pub total_rappen: i64,
    pub split: CostSplit,
    /// The order within the event, from 0.
    pub sort: i32,
}

/// A participant's part in a cost line: ticked (`equal`) or the typed amount (`direct`).
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExportCostShare {
    pub event_id: Uuid,
    pub line_id: Uuid,
    pub participant_id: Uuid,
    pub included: bool,
    pub amount_rappen: Option<i64>,
}

/// A price typed for one event for a box.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExportBoxPrice {
    pub event_id: Uuid,
    pub box_id: Uuid,
    pub price_rappen: i64,
}

/// The events of an inventory with their rows, the trash included.
#[derive(Debug)]
pub struct Events {
    pub events: Vec<ExportEvent>,
    pub participants: Vec<ExportParticipant>,
    pub prep_rates: Vec<ExportPrepRate>,
    pub cost_lines: Vec<ExportCostLine>,
    pub cost_shares: Vec<ExportCostShare>,
    pub box_prices: Vec<ExportBoxPrice>,
}

/// Everything of an inventory, as read for one export.
#[derive(Debug)]
pub struct Contents {
    /// The language of the owner's account (else the instance's): names the columns.
    pub language: String,
    pub lists: Lists,
    /// Each item with its sealed values (empty unless asked for).
    pub items: Vec<(ExportItem, Sealed)>,
    pub mounts: Vec<ExportMount>,
    pub ammo_types: Vec<ExportAmmoType>,
    pub purchases: Vec<ExportPurchase>,
    pub boxes: Vec<ExportBox>,
    pub movements: Vec<ExportMovement>,
    pub sessions: Vec<ExportSession>,
    pub session_lines: Vec<ExportSessionLine>,
    pub events: Events,
}

struct LineRow {
    id: Uuid,
    session_id: Uuid,
    sort: i32,
    item_id: Option<Uuid>,
    foreign_weapon: Option<String>,
    ammo_type_id: Option<Uuid>,
    foreign_ammo: Option<String>,
    foreign_calibre_id: Option<Uuid>,
    shots: i32,
    defective: i32,
    defect_cause: Option<String>,
    consumed: i32,
    approximate: bool,
    books_stock: bool,
    unallocated: i32,
    chosen_box_ids: Vec<Uuid>,
    chosen_rounds: Vec<i32>,
    note: Option<String>,
    participant_id: Option<Uuid>,
    foreign_price_rappen: Option<i64>,
}

struct ItemRow {
    id: Uuid,
    category_id: Uuid,
    subcategory_id: Option<Uuid>,
    manufacturer_id: Option<Uuid>,
    model: String,
    description: Option<String>,
    label: Option<String>,
    quantity: i32,
    calibre_ids: Vec<Uuid>,
    ownership: Ownership,
    list_price_rappen: Option<i64>,
    paid_price_rappen: Option<i64>,
    purchase_date: Option<Date>,
    vendor_id: Option<Uuid>,
    purchase_id: Option<Uuid>,
    purchase_url: Option<String>,
    article_no: Option<String>,
    condition: Option<Condition>,
    round_count_start: i32,
    history_unknown: bool,
    to_complete: bool,
    prep_rate_rappen: Option<i64>,
    status: ItemStatus,
    disposal_kind: Option<DisposalKind>,
    disposal_date: Option<Date>,
    disposal_price_rappen: Option<i64>,
    deleted_at: Option<OffsetDateTime>,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
    serial_number: Option<Vec<u8>>,
    notes: Option<Vec<u8>>,
    lender: Option<Vec<u8>>,
    disposal_buyer: Option<Vec<u8>>,
    disposal_note: Option<Vec<u8>>,
}

impl From<ItemRow> for (ExportItem, Sealed) {
    fn from(row: ItemRow) -> Self {
        let sealed = Sealed {
            serial_number: row.serial_number,
            serial_bidx: None,
            notes: row.notes,
            lender: row.lender,
            disposal_buyer: row.disposal_buyer,
            disposal_note: row.disposal_note,
        };
        let item = ExportItem {
            id: row.id,
            category_id: row.category_id,
            subcategory_id: row.subcategory_id,
            manufacturer_id: row.manufacturer_id,
            model: row.model,
            description: row.description,
            label: row.label,
            quantity: row.quantity,
            calibre_ids: row.calibre_ids,
            ownership: row.ownership,
            list_price_rappen: row.list_price_rappen,
            paid_price_rappen: row.paid_price_rappen,
            purchase_date: row.purchase_date,
            vendor_id: row.vendor_id,
            purchase_id: row.purchase_id,
            purchase_url: row.purchase_url,
            article_no: row.article_no,
            condition: row.condition,
            round_count_start: row.round_count_start,
            history_unknown: row.history_unknown,
            to_complete: row.to_complete,
            prep_rate_rappen: row.prep_rate_rappen,
            status: row.status,
            disposal_kind: row.disposal_kind,
            disposal_date: row.disposal_date,
            disposal_price_rappen: row.disposal_price_rappen,
            sensitive: None,
            deleted_at: row.deleted_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
        };
        (item, sealed)
    }
}

/// The items, the trash included, by manufacturer and model; their sealed values only with
/// `sensitive`.
async fn items(
    conn: &mut PgConnection,
    scope: InventoryId,
    sensitive: bool,
) -> Result<Vec<(ExportItem, Sealed)>, sqlx::Error> {
    Ok(sqlx::query_as!(
        ItemRow,
        r#"SELECT i.id, i.category_id, i.subcategory_id, i.manufacturer_id, i.model,
                  i.description, i.label, i.quantity,
                  ARRAY(SELECT x.calibre_id FROM item_calibres x
                        JOIN calibres k ON k.id = x.calibre_id
                        WHERE x.item_id = i.id
                        ORDER BY x.is_primary DESC, k.name_key) AS "calibre_ids!",
                  i.ownership AS "ownership: Ownership",
                  i.list_price_rappen, i.paid_price_rappen, i.purchase_date, i.vendor_id,
                  i.purchase_id, i.purchase_url, i.article_no,
                  i.condition AS "condition: Condition",
                  i.round_count_start, i.history_unknown, i.to_complete, i.prep_rate_rappen,
                  i.status AS "status: ItemStatus",
                  i.disposal_kind AS "disposal_kind: DisposalKind", i.disposal_date,
                  i.disposal_price_rappen, i.deleted_at, i.created_at, i.updated_at,
                  CASE WHEN $2 THEN i.serial_number_enc END AS serial_number,
                  CASE WHEN $2 THEN i.notes_enc END AS notes,
                  CASE WHEN $2 THEN i.lender_enc END AS lender,
                  CASE WHEN $2 THEN i.disposal_buyer_enc END AS disposal_buyer,
                  CASE WHEN $2 THEN i.disposal_note_enc END AS disposal_note
           FROM items i
           LEFT JOIN manufacturers m ON m.id = i.manufacturer_id
           WHERE i.inventory_id = $1
           ORDER BY lower(coalesce(m.name, '')), lower(i.model), i.id"#,
        scope.get(),
        sensitive,
    )
    .fetch_all(conn)
    .await?
    .into_iter()
    .map(<(ExportItem, Sealed)>::from)
    .collect())
}

/// The events and their rows, by date.
async fn events(conn: &mut PgConnection, scope: InventoryId) -> Result<Events, sqlx::Error> {
    let events = sqlx::query_as!(
        ExportEvent,
        r#"SELECT id, name, date, place_id, facility_id, note, status AS "status: EventStatus",
                  prep_include_self, finalised_at, snapshot, deleted_at, created_at
           FROM events WHERE inventory_id = $1 ORDER BY date, created_at, id"#,
        scope.get(),
    )
    .fetch_all(&mut *conn)
    .await?;
    let participants = sqlx::query_as!(
        ExportParticipant,
        "SELECT p.id, p.event_id, p.name, p.is_self, p.paid_on, p.sort
         FROM event_participants p JOIN events e ON e.id = p.event_id
         WHERE p.inventory_id = $1
         ORDER BY e.date, e.created_at, e.id, p.sort, p.id",
        scope.get(),
    )
    .fetch_all(&mut *conn)
    .await?;
    let prep_rates = sqlx::query_as!(
        ExportPrepRate,
        "SELECT r.event_id, r.item_id, r.rate_rappen
         FROM event_prep_rates r JOIN events e ON e.id = r.event_id
         WHERE r.inventory_id = $1
         ORDER BY e.date, e.created_at, e.id, r.created_at, r.item_id",
        scope.get(),
    )
    .fetch_all(&mut *conn)
    .await?;
    let cost_lines = sqlx::query_as!(
        ExportCostLine,
        r#"SELECT l.id, l.event_id, l.section AS "section: CostSection", l.description,
                  (l.quantity * 1000)::int8 AS "quantity_milli!", l.unit_price_rappen,
                  l.total_rappen, l.split AS "split: CostSplit", l.sort
           FROM cost_lines l JOIN events e ON e.id = l.event_id
           WHERE l.inventory_id = $1
           ORDER BY e.date, e.created_at, e.id, l.sort, l.id"#,
        scope.get(),
    )
    .fetch_all(&mut *conn)
    .await?;
    let cost_shares = sqlx::query_as!(
        ExportCostShare,
        "SELECT s.event_id, s.line_id, s.participant_id, s.included, s.amount_rappen
         FROM cost_shares s
         JOIN events e ON e.id = s.event_id
         JOIN cost_lines l ON l.id = s.line_id
         JOIN event_participants p ON p.id = s.participant_id
         WHERE s.inventory_id = $1
         ORDER BY e.date, e.created_at, e.id, l.sort, l.id, p.sort, p.id",
        scope.get(),
    )
    .fetch_all(&mut *conn)
    .await?;
    let box_prices = sqlx::query_as!(
        ExportBoxPrice,
        "SELECT x.event_id, x.box_id, x.price_rappen
         FROM event_box_prices x JOIN events e ON e.id = x.event_id
         WHERE x.inventory_id = $1
         ORDER BY e.date, e.created_at, e.id, x.box_id",
        scope.get(),
    )
    .fetch_all(conn)
    .await?;
    Ok(Events {
        events,
        participants,
        prep_rates,
        cost_lines,
        cost_shares,
        box_prices,
    })
}

/// Reads everything of the inventory in one read-only snapshot (`REPEATABLE READ`), so the
/// rows fit together. `sensitive`: read the sealed class A values too.
#[allow(clippy::too_many_lines)] // one query per table, in the order of the document
pub async fn read(
    conn: &mut PgConnection,
    scope: InventoryId,
    sensitive: bool,
) -> Result<Contents, sqlx::Error> {
    let mut tx = sqlx::Connection::begin(conn).await?;
    sqlx::query!("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let owner = sqlx::query!(
        r#"SELECT coalesce(u.language, s.default_language) AS "language!"
           FROM inventories i
           JOIN users u ON u.id = i.owner_id
           CROSS JOIN instance_settings s
           WHERE i.id = $1"#,
        scope.get(),
    )
    .fetch_one(&mut *tx)
    .await?;
    let lists = Lists {
        categories: db::lists::categories(&mut *tx, scope, None).await?,
        subcategories: db::lists::subcategories(&mut *tx, scope, None).await?,
        manufacturers: db::lists::manufacturers(&mut *tx, scope, None).await?,
        vendors: db::lists::vendors(&mut *tx, scope, None).await?,
        calibres: db::lists::calibres(&mut *tx, scope, None).await?,
        places: db::lists::places(&mut *tx, scope, None).await?,
        facilities: db::lists::facilities(&mut *tx, scope, None).await?,
    };
    let items = items(&mut tx, scope, sensitive).await?;
    let mounts = sqlx::query_as!(
        ExportMount,
        "SELECT id, accessory_item_id, host_item_id, mounted_on, removed_on,
                ended_by_disposal_of, note
         FROM mounts WHERE inventory_id = $1
         ORDER BY accessory_item_id, mounted_on, created_at, id",
        scope.get(),
    )
    .fetch_all(&mut *tx)
    .await?;
    let ammo_types = sqlx::query_as!(
        ExportAmmoType,
        r#"SELECT t.id, t.category_id, t.calibre_id, t.manufacturer_id, t.name,
                  (t.bullet_weight_gr * 10)::int4 AS "bullet_weight_tenths_gr?", t.bullet_kind,
                  t.next_box_no,
                  ARRAY(SELECT n.box_no FROM ammo_box_numbers n
                        WHERE n.ammo_type_id = t.id ORDER BY n.box_no) AS "given_box_numbers!",
                  t.default_rounds, t.default_price_rappen, t.default_vendor_id, t.article_no,
                  t.url, t.reusable, t.hidden
           FROM ammo_types t
           JOIN calibres c ON c.id = t.calibre_id
           JOIN manufacturers m ON m.id = t.manufacturer_id
           WHERE t.inventory_id = $1
           ORDER BY c.name_key, m.name_key, t.name_key, t.id"#,
        scope.get(),
    )
    .fetch_all(&mut *tx)
    .await?;
    let purchases = sqlx::query_as!(
        ExportPurchase,
        "SELECT id, date, vendor_id, shipping_rappen, note
         FROM purchases WHERE inventory_id = $1 ORDER BY date, id",
        scope.get(),
    )
    .fetch_all(&mut *tx)
    .await?;
    let boxes = sqlx::query_as!(
        ExportBox,
        "SELECT b.id, b.ammo_type_id, b.box_no, b.purchase_id, b.rounds_initial,
                b.rounds_remaining, b.price_rappen, b.lot_no, b.article_no, b.url, b.note,
                b.opened_on, b.emptied_on, b.deleted_at, b.created_at
         FROM ammo_boxes b
         JOIN ammo_types t ON t.id = b.ammo_type_id
         JOIN calibres c ON c.id = t.calibre_id
         JOIN manufacturers m ON m.id = t.manufacturer_id
         WHERE b.inventory_id = $1
         ORDER BY c.name_key, m.name_key, t.name_key, t.id, b.box_no, b.id",
        scope.get(),
    )
    .fetch_all(&mut *tx)
    .await?;
    let movements = sqlx::query_as!(
        ExportMovement,
        r#"SELECT id, box_id, rounds, reason AS "reason: MovementReason", date, note,
                  session_line_id, created_at
           FROM ammo_movements WHERE inventory_id = $1
           ORDER BY date, created_at, id"#,
        scope.get(),
    )
    .fetch_all(&mut *tx)
    .await?;
    let sessions = sqlx::query_as!(
        ExportSession,
        "SELECT id, date, place_id, facility_id, note, history, event_id, deleted_at, created_at
         FROM range_sessions WHERE inventory_id = $1 ORDER BY date, created_at, id",
        scope.get(),
    )
    .fetch_all(&mut *tx)
    .await?;
    let session_lines = sqlx::query_as!(
        LineRow,
        r#"SELECT l.id, l.session_id, l.sort, l.item_id, l.foreign_weapon, l.ammo_type_id,
                  l.foreign_ammo, l.foreign_calibre_id, l.shots, l.defective, l.defect_cause,
                  l.consumed, l.approximate,
                  l.books_stock, l.unallocated,
                  ARRAY(SELECT c.box_id FROM session_line_boxes c
                        WHERE c.session_line_id = l.id ORDER BY c.sort) AS "chosen_box_ids!",
                  ARRAY(SELECT c.rounds FROM session_line_boxes c
                        WHERE c.session_line_id = l.id ORDER BY c.sort) AS "chosen_rounds!",
                  l.note, l.participant_id, l.foreign_price_rappen
           FROM session_lines l JOIN range_sessions s ON s.id = l.session_id
           WHERE l.inventory_id = $1
           ORDER BY s.date, s.created_at, s.id, l.sort, l.id"#,
        scope.get(),
    )
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(|row| ExportSessionLine {
        id: row.id,
        session_id: row.session_id,
        sort: row.sort,
        item_id: row.item_id,
        foreign_weapon: row.foreign_weapon,
        ammo_type_id: row.ammo_type_id,
        foreign_ammo: row.foreign_ammo,
        foreign_calibre_id: row.foreign_calibre_id,
        shots: row.shots,
        defective: row.defective,
        defect_cause: row.defect_cause,
        consumed: row.consumed,
        approximate: row.approximate,
        books_stock: row.books_stock,
        unallocated: row.unallocated,
        chosen_boxes: row
            .chosen_box_ids
            .into_iter()
            .zip(row.chosen_rounds)
            .map(|(box_id, rounds)| ChosenBox { box_id, rounds })
            .collect(),
        note: row.note,
        participant_id: row.participant_id,
        foreign_price_rappen: row.foreign_price_rappen,
    })
    .collect();
    let events = events(&mut tx, scope).await?;
    tx.commit().await?;
    Ok(Contents {
        language: owner.language,
        lists,
        items,
        mounts,
        ammo_types,
        purchases,
        boxes,
        movements,
        sessions,
        session_lines,
        events,
    })
}
