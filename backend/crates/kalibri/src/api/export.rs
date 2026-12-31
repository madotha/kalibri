//! `/export` (M1.10, M2.7, `concept/flows.md` 7, R-40): the inventory as files to keep. CSV or
//! XLSX of the items, the ammunition boxes, the movements and the shooting sessions (one row
//! per line, the columns of the old usage sheet plus the boxes used); one JSON file of
//! everything.
//!
//! - Every route takes [`CurrentInventory`] (only the session's inventory is read) and
//!   [`StepUp`] (a sign-in confirmed within the last 10 minutes), and writes an audit entry
//!   `data_exported` with what, which format and whether with the sensitive fields; never a
//!   value. A file is made in memory for the request and sent; the server keeps nothing.
//!   `Cache-Control: no-store` like every API answer, set here once more.
//! - Class A values (serial number, notes, lender, buyer and remark of a disposal) are only in
//!   the items export, the sessions export (the weapon's serial number) and the JSON, and only
//!   with `sensitive: true` (the page offers "ohne
//!   sensible Felder" first). They are opened with the data key for this answer alone and never
//!   logged; while the data key is closed such an export is refused (`409
//!   data_key_unavailable`). A single value that does not open is written as "nicht
//!   entschlüsselbar" (in the JSON: `null`, named in `unreadable`).
//! - The columns follow the old sheets ("Weapons & Tools", "Amunation", "Waffen Verbrauch") and
//!   the import reads them back (`crate::import::detect`); they are named in the
//!   language of the account; CSV and XLSX rules are in [`crate::export`]. Rows in the trash
//!   are left out of CSV and XLSX; the JSON has every row, the trash included (`deleted_at`).

use std::collections::HashMap;

use axum::{
    extract::State,
    http::header,
    response::{IntoResponse, Response},
};
use kalibri_crypto::FieldKeys;
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    access::{CurrentInventory, InventoryId, StepUp},
    api::extract::ApiJson,
    client_ip::ClientIp,
    db::{
        self,
        ammo::MovementReason,
        audit::Action,
        export::{
            Contents, ExportAmmoType, ExportBox, ExportBoxPrice, ExportCostLine, ExportCostShare,
            ExportEvent, ExportItem, ExportMount, ExportMovement, ExportParticipant,
            ExportPrepRate, ExportPurchase, ExportSession, ExportSessionLine, ItemSecrets,
        },
        items::{Condition, DisposalKind, ItemStatus, Ownership, Sealed},
        lists::Lists,
    },
    error::{ApiError, ProblemDoc},
    export::{self, Cell, Table},
    keys::KeyError,
    sensitive::{self, Column, Revealed},
    web::AppState,
};

const CSV_TYPE: &str = "text/csv; charset=utf-8";
const XLSX_TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
const JSON_TYPE: &str = "application/json";

/// The format of the JSON file; a reader checks it before anything else.
pub const DOCUMENT_FORMAT: &str = "kalibri-export";
/// Raised when the document changes in a way an older reader would misread.
pub const DOCUMENT_VERSION: i32 = 1;

/// CSV or XLSX.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum TableFormat {
    Csv,
    Xlsx,
}

impl TableFormat {
    fn as_str(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Xlsx => "xlsx",
        }
    }
}

/// The items as a table.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ItemsExport {
    pub format: TableFormat,
    /// With the serial numbers, private notes, lenders, buyers and remarks of disposals.
    /// `false` if left out.
    #[serde(default)]
    pub sensitive: bool,
}

/// The shooting sessions as a table.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SessionsExport {
    pub format: TableFormat,
    /// With the serial numbers of the weapons. `false` if left out.
    #[serde(default)]
    pub sensitive: bool,
}

/// Boxes or movements as a table (they hold no sensitive field).
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct TableExport {
    pub format: TableFormat,
}

/// Everything as one JSON file.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct FullExport {
    /// With the class A values of the items in clear. `false` if left out.
    #[serde(default)]
    pub sensitive: bool,
}

/// Every row of the inventory (`POST /export/all`): the lists, the items with their calibres
/// and assignments, the products with the numbers they gave, the purchases, the boxes and the
/// ledger, the shooting sessions with their lines, the trash included. IDs refer to rows of the same file. Amounts are whole Rappen,
/// dates `YYYY-MM-DD`. Meant to be imported into an empty inventory.
#[derive(Debug, Serialize, ToSchema)]
pub struct ExportDocument {
    /// Always `kalibri-export`.
    pub format: String,
    /// The version of this format, now 1.
    pub version: i32,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub exported_at: OffsetDateTime,
    /// Whether the items carry their class A values (`sensitive`).
    pub sensitive_fields: bool,
    pub lists: Lists,
    pub items: Vec<ExportItem>,
    pub mounts: Vec<ExportMount>,
    pub ammo_types: Vec<ExportAmmoType>,
    pub purchases: Vec<ExportPurchase>,
    pub ammo_boxes: Vec<ExportBox>,
    pub movements: Vec<ExportMovement>,
    /// Shooting sessions (since 0.3.0), the trash included.
    pub range_sessions: Vec<ExportSession>,
    pub session_lines: Vec<ExportSessionLine>,
    /// Events (since 0.4.0), the trash included; `range_sessions.event_id` and
    /// `session_lines.participant_id` link to them.
    pub events: Vec<ExportEvent>,
    pub event_participants: Vec<ExportParticipant>,
    pub event_prep_rates: Vec<ExportPrepRate>,
    pub cost_lines: Vec<ExportCostLine>,
    pub cost_shares: Vec<ExportCostShare>,
    pub event_box_prices: Vec<ExportBoxPrice>,
}

