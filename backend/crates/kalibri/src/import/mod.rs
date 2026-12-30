//! The import engine (M1.11, `concept/flows.md` 6, R-39): a spreadsheet the user uploads is read
//! in memory, never stored, and turned into rows of the inventory in one batch that can be undone.
//!
//! - [`read`]: the upload (XLSX or CSV, recognised by its content) as text cells, within
//!   [`LIMITS`]. Every cell is text: numbers as written, dates as `YYYY-MM-DD`, the value a
//!   formula showed when the file was saved (never the formula, never evaluated). A text that
//!   starts like a formula (`=`, `+`, `-`, `@`) stays that text.
//! - [`detect`]: which row holds the headers, what a sheet is (by its name, else its headers)
//!   and which column is which field.
//! - [`store`]: the uploads between the requests of the wizard, in the server's memory only,
//!   per session and inventory, bounded, wiped when they go.
//! - [`plan`]: one function for the preview and the commit. It maps the columns, resolves the
//!   lists (an existing entry by its name key, else a new one), checks every row and marks the
//!   rows imported before ([`fingerprint`]). The preview writes nothing; the commit runs the
//!   same plan again inside its transaction and writes all of it or nothing.
//! - [`items`]: the items ("Weapons & Tools"): one item per row, a date in the future as a
//!   warning, a serial number twice as a hint, accessory rows proposed for the accessory
//!   category (M1.12).
//! - [`ammo`]: the boxes ("Amunation", M1.12): one box per row, its product from brand,
//!   calibre and description, the old numbers kept, duplicates within a product resolved by the
//!   user, the Verschleiss as an `opening` movement.
//! - [`sessions`]: the usage sheet ("Waffen Verbrauch", "Schiessdaten", M2.7): rows of one
//!   date, Ort and Anlage are one session of the past; weapons and ammunition matched, chosen
//!   by the user where not found; no stock booked.
//! - [`similar`]: the calibre a spelling probably means ("9mm Para/Luger", "7.5x55"), proposed
//!   as an alias.
//!
//! # Adding a kind of sheet
//!
//! 1. A variant of [`SheetKind`] (and of `import_rows.sheet_kind` in a migration), its known
//!    sheet names in [`detect::KNOWN_SHEETS`], its fields in [`Field`] with their headers in
//!    [`detect::HEADERS`].
//! 2. A module like [`items`] with the same parts: `FIELDS` and `REQUIRED`, `parse` (one row to
//!    typed values and problems, the list values it names), `check` (rules across rows and
//!    against the database after the lists are resolved: duplicates, numbers, products) and
//!    `write` (insert the rows with `import_batch_id`). [`plan`] calls them by kind.
//! 3. Every table the kind writes gets `import_batch_id` (a foreign key with `inventory_id`) and
//!    its place in `db::import::undo` and `db::import::BATCH_TABLES`; the test
//!    `every_table_with_an_import_batch_is_undone` fails until it has.
//! 4. Choices of the user beyond columns and lists (products, renumbering) are new optional
//!    members of [`plan::SheetRequest`] or [`plan::PlanRequest`].

pub mod ammo;
pub mod detect;
pub mod fingerprint;
pub mod items;
pub mod plan;
pub mod read;
pub mod sessions;
pub mod similar;
pub mod store;
pub mod value;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

pub use store::Uploads;

/// What an upload may hold. A file beyond one of them is refused as a whole, with the code of
/// the limit (`422`, field `file`).
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// The file itself: 10 MiB (flows.md 6: "more than 10 MB is refused").
    pub file_bytes: usize,
    /// An XLSX file unpacked, all its parts together: 64 MiB. Measured by unpacking before
    /// anything is parsed, so a small file that unpacks to gigabytes stops here.
    pub unpacked_bytes: u64,
    /// Parts of an XLSX file (a workbook has a few dozen).
    pub zip_entries: usize,
    pub sheets: usize,
    /// Rows of all sheets together, up to the last one with a value: 20 000 (flows.md 6).
    pub rows: usize,
    /// Columns of a sheet, up to the last one with a value.
    pub columns: usize,
    /// Cells with a value, all sheets together.
    pub cells: usize,
    /// Characters of one cell.
    pub cell_chars: usize,
    /// Bytes of text of all cells together: what an upload keeps in memory.
    pub text_bytes: usize,
}

/// The limits of every upload (`concept/security-and-privacy.md` 8).
pub const LIMITS: Limits = Limits {
    file_bytes: 10 * 1024 * 1024,
    unpacked_bytes: 64 * 1024 * 1024,
    zip_entries: 1000,
    sheets: 20,
    rows: 20_000,
    columns: 100,
    cells: 200_000,
    cell_chars: 5_000,
    text_bytes: 8 * 1024 * 1024,
};

/// How the file was recognised (by its content; the name does not count).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum FileType {
    Xlsx,
    Csv,
}

impl FileType {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Xlsx => "xlsx",
            Self::Csv => "csv",
        }
    }
}