/// What was exported, for the audit entry and the file name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum What {
    Items,
    Boxes,
    Movements,
    Sessions,
    All,
}

impl What {
    fn as_str(self) -> &'static str {
        match self {
            Self::Items => "items",
            Self::Boxes => "ammo_boxes",
            Self::Movements => "movements",
            Self::Sessions => "range_sessions",
            Self::All => "all",
        }
    }
}

/// The words of a file: column headers, sheet and file names, the names of values.
struct Words {
    items_sheet: &'static str,
    boxes_sheet: &'static str,
    movements_sheet: &'static str,
    sessions_sheet: &'static str,
    items_file: &'static str,
    boxes_file: &'static str,
    movements_file: &'static str,
    sessions_file: &'static str,
    all_file: &'static str,
    with_sensitive: &'static str,
    item: ItemHeaders,
    ammo: AmmoHeaders,
    session: SessionHeaders,
    yes: &'static str,
    no: &'static str,
    own: &'static str,
    borrowed: &'static str,
    new: &'static str,
    used: &'static str,
    active: &'static str,
    disposed: &'static str,
    unreadable: &'static str,
    disposal: [&'static str; 7],
    reasons: [&'static str; 6],
}

struct ItemHeaders {
    category: &'static str,
    subcategory: &'static str,
    manufacturer: &'static str,
    model: &'static str,
    calibres: &'static str,
    serial_number: &'static str,
    description: &'static str,
    label: &'static str,
    quantity: &'static str,
    ownership: &'static str,
    lender: &'static str,
    condition: &'static str,
    list_price: &'static str,
    paid_price: &'static str,
    purchase_date: &'static str,
    vendor: &'static str,
    url: &'static str,
    article_no: &'static str,
    round_count_start: &'static str,
    history_unknown: &'static str,
    prep_rate: &'static str,
    mounted_on_weapon: &'static str,
    mounted_since: &'static str,
    status: &'static str,
    disposal_kind: &'static str,
    disposal_date: &'static str,
    disposal_price: &'static str,
    disposal_buyer: &'static str,
    disposal_note: &'static str,
    notes: &'static str,
}

struct AmmoHeaders {
    category: &'static str,
    calibre: &'static str,
    brand: &'static str,
    product: &'static str,
    box_no: &'static str,
    rounds_initial: &'static str,
    rounds_used: &'static str,
    rounds_remaining: &'static str,
    price_total: &'static str,
    price_per_round: &'static str,
    purchase_date: &'static str,
    vendor: &'static str,
    article_no: &'static str,
    url: &'static str,
    note: &'static str,
    lot_no: &'static str,
    bullet_weight: &'static str,
    bullet_kind: &'static str,
    opened_on: &'static str,
    emptied_on: &'static str,
    date: &'static str,
    rounds: &'static str,
    reason: &'static str,
}

/// The columns of the sessions: those of the old usage sheet first. Each is a header the import
/// knows for its field.
struct SessionHeaders {
    date: &'static str,
    manufacturer: &'static str,
    model: &'static str,
    serial_number: &'static str,
    calibre: &'static str,
    brand: &'static str,
    description: &'static str,
    shots: &'static str,
    place: &'static str,
    facility: &'static str,
    remark: &'static str,
    label: &'static str,
    defective: &'static str,
    defect_cause: &'static str,
    approximate: &'static str,
    session_note: &'static str,
    boxes: &'static str,
    event: &'static str,
    participant: &'static str,
    /// The user among the participants.
    me: &'static str,
}

/// German: the words of the old sheets and of the app (Swiss spelling).
const GERMAN: Words = Words {
    items_sheet: "Inventar",
    boxes_sheet: "Munition",
    movements_sheet: "Buchungen",
    sessions_sheet: "Schiessdaten",
    items_file: "inventar",
    boxes_file: "munition",
    movements_file: "buchungen",
    sessions_file: "schiessdaten",
    all_file: "alles",
    with_sensitive: "mit-sensiblen-feldern",
    item: ItemHeaders {
        category: "Art",
        subcategory: "Unterklasse",
        manufacturer: "Hersteller",
        model: "Modell",
        calibres: "Kaliber",
        serial_number: "Seriennummer",
        description: "Beschreibung/Bemerkung",
        label: "Eigenes Kürzel",
        quantity: "Anzahl",
        ownership: "Besitz",
        lender: "Verleiher",
        condition: "Zustand",
        list_price: "Katalogpreis",
        paid_price: "Bezahlter Preis",
        purchase_date: "Kaufdatum",
        vendor: "Kaufort",
        url: "Link",
        article_no: "Artikelnummer",
        round_count_start: "Schuss vor der Erfassung",
        history_unknown: "Vorgeschichte unbekannt",
        prep_rate: "Material bereitstellen / Reinigung",
        mounted_on_weapon: "Zugeordnet zu",
        mounted_since: "Zugeordnet seit",
        status: "Status",
        disposal_kind: "Veräussert (wie)",
        disposal_date: "Veräussert am",
        disposal_price: "Verkaufspreis",
        disposal_buyer: "Käufer",
        disposal_note: "Bemerkung zur Veräusserung",
        notes: "Private Notizen",
    },
    ammo: AmmoHeaders {
        category: "Art",
        calibre: "Kaliber",
        brand: "Marke",
        product: "Beschreibung",
        box_no: "InvNr",
        rounds_initial: "Stück",
        rounds_used: "Verschleiss",
        rounds_remaining: "Noch verfügbar",
        price_total: "Preis Total",
        price_per_round: "Preis pro Stück",
        purchase_date: "Kaufdatum",
        vendor: "Kaufort",
        article_no: "Art. Nr.",
        url: "Link",
        note: "Bemerkung",
        lot_no: "Losnummer",
        bullet_weight: "Geschossgewicht (gr)",
        bullet_kind: "Geschossart",
        opened_on: "Angebrochen am",
        emptied_on: "Leer seit",
        date: "Datum",
        rounds: "Schuss",
        reason: "Grund",
    },
    session: SessionHeaders {
        date: "Datum",
        manufacturer: "Hersteller",
        model: "Modell",
        serial_number: "Seriennummer",
        calibre: "Grösse",
        brand: "Marke",
        description: "Beschreibung",
        shots: "Verbrauch",
        place: "Ort",
        facility: "Anlage",
        remark: "Bemerkung",
        label: "Eigenes Kürzel",
        defective: "Defekt",
        defect_cause: "Ursache",
        approximate: "Ungefähr",
        session_note: "Bemerkung zum Schiessen",
        boxes: "Schachteln",
        event: "Anlass",
        participant: "Teilnehmer",
        me: "Ich",
    },
    yes: "ja",
    no: "nein",
    own: "Eigen",
    borrowed: "Leihwaffe",
    new: "Neu",
    used: "Gebraucht",
    active: "Aktiv",
    disposed: "Veräussert",
    unreadable: "[nicht entschlüsselbar]",
    disposal: [
        "Verkauft",
        "Verschenkt",
        "Zurückgegeben",
        "Abgegeben",
        "Vernichtet",
        "Verloren",
        "Gestohlen",
    ],
    reasons: [
        "Vorher verbraucht",
        "Korrektur (Inventur)",
        "Verschenkt oder verkauft",
        "Defekt",
        "Verloren",
        "Schiessen",
    ],
};

const ENGLISH: Words = Words {
    items_sheet: "Items",
    boxes_sheet: "Ammunition",
    movements_sheet: "Movements",
    sessions_sheet: "Sessions",
    items_file: "items",
    boxes_file: "ammunition",
    movements_file: "movements",
    sessions_file: "sessions",
    all_file: "all",
    with_sensitive: "with-sensitive-fields",
    item: ItemHeaders {
        category: "Category",
        subcategory: "Subcategory",
        manufacturer: "Manufacturer",
        model: "Model",
        calibres: "Calibre",
        serial_number: "Serial number",
        description: "Description",
        label: "Own label",
        quantity: "Quantity",
        ownership: "Ownership",
        lender: "Lender",
        condition: "Condition",
        list_price: "List price",
        paid_price: "Price paid",
        purchase_date: "Purchase date",
        vendor: "Vendor",
        url: "Link",
        article_no: "Article number",
        round_count_start: "Rounds before recording",
        history_unknown: "History unknown",
        prep_rate: "Preparation and cleaning",
        mounted_on_weapon: "Assigned to",
        mounted_since: "Assigned since",
        status: "Status",
        disposal_kind: "Disposed of (how)",
        disposal_date: "Disposed of on",
        disposal_price: "Sale price",
        disposal_buyer: "Buyer",
        disposal_note: "Remark on the disposal",
        notes: "Private notes",
    },
    ammo: AmmoHeaders {
        category: "Category",
        calibre: "Calibre",
        brand: "Brand",
        product: "Description",
        box_no: "Box number",
        rounds_initial: "Rounds",
        rounds_used: "Used",
        rounds_remaining: "Still available",
        price_total: "Price of the box",
        price_per_round: "Price per round",
        purchase_date: "Purchase date",
        vendor: "Vendor",
        article_no: "Article number",
        url: "Link",
        note: "Remark",
        lot_no: "Lot number",
        bullet_weight: "Bullet weight (gr)",
        bullet_kind: "Bullet type",
        opened_on: "Opened on",
        emptied_on: "Empty since",
        date: "Date",
        rounds: "Rounds",
        reason: "Reason",
    },
    session: SessionHeaders {
        date: "Date",
        manufacturer: "Manufacturer",
        model: "Model",
        serial_number: "Serial number",
        calibre: "Calibre",
        brand: "Brand",
        description: "Description",
        shots: "Shots",
        place: "Place",
        facility: "Facility",
        remark: "Remark",
        label: "Own label",
        defective: "Defective",
        defect_cause: "Cause",
        approximate: "Approximately",
        session_note: "Session remark",
        boxes: "Boxes",
        event: "Event",
        participant: "Participant",
        me: "Me",
    },
    yes: "yes",
    no: "no",
    own: "Own",
    borrowed: "Borrowed",
    new: "New",
    used: "Used",
    active: "Active",
    disposed: "Disposed of",
    unreadable: "[cannot be decrypted]",
    disposal: [
        "Sold",
        "Given away",
        "Returned",
        "Handed in",
        "Destroyed",
        "Lost",
        "Stolen",
    ],
    reasons: [
        "Used before",
        "Correction (stock count)",
        "Given away or sold",
        "Defective",
        "Lost",
        "Shooting session",
    ],
};

fn words(language: &str) -> &'static Words {
    if language == "en" { &ENGLISH } else { &GERMAN }
}

impl Words {
    fn yes_no(&self, value: bool) -> Cell {
        Cell::text(if value { self.yes } else { self.no })
    }

    fn disposal(&self, kind: DisposalKind) -> &'static str {
        self.disposal[match kind {
            DisposalKind::Sold => 0,
            DisposalKind::Given => 1,
            DisposalKind::Returned => 2,
            DisposalKind::HandedIn => 3,
            DisposalKind::Destroyed => 4,
            DisposalKind::Lost => 5,
            DisposalKind::Stolen => 6,
        }]
    }

    fn reason(&self, reason: MovementReason) -> &'static str {
        self.reasons[match reason {
            MovementReason::Opening => 0,
            MovementReason::Adjustment => 1,
            MovementReason::Given => 2,
            MovementReason::Defective => 3,
            MovementReason::Lost => 4,
            MovementReason::Session => 5,
        }]
    }
}

/// Names of the list entries by ID.
struct Names<'a> {
    categories: HashMap<Uuid, &'a str>,
    subcategories: HashMap<Uuid, &'a str>,
    manufacturers: HashMap<Uuid, &'a str>,
    vendors: HashMap<Uuid, &'a str>,
    calibres: HashMap<Uuid, &'a str>,
}

impl<'a> Names<'a> {
    fn of(lists: &'a Lists) -> Self {
        Self {
            categories: lists
                .categories
                .iter()
                .map(|e| (e.id, e.name.as_str()))
                .collect(),
            subcategories: lists
                .subcategories
                .iter()
                .map(|e| (e.id, e.name.as_str()))
                .collect(),
            manufacturers: lists
                .manufacturers
                .iter()
                .map(|e| (e.id, e.name.as_str()))
                .collect(),
            vendors: lists
                .vendors
                .iter()
                .map(|e| (e.id, e.name.as_str()))
                .collect(),
            calibres: lists
                .calibres
                .iter()
                .map(|e| (e.id, e.name.as_str()))
                .collect(),
        }
    }
}