/// What a sheet holds: items (M1.11), ammunition boxes (M1.12) and usage rows (M2.7). The
/// settlement sheet of the old file (Abrechnung) is recognised by name and skipped.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SheetKind {
    /// One item per row ("Weapons & Tools", "Inventar").
    Items,
    /// One ammunition box per row ("Amunation", "Munition").
    Ammo,
    /// One session line per row ("Waffen Verbrauch", "Schiessdaten").
    Sessions,
}

impl SheetKind {
    /// The value of `import_rows.sheet_kind`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Items => "items",
            Self::Ammo => "ammo",
            Self::Sessions => "sessions",
        }
    }

    /// The fields a column of this kind can be mapped to.
    #[must_use]
    pub fn fields(self) -> &'static [Field] {
        match self {
            Self::Items => items::FIELDS,
            Self::Ammo => ammo::FIELDS,
            Self::Sessions => sessions::FIELDS,
        }
    }

    /// The fields that must be mapped to a column.
    #[must_use]
    pub fn required(self) -> &'static [Field] {
        match self {
            Self::Items => items::REQUIRED,
            Self::Ammo => ammo::REQUIRED,
            Self::Sessions => sessions::REQUIRED,
        }
    }
}

/// A field a column can be mapped to. A column mapped to nothing is skipped. The same field
/// means the same thing in every kind: for a box, `manufacturer` is its brand (Marke),
/// `description` its product (Beschreibung), `paid_price` the price of the box (Preis Total)
/// and `remark` goes into its note. For a usage row, `manufacturer`, `model`, `serial_number`
/// and `label` name the weapon, `ammo_brand`, `calibre` and `description` the ammunition, and
/// `remark` goes into the line's note.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    /// Art (a list).
    Category,
    /// Unterklasse (a list, within the Art).
    Subcategory,
    /// Hersteller (a list).
    Manufacturer,
    Model,
    /// Kaliber (a list; names and aliases).
    Calibre,
    /// Class A: never shown in a preview, only that there is one.
    SerialNumber,
    Description,
    /// Any number of columns: each non-empty one is added to the description as
    /// "Header: value", on a line of its own.
    Remark,
    /// Eigenes Kürzel; unique in the inventory.
    Label,
    /// Anzahl; 1 when empty.
    Quantity,
    ListPrice,
    PaidPrice,
    PurchaseDate,
    /// Kaufort (a list).
    Vendor,
    Url,
    ArticleNo,
    /// `InvNr`: the number on the box, kept as it is.
    BoxNo,
    /// Stück: rounds of a new box.
    Rounds,
    /// Verschleiss: rounds used before the import (an `opening` movement).
    RoundsUsed,
    /// Noch verfügbar: checked against Stück and Verschleiss, or gives the Verschleiss.
    RoundsRemaining,
    /// Preis pro Stück: makes the box price with Stück when there is no total.
    PricePerRound,
    /// Losnummer.
    LotNo,
    /// Datum of a usage row.
    Date,
    /// Marke of the ammunition in a usage row (the weapon's maker is `manufacturer`).
    AmmoBrand,
    /// Verbrauch: the shots of a usage row.
    Shots,
    /// Rounds that did not fire or could not be used (not among the shots).
    Defective,
    /// Why they failed.
    DefectCause,
    /// The counts are not exact ("ja", "x", "ca.").
    Approximate,
    /// Ort (a list: places).
    Place,
    /// Anlage (a list: facilities, within the place).
    Facility,
    /// A remark on the whole session (the first one of its rows).
    SessionNote,
}

impl Field {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Category => "category",
            Self::Subcategory => "subcategory",
            Self::Manufacturer => "manufacturer",
            Self::Model => "model",
            Self::Calibre => "calibre",
            Self::SerialNumber => "serial_number",
            Self::Description => "description",
            Self::Remark => "remark",
            Self::Label => "label",
            Self::Quantity => "quantity",
            Self::ListPrice => "list_price",
            Self::PaidPrice => "paid_price",
            Self::PurchaseDate => "purchase_date",
            Self::Vendor => "vendor",
            Self::Url => "url",
            Self::ArticleNo => "article_no",
            Self::BoxNo => "box_no",
            Self::Rounds => "rounds",
            Self::RoundsUsed => "rounds_used",
            Self::RoundsRemaining => "rounds_remaining",
            Self::PricePerRound => "price_per_round",
            Self::LotNo => "lot_no",
            Self::Date => "date",
            Self::AmmoBrand => "ammo_brand",
            Self::Shots => "shots",
            Self::Defective => "defective",
            Self::DefectCause => "defect_cause",
            Self::Approximate => "approximate",
            Self::Place => "place",
            Self::Facility => "facility",
            Self::SessionNote => "session_note",
        }
    }

    /// Class A: its value is never part of an answer.
    #[must_use]
    pub fn sensitive(self) -> bool {
        matches!(self, Self::SerialNumber)
    }

    /// May be mapped to more than one column.
    #[must_use]
    pub fn repeatable(self) -> bool {
        matches!(self, Self::Remark)
    }
}