fn name(map: &HashMap<Uuid, &str>, id: Option<Uuid>) -> Cell {
    id.and_then(|id| map.get(&id))
        .map_or(Cell::Empty, |name| Cell::text(*name))
}

/// How a weapon is named in the column "Zugeordnet zu": manufacturer, model and own label.
fn item_title(item: &ExportItem, names: &Names<'_>) -> String {
    let mut title = String::new();
    if let Some(manufacturer) = item
        .manufacturer_id
        .and_then(|id| names.manufacturers.get(&id))
    {
        title.push_str(manufacturer);
        title.push(' ');
    }
    title.push_str(&item.model);
    if let Some(label) = &item.label {
        title.push_str(" (");
        title.push_str(label);
        title.push(')');
    }
    title
}

/// A class A value as a cell.
fn secret_cell(value: Option<&String>, unreadable: bool, words: &Words) -> Cell {
    if unreadable {
        Cell::text(words.unreadable)
    } else {
        Cell::opt_text(value.cloned())
    }
}

/// The items table: one row per item that is not in the trash, disposed ones included.
#[allow(clippy::too_many_lines)] // one flat list of columns reads best
fn items_table(contents: &Contents, items: &[ExportItem], sensitive: bool) -> Table {
    let words = words(&contents.language);
    let h = &words.item;
    let names = Names::of(&contents.lists);
    let live: HashMap<Uuid, &ExportItem> = items
        .iter()
        .filter(|item| item.deleted_at.is_none())
        .map(|item| (item.id, item))
        .collect();
    // The weapon each accessory is assigned to now (a weapon in the trash does not show).
    let mounted: HashMap<Uuid, &ExportMount> = contents
        .mounts
        .iter()
        .filter(|mount| mount.removed_on.is_none() && live.contains_key(&mount.host_item_id))
        .map(|mount| (mount.accessory_item_id, mount))
        .collect();
    let mut headers = vec![
        h.category,
        h.subcategory,
        h.manufacturer,
        h.model,
        h.calibres,
    ];
    if sensitive {
        headers.push(h.serial_number);
    }
    headers.extend([h.description, h.label, h.quantity, h.ownership]);
    if sensitive {
        headers.push(h.lender);
    }
    headers.extend([
        h.condition,
        h.list_price,
        h.paid_price,
        h.purchase_date,
        h.vendor,
        h.url,
        h.article_no,
        h.round_count_start,
        h.history_unknown,
        h.prep_rate,
        h.mounted_on_weapon,
        h.mounted_since,
        h.status,
        h.disposal_kind,
        h.disposal_date,
        h.disposal_price,
    ]);
    if sensitive {
        headers.extend([h.disposal_buyer, h.disposal_note, h.notes]);
    }
    let empty = ItemSecrets::default();
    let rows = items
        .iter()
        .filter(|item| item.deleted_at.is_none())
        .map(|item| {
            let secrets = item.sensitive.as_ref().unwrap_or(&empty);
            let secret = |field: &str, value: Option<&String>| {
                secret_cell(value, secrets.unreadable.iter().any(|f| f == field), words)
            };
            let calibres: Vec<&str> = item
                .calibre_ids
                .iter()
                .filter_map(|id| names.calibres.get(id).copied())
                .collect();
            let mount = mounted.get(&item.id);
            let mut row = vec![
                name(&names.categories, Some(item.category_id)),
                name(&names.subcategories, item.subcategory_id),
                name(&names.manufacturers, item.manufacturer_id),
                Cell::text(item.model.clone()),
                if calibres.is_empty() {
                    Cell::Empty
                } else {
                    Cell::text(calibres.join(", "))
                },
            ];
            if sensitive {
                row.push(secret("serial_number", secrets.serial_number.as_ref()));
            }
            row.extend([
                Cell::opt_text(item.description.clone()),
                Cell::opt_text(item.label.clone()),
                Cell::integer(item.quantity),
                Cell::text(match item.ownership {
                    Ownership::Own => words.own,
                    Ownership::Borrowed => words.borrowed,
                }),
            ]);
            if sensitive {
                row.push(secret("lender", secrets.lender.as_ref()));
            }
            row.extend([
                item.condition.map_or(Cell::Empty, |condition| {
                    Cell::text(match condition {
                        Condition::New => words.new,
                        Condition::Used => words.used,
                    })
                }),
                Cell::money(item.list_price_rappen),
                Cell::money(item.paid_price_rappen),
                Cell::date(item.purchase_date),
                name(&names.vendors, item.vendor_id),
                Cell::opt_text(item.purchase_url.clone()),
                Cell::opt_text(item.article_no.clone()),
                Cell::integer(item.round_count_start),
                words.yes_no(item.history_unknown),
                Cell::money(item.prep_rate_rappen),
                mount
                    .and_then(|mount| live.get(&mount.host_item_id))
                    .map_or(Cell::Empty, |host| Cell::text(item_title(host, &names))),
                Cell::date(mount.map(|mount| mount.mounted_on)),
                Cell::text(match item.status {
                    ItemStatus::Active => words.active,
                    ItemStatus::Disposed => words.disposed,
                }),
                item.disposal_kind
                    .map_or(Cell::Empty, |kind| Cell::text(words.disposal(kind))),
                Cell::date(item.disposal_date),
                Cell::money(item.disposal_price_rappen),
            ]);
            if sensitive {
                row.extend([
                    secret("disposal_buyer", secrets.disposal_buyer.as_ref()),
                    secret("disposal_note", secrets.disposal_note.as_ref()),
                    secret("notes", secrets.notes.as_ref()),
                ]);
            }
            row
        })
        .collect();
    Table {
        title: words.items_sheet,
        headers,
        rows,
    }
}

/// The product of a box as cells: Art, Kaliber, Marke, Beschreibung.
fn product_cells(product: Option<&ExportAmmoType>, names: &Names<'_>) -> [Cell; 4] {
    match product {
        Some(t) => [
            name(&names.categories, Some(t.category_id)),
            name(&names.calibres, Some(t.calibre_id)),
            name(&names.manufacturers, Some(t.manufacturer_id)),
            Cell::text(t.name.clone()),
        ],
        None => [Cell::Empty, Cell::Empty, Cell::Empty, Cell::Empty],
    }
}

/// The boxes table: one row per box that is not in the trash, empty ones included, with the
/// columns of the old sheet first.
fn boxes_table(contents: &Contents) -> Table {
    let words = words(&contents.language);
    let h = &words.ammo;
    let names = Names::of(&contents.lists);
    let products: HashMap<Uuid, &ExportAmmoType> =
        contents.ammo_types.iter().map(|t| (t.id, t)).collect();
    let purchases: HashMap<Uuid, &ExportPurchase> =
        contents.purchases.iter().map(|p| (p.id, p)).collect();
    let headers = vec![
        h.category,
        h.calibre,
        h.brand,
        h.product,
        h.box_no,
        h.rounds_initial,
        h.rounds_used,
        h.rounds_remaining,
        h.price_total,
        h.price_per_round,
        h.purchase_date,
        h.vendor,
        h.article_no,
        h.url,
        h.note,
        h.lot_no,
        h.bullet_weight,
        h.bullet_kind,
        h.opened_on,
        h.emptied_on,
    ];
    let rows = contents
        .boxes
        .iter()
        .filter(|b| b.deleted_at.is_none())
        .map(|b| {
            let product = products.get(&b.ammo_type_id).copied();
            let purchase = purchases.get(&b.purchase_id);
            let per_round = b.price_rappen.and_then(|price| {
                kalibri_calc::price_per_round(price, i64::from(b.rounds_initial)).ok()
            });
            let mut row = product_cells(product, &names).to_vec();
            row.extend([
                Cell::integer(b.box_no),
                Cell::integer(b.rounds_initial),
                Cell::integer(b.rounds_initial - b.rounds_remaining),
                Cell::integer(b.rounds_remaining),
                Cell::money(b.price_rappen),
                per_round.map_or(Cell::Empty, |value| Cell::Decimal { value, scale: 3 }),
                Cell::date(purchase.map(|p| p.date)),
                name(&names.vendors, purchase.and_then(|p| p.vendor_id)),
                Cell::opt_text(b.article_no.clone()),
                Cell::opt_text(b.url.clone()),
                Cell::opt_text(b.note.clone()),
                Cell::opt_text(b.lot_no.clone()),
                product
                    .and_then(|t| t.bullet_weight_tenths_gr)
                    .map_or(Cell::Empty, |tenths| Cell::Decimal {
                        value: i64::from(tenths),
                        scale: 1,
                    }),
                Cell::opt_text(product.and_then(|t| t.bullet_kind.clone())),
                Cell::date(b.opened_on),
                Cell::date(b.emptied_on),
            ]);
            row
        })
        .collect();
    Table {
        title: words.boxes_sheet,
        headers,
        rows,
    }
}

/// The movements table: every movement of a box that is not in the trash, in the order they
/// were booked.
fn movements_table(contents: &Contents) -> Table {
    let words = words(&contents.language);
    let h = &words.ammo;
    let names = Names::of(&contents.lists);
    let products: HashMap<Uuid, &ExportAmmoType> =
        contents.ammo_types.iter().map(|t| (t.id, t)).collect();
    let boxes: HashMap<Uuid, &ExportBox> = contents
        .boxes
        .iter()
        .filter(|b| b.deleted_at.is_none())
        .map(|b| (b.id, b))
        .collect();
    let headers = vec![
        h.date, h.category, h.calibre, h.brand, h.product, h.box_no, h.rounds, h.reason, h.note,
    ];
    let rows = contents
        .movements
        .iter()
        .filter_map(|movement| {
            let b = boxes.get(&movement.box_id)?;
            let mut row = vec![Cell::Date(movement.date)];
            row.extend(product_cells(
                products.get(&b.ammo_type_id).copied(),
                &names,
            ));
            row.extend([
                Cell::integer(b.box_no),
                Cell::integer(movement.rounds),
                Cell::text(words.reason(movement.reason)),
                Cell::opt_text(movement.note.clone()),
            ]);
            Some(row)
        })
        .collect();
    Table {
        title: words.movements_sheet,
        headers,
        rows,
    }
}

/// The sessions table: one row per line of the sessions not in the trash, by date; the columns
/// of the old usage sheet, then the own label, the defective rounds, "ungefähr", the session's
/// remark and the boxes the line took ("#64: 30, #65: 20"). A foreign weapon stands in the
/// model's column, foreign ammunition in the description's. The serial number only with
/// `sensitive`.
#[allow(clippy::too_many_lines)] // one flat list of columns reads best
fn sessions_table(contents: &Contents, items: &[ExportItem], sensitive: bool) -> Table {
    let words = words(&contents.language);
    let h = &words.session;
    let names = Names::of(&contents.lists);
    let places: HashMap<Uuid, &str> = contents
        .lists
        .places
        .iter()
        .map(|p| (p.id, p.name.as_str()))
        .collect();
    let facilities: HashMap<Uuid, &str> = contents
        .lists
        .facilities
        .iter()
        .map(|f| (f.id, f.name.as_str()))
        .collect();
    let items: HashMap<Uuid, &ExportItem> = items.iter().map(|item| (item.id, item)).collect();
    let products: HashMap<Uuid, &ExportAmmoType> =
        contents.ammo_types.iter().map(|t| (t.id, t)).collect();
    let numbers: HashMap<Uuid, i32> = contents.boxes.iter().map(|b| (b.id, b.box_no)).collect();
    let sessions: HashMap<Uuid, &ExportSession> = contents
        .sessions
        .iter()
        .filter(|s| s.deleted_at.is_none())
        .map(|s| (s.id, s))
        .collect();
    let mut taken: HashMap<Uuid, Vec<(i32, i32)>> = HashMap::new();
    for movement in &contents.movements {
        if let Some(line) = movement.session_line_id {
            taken.entry(line).or_default().push((
                numbers.get(&movement.box_id).copied().unwrap_or_default(),
                -movement.rounds,
            ));
        }
    }
    let mut headers = vec![h.date, h.manufacturer, h.model];
    if sensitive {
        headers.push(h.serial_number);
    }
    headers.extend([
        h.calibre,
        h.brand,
        h.description,
        h.shots,
        h.place,
        h.facility,
        h.remark,
        h.label,
        h.defective,
        h.defect_cause,
        h.approximate,
        h.session_note,
        h.boxes,
        h.event,
        h.participant,
    ]);
    let events: HashMap<Uuid, &str> = contents
        .events
        .events
        .iter()
        .map(|e| (e.id, e.name.as_str()))
        .collect();
    let participants: HashMap<Uuid, &str> = contents
        .events
        .participants
        .iter()
        .map(|p| (p.id, p.name.as_deref().unwrap_or(words.session.me)))
        .collect();
    let empty = ItemSecrets::default();
    let rows = contents
        .session_lines
        .iter()
        .filter_map(|line| {
            let session = sessions.get(&line.session_id)?;
            let item = line.item_id.and_then(|id| items.get(&id));
            let product = line.ammo_type_id.and_then(|id| products.get(&id));
            let mut row = vec![
                Cell::Date(session.date),
                item.map_or(Cell::Empty, |item| {
                    name(&names.manufacturers, item.manufacturer_id)
                }),
                match (item, &line.foreign_weapon) {
                    (Some(item), _) => Cell::text(item.model.clone()),
                    (None, foreign) => Cell::opt_text(foreign.clone()),
                },
            ];
            if sensitive {
                row.push(item.map_or(Cell::Empty, |item| {
                    let secrets = item.sensitive.as_ref().unwrap_or(&empty);
                    secret_cell(
                        secrets.serial_number.as_ref(),
                        secrets.unreadable.iter().any(|f| f == "serial_number"),
                        words,
                    )
                }));
            }
            let boxes: Vec<String> = taken.get(&line.id).map_or_default(|all| {
                all.iter()
                    .map(|(number, rounds)| format!("#{number}: {rounds}"))
                    .collect()
            });
            row.extend([
                match product {
                    Some(t) => name(&names.calibres, Some(t.calibre_id)),
                    None => name(&names.calibres, line.foreign_calibre_id),
                },
                product.map_or(Cell::Empty, |t| {
                    name(&names.manufacturers, Some(t.manufacturer_id))
                }),
                match product {
                    Some(t) => Cell::text(t.name.clone()),
                    None => Cell::opt_text(line.foreign_ammo.clone()),
                },
                Cell::integer(line.shots),
                session
                    .place_id
                    .and_then(|id| places.get(&id))
                    .map_or(Cell::Empty, |name| Cell::text(*name)),
                session
                    .facility_id
                    .and_then(|id| facilities.get(&id))
                    .map_or(Cell::Empty, |name| Cell::text(*name)),
                Cell::opt_text(line.note.clone()),
                Cell::opt_text(item.and_then(|item| item.label.clone())),
                if line.defective > 0 {
                    Cell::integer(line.defective)
                } else {
                    Cell::Empty
                },
                Cell::opt_text(line.defect_cause.clone()),
                words.yes_no(line.approximate),
                Cell::opt_text(session.note.clone()),
                if boxes.is_empty() {
                    Cell::Empty
                } else {
                    Cell::text(boxes.join(", "))
                },
                name(&events, session.event_id),
                name(&participants, line.participant_id),
            ]);
            Some(row)
        })
        .collect();
    Table {
        title: words.sessions_sheet,
        headers,
        rows,
    }
}

/// Opens the class A values of one item. A value that does not open is named in
/// `unreadable`.
fn open_secrets(keys: &FieldKeys, scope: InventoryId, id: Uuid, sealed: Sealed) -> ItemSecrets {
    let mut secrets = ItemSecrets::default();
    let mut open = |column: Column, field: &str, stored: Option<Vec<u8>>| {
        let stored = stored?;
        match column.reveal(Some(keys), id, scope.get(), &stored) {
            Revealed::Readable { value } => Some(value),
            Revealed::Unreadable => {
                secrets.unreadable.push(field.to_owned());
                None
            }
        }
    };
    let serial_number = open(
        sensitive::SERIAL_NUMBER,
        "serial_number",
        sealed.serial_number,
    );
    let notes = open(sensitive::NOTES, "notes", sealed.notes);
    let lender = open(sensitive::LENDER, "lender", sealed.lender);
    let disposal_buyer = open(
        sensitive::DISPOSAL_BUYER,
        "disposal_buyer",
        sealed.disposal_buyer,
    );
    let disposal_note = open(
        sensitive::DISPOSAL_NOTE,
        "disposal_note",
        sealed.disposal_note,
    );
    ItemSecrets {
        serial_number,
        notes,
        lender,
        disposal_buyer,
        disposal_note,
        ..secrets
    }
}

/// The items with their class A values opened (only with `sensitive`).
async fn items_with_secrets(
    state: &AppState,
    scope: InventoryId,
    items: Vec<(ExportItem, Sealed)>,
    sensitive: bool,
) -> Result<Vec<ExportItem>, ApiError> {
    if !sensitive {
        return Ok(items.into_iter().map(|(item, _)| item).collect());
    }
    let unlocked = match state.keys.unlocked(&state.pool).await {
        Ok(unlocked) => unlocked,
        Err(KeyError::Unavailable) => return Err(ApiError::Conflict("data_key_unavailable")),
        Err(KeyError::Database(error)) => return Err(error.into()),
    };
    Ok(items
        .into_iter()
        .map(|(mut item, sealed)| {
            item.sensitive = Some(open_secrets(&unlocked.fields, scope, item.id, sealed));
            item
        })
        .collect())
}

/// Reads the inventory, makes the file, writes the audit entry and answers with the file.
async fn export(
    state: &AppState,
    inventory: &CurrentInventory,
    client: ClientIp,
    what: What,
    format: Option<TableFormat>,
    sensitive: bool,
) -> Result<Response, ApiError> {
    let scope = inventory.id();
    let mut conn = state.pool.acquire().await?;
    let mut contents = db::export::read(&mut conn, scope, sensitive).await?;
    let items =
        items_with_secrets(state, scope, std::mem::take(&mut contents.items), sensitive).await?;
    let words = words(&contents.language);
    let table = match what {
        What::Items => Some(items_table(&contents, &items, sensitive)),
        What::Boxes => Some(boxes_table(&contents)),
        What::Movements => Some(movements_table(&contents)),
        What::Sessions => Some(sessions_table(&contents, &items, sensitive)),
        What::All => None,
    };
    let (body, content_type, extension) = match (table, format) {
        (Some(table), Some(TableFormat::Csv)) => (export::to_csv(&table), CSV_TYPE, "csv"),
        (Some(table), Some(TableFormat::Xlsx)) => (
            export::xlsx::to_xlsx(&table)
                .map_err(|error| ApiError::Internal(format!("xlsx: {error}").into()))?,
            XLSX_TYPE,
            "xlsx",
        ),
        _ => {
            let document = ExportDocument {
                format: DOCUMENT_FORMAT.to_owned(),
                version: DOCUMENT_VERSION,
                exported_at: OffsetDateTime::now_utc(),
                sensitive_fields: sensitive,
                lists: contents.lists,
                items,
                mounts: contents.mounts,
                ammo_types: contents.ammo_types,
                purchases: contents.purchases,
                ammo_boxes: contents.boxes,
                movements: contents.movements,
                range_sessions: contents.sessions,
                session_lines: contents.session_lines,
                events: contents.events.events,
                event_participants: contents.events.participants,
                event_prep_rates: contents.events.prep_rates,
                cost_lines: contents.events.cost_lines,
                cost_shares: contents.events.cost_shares,
                event_box_prices: contents.events.box_prices,
            };
            let body = serde_json::to_vec_pretty(&document)
                .map_err(|error| ApiError::Internal(format!("json: {error}").into()))?;
            (body, JSON_TYPE, "json")
        }
    };
    let mut stem = match what {
        What::Items => words.items_file,
        What::Boxes => words.boxes_file,
        What::Movements => words.movements_file,
        What::Sessions => words.sessions_file,
        What::All => words.all_file,
    }
    .to_owned();
    if sensitive {
        stem.push('-');
        stem.push_str(words.with_sensitive);
    }
    let file = export::file_name(&stem, OffsetDateTime::now_utc().date(), extension);
    db::audit::record(
        &mut conn,
        Some(inventory.user.id()),
        Action::DataExported,
        Some(("inventory", scope.get())),
        Some(client.0),
        json!({
            "what": what.as_str(),
            "format": format.map_or("json", TableFormat::as_str),
            "sensitive": sensitive,
        }),
    )
    .await?;
    Ok((
        [
            (header::CONTENT_TYPE, content_type.to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{file}\""),
            ),
            (header::CACHE_CONTROL, "no-store".to_owned()),
        ],
        body,
    )
        .into_response())
}

/// `POST /export/items`: the items as CSV or XLSX, one row per item (not those in the
/// trash), with the weapon an accessory is assigned to. With `sensitive`, also the serial
/// number, lender, buyer and remark of a disposal and the private notes.
#[utoipa::path(
    post,
    path = "/export/items",
    operation_id = "export_items",
    tag = "export",
    request_body = ItemsExport,
    responses(
        (status = 200, description = "The file (`Content-Disposition: attachment`)", content(
            (String = "text/csv"),
            (String = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
        )),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`step_up_required`: confirm the sign-in first", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`data_key_unavailable`: the sensitive fields cannot be opened", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`body`: `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn export_items(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    _fresh: StepUp,
    client: ClientIp,
    ApiJson(request): ApiJson<ItemsExport>,
) -> Result<Response, ApiError> {
    export(
        &state,
        &inventory,
        client,
        What::Items,
        Some(request.format),
        request.sensitive,
    )
    .await
}

/// `POST /export/ammo-boxes`: the ammunition boxes as CSV or XLSX, one row per box (empty ones
/// included, not those in the trash), with the columns of the old sheet: Stück, Verschleiss,
/// Noch verfügbar, the price of the box and per round.
#[utoipa::path(
    post,
    path = "/export/ammo-boxes",
    operation_id = "export_ammo_boxes",
    tag = "export",
    request_body = TableExport,
    responses(
        (status = 200, description = "The file (`Content-Disposition: attachment`)", content(
            (String = "text/csv"),
            (String = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
        )),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`step_up_required`: confirm the sign-in first", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`body`: `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn export_boxes(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    _fresh: StepUp,
    client: ClientIp,
    ApiJson(request): ApiJson<TableExport>,
) -> Result<Response, ApiError> {
    export(
        &state,
        &inventory,
        client,
        What::Boxes,
        Some(request.format),
        false,
    )
    .await
}

/// `POST /export/movements`: every movement of the boxes (not those in the trash) as CSV or
/// XLSX, in the order they were booked.
#[utoipa::path(
    post,
    path = "/export/movements",
    operation_id = "export_movements",
    tag = "export",
    request_body = TableExport,
    responses(
        (status = 200, description = "The file (`Content-Disposition: attachment`)", content(
            (String = "text/csv"),
            (String = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
        )),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`step_up_required`: confirm the sign-in first", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`body`: `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn export_movements(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    _fresh: StepUp,
    client: ClientIp,
    ApiJson(request): ApiJson<TableExport>,
) -> Result<Response, ApiError> {
    export(
        &state,
        &inventory,
        client,
        What::Movements,
        Some(request.format),
        false,
    )
    .await
}

/// `POST /export/range-sessions`: the shooting sessions (not those in the trash) as CSV or
/// XLSX, one row per line with the columns of the old usage sheet and the boxes used; the
/// import reads the file back. With `sensitive`, also the serial numbers of the weapons.
#[utoipa::path(
    post,
    path = "/export/range-sessions",
    operation_id = "export_range_sessions",
    tag = "export",
    request_body = SessionsExport,
    responses(
        (status = 200, description = "The file (`Content-Disposition: attachment`)", content(
            (String = "text/csv"),
            (String = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
        )),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`step_up_required`: confirm the sign-in first", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`data_key_unavailable`: the serial numbers cannot be opened", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`body`: `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn export_sessions(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    _fresh: StepUp,
    client: ClientIp,
    ApiJson(request): ApiJson<SessionsExport>,
) -> Result<Response, ApiError> {
    export(
        &state,
        &inventory,
        client,
        What::Sessions,
        Some(request.format),
        request.sensitive,
    )
    .await
}

/// `POST /export/all`: every row of the inventory as one JSON file ([`ExportDocument`]).
#[utoipa::path(
    post,
    path = "/export/all",
    operation_id = "export_all",
    tag = "export",
    request_body = FullExport,
    responses(
        (status = 200, description = "The file (`Content-Disposition: attachment`)", body = ExportDocument),
        (status = 401, description = "`unauthorized`: not signed in", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 403, description = "`step_up_required`: confirm the sign-in first", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 409, description = "`data_key_unavailable`: the sensitive fields cannot be opened", body = ProblemDoc, content_type = "application/problem+json"),
        (status = 422, description = "`body`: `invalid`", body = ProblemDoc, content_type = "application/problem+json"),
    )
)]
pub async fn export_all(
    State(state): State<AppState>,
    inventory: CurrentInventory,
    _fresh: StepUp,
    client: ClientIp,
    ApiJson(request): ApiJson<FullExport>,
) -> Result<Response, ApiError> {
    export(
        &state,
        &inventory,
        client,
        What::All,
        None,
        request.sensitive,
    )
    .await
}
