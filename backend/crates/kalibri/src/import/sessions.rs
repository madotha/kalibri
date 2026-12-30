//! Sheets of kind [`SheetKind::Sessions`] (the usage sheet "Waffen Verbrauch", the export's
//! "Schiessdaten"; `concept/flows.md` 6, R-30): one session line per row, the history of the
//! shooting before Kalibri.
//!
//! - Rows with the same date, Ort and Anlage are one session (in the order of their first row;
//!   more than [`LINES_MAX`] lines make a second session of the same day and place). Ort and
//!   Anlage are lists (places, facilities within their place), resolved like the others.
//! - The weapon is matched among the inventory's weapons (kind `shooting`, not in the trash,
//!   disposed ones included) and the items of the same import: by the own label, else by the
//!   serial number (its keyed hash), else by Hersteller and Modell. Rows that name the same
//!   weapon (the same Hersteller, Modell, serial number and label, by their keys) are one
//!   [`Weapon`] of the preview; per weapon the user chooses ([`WeaponChoice`]): the item found or
//!   another one (`map`), `create` (a new item marked "zu ergänzen"), `create_borrowed` (the same
//!   as a Leihwaffe) or `foreign` (the line keeps the weapon as text). Not found: `foreign`
//!   unless chosen otherwise; found twice or more: an error until chosen.
//! - The ammunition is matched to a product of the inventory or of the same import: brand,
//!   calibre (after the lists are resolved, so "9mm Para/Luger" finds a product of "9mm Luger")
//!   and the name key of the description; without a calibre by brand and description, without
//!   a brand by calibre and description, each only when it points to one product. Else it is
//!   foreign ammunition: brand and description as text, with the calibre. The user may map it
//!   to a product or keep it as text ([`AmmoChoice`]).
//! - **No stock is booked**: the lines have `books_stock = false` and no movements, and the
//!   session is `history` (it stays so when edited). The ammunition sheet holds the rounds used
//!   per box already. The shots count for the weapon (M2.5).
//! - Columns: Verbrauch is the shots; Defekt the defective rounds (not among the shots) with
//!   their Ursache; "ungefähr" (a yes, `x`, `ca`) or a remark that starts with "ca." marks the
//!   counts as approximate. A serial number is never written into the text of a foreign weapon.

use std::collections::{HashMap, HashSet};

use kalibri_crypto::{FieldKeys, Zeroizing, field::normalise_serial};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use time::Date;
use utoipa::ToSchema;
use uuid::Uuid;

use super::{
    Field, SheetKind,
    items::{Ids, Problems, list_value},
    plan::{ImportList, ListEntry, ListRef, Problem, Resolved, RowCells, Severity},
    value,
};
use crate::{
    access::InventoryId,
    api::{
        items::{LABEL_MAX, MODEL_MAX, SERIAL_NUMBER_MAX},
        range_sessions::{
            DEFECT_CAUSE_MAX, FOREIGN_AMMO_MAX, FOREIGN_WEAPON_MAX, LINE_NOTE_MAX, NOTE_MAX,
            ROUNDS_MAX,
        },
    },
    error::ApiError,
    lists::name_key,
    sensitive, text,
};

pub use crate::api::range_sessions::LINES_MAX;

pub const FIELDS: &[Field] = &[
    Field::Date,
    Field::Manufacturer,
    Field::Model,
    Field::SerialNumber,
    Field::Label,
    Field::Calibre,
    Field::AmmoBrand,
    Field::Description,
    Field::Shots,
    Field::Defective,
    Field::DefectCause,
    Field::Approximate,
    Field::Place,
    Field::Facility,
    Field::Remark,
    Field::SessionNote,
];

pub const REQUIRED: &[Field] = &[Field::Date, Field::Shots];

/// The kind of sheet of this module.
pub const KIND: SheetKind = SheetKind::Sessions;

/// A weapon found twice or more: the user maps it.
pub const AMBIGUOUS: &str = "weapon_ambiguous";

/// The weapon a row names, as written.
pub struct WeaponText {
    /// Set by the plan: the same for every row that names this weapon (keyed, so it tells
    /// nothing of a serial number).
    pub key: String,
    pub manufacturer: Option<ListRef>,
    pub model: Option<String>,
    pub label: Option<String>,
    /// Class A.
    pub serial: Option<Zeroizing<String>>,
    /// Set by the plan: the keyed hash of the serial number (as `serial_bidx`).
    pub serial_index: Option<[u8; 32]>,
}

impl WeaponText {
    /// The parts that make a weapon one: maker, model, serial number (normalised), label, by
    /// their keys.
    #[must_use]
    pub fn key_parts(&self) -> [Vec<u8>; 4] {
        [
            self.manufacturer
                .as_ref()
                .map_or_default(|m| m.key.clone())
                .into_bytes(),
            self.model.as_deref().map_or_default(name_key).into_bytes(),
            self.serial
                .as_deref()
                .map_or_default(|s| normalise_serial(s).as_bytes().to_vec()),
            self.label
                .as_deref()
                .map_or_default(str::to_lowercase)
                .into_bytes(),
        ]
    }

    /// "Hersteller Modell (Kürzel)", as written; never the serial number.
    #[must_use]
    pub fn title(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        if let Some(maker) = &self.manufacturer {
            parts.push(&maker.name);
        }
        if let Some(model) = &self.model {
            parts.push(model);
        }
        let mut title = parts.join(" ");
        if let Some(label) = &self.label {
            if title.is_empty() {
                title.clone_from(label);
            } else {
                title = format!("{title} ({label})");
            }
        }
        title
    }
}

/// One usage row as it will be written.
pub struct LineRow {
    pub date: Date,
    pub place: Option<ListRef>,
    /// Its parent is the place's key.
    pub facility: Option<ListRef>,
    /// `None`: the row names no weapon (rounds handed to someone).
    pub weapon: Option<WeaponText>,
    pub calibre: Option<ListRef>,
    /// Marke, as written.
    pub brand: Option<String>,
    /// Beschreibung, as written (or the calibre's name when it is empty).
    pub description: String,
    pub shots: i32,
    pub defective: i32,
    pub defect_cause: Option<String>,
    pub approximate: bool,
    pub note: Option<String>,
    pub session_note: Option<String>,
    /// Set by [`check`]: the weapon (of [`Matching::weapons`]), the ammunition (of
    /// [`Matching::ammo`]) and the session (of [`Matching::sessions`]).
    pub weapon_at: Option<usize>,
    pub ammo_at: Option<usize>,
    pub session_at: Option<usize>,
}

impl std::fmt::Debug for LineRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LineRow([redacted])")
    }
}

impl LineRow {
    /// The list values the row names (the maker of its weapon only when the weapon is
    /// created: see [`crate::import::plan`]).
    pub fn list_refs(&self) -> impl Iterator<Item = &ListRef> {
        [
            self.calibre.as_ref(),
            self.place.as_ref(),
            self.facility.as_ref(),
        ]
        .into_iter()
        .flatten()
    }

    /// The key of its ammunition: brand, calibre and description by their keys.
    #[must_use]
    pub fn ammo_key(&self) -> String {
        format!(
            "{}/{}/{}",
            self.brand.as_deref().map_or_default(name_key),
            self.calibre.as_ref().map_or_default(|c| c.key.clone()),
            name_key(&self.description)
        )
    }
}

/// "ja", "x", "ca." and the like: the counts are approximate.
fn approximate(text: &str) -> Result<bool, value::Invalid> {
    match name_key(text).as_str() {
        "" | "nein" | "no" | "0" | "false" | "falsch" => Ok(false),
        "ja" | "yes" | "x" | "1" | "true" | "wahr" | "ca" | "circa" | "ungefähr" => Ok(true),
        _ if text.trim() == "~" => Ok(true),
        _ => Err(value::Invalid),
    }
}

/// A remark that starts with "ca." (or "circa", "ungefähr", "etwa") says the count is not
/// exact.
fn says_approximate(remark: &str) -> bool {
    remark.split_whitespace().next().is_some_and(|word| {
        matches!(
            name_key(word).as_str(),
            "ca" | "circa" | "ungefähr" | "etwa"
        )
    })
}

/// The remark columns: one value as it is; several each as "Header: value" on a line.
fn remark_of(cells: &RowCells<'_>, field: Field) -> String {
    let all: Vec<(&str, &str)> = cells.all(field).collect();
    if let [(_, only)] = all.as_slice() {
        return (*only).to_owned();
    }
    all.iter()
        .map(|(header, value)| {
            if header.is_empty() {
                (*value).to_owned()
            } else {
                format!("{header}: {value}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Reads one row. `None` when a required value is missing or unreadable (the problems say
/// which).
#[must_use]
#[allow(clippy::too_many_lines)] // one flat list of fields reads best
pub fn parse(cells: &RowCells<'_>) -> (Option<LineRow>, Vec<Problem>) {
    let mut problems = Problems::default();
    let date = match value::date(cells.get(Field::Date)) {
        Ok(Some(date)) => Some(date),
        Ok(None) => {
            problems.error(Field::Date, "required");
            None
        }
        Err(value::Invalid) => {
            problems.error(Field::Date, "invalid");
            None
        }
    };
    let place = list_value(&mut problems, cells, Field::Place, ImportList::Place, None);
    let facility = list_value(
        &mut problems,
        cells,
        Field::Facility,
        ImportList::Facility,
        place.as_ref().map(|p| p.key.clone()),
    );
    if facility.is_some() && place.is_none() && cells.get(Field::Place).is_empty() {
        problems.error(Field::Place, "required");
    }
    let manufacturer = list_value(
        &mut problems,
        cells,
        Field::Manufacturer,
        ImportList::Manufacturer,
        None,
    );
    let model = problems.text(
        Field::Model,
        cells.get(Field::Model).trim(),
        MODEL_MAX,
        false,
    );
    let label = problems.text(
        Field::Label,
        cells.get(Field::Label).trim(),
        LABEL_MAX,
        false,
    );
    let serial = {
        let serial = cells.get(Field::SerialNumber);
        if serial.is_empty() {
            None
        } else {
            if serial.chars().count() > SERIAL_NUMBER_MAX {
                problems.error(Field::SerialNumber, "too_long");
            } else if text::has_hidden(serial) || normalise_serial(serial).is_empty() {
                problems.error(Field::SerialNumber, "invalid");
            }
            Some(Zeroizing::new(serial.to_owned()))
        }
    };
    let weapon = (manufacturer.is_some() || model.is_some() || label.is_some() || serial.is_some())
        .then(|| WeaponText {
            key: String::new(),
            manufacturer,
            model,
            label,
            serial,
            serial_index: None,
        });
    let calibre = list_value(
        &mut problems,
        cells,
        Field::Calibre,
        ImportList::Calibre,
        None,
    );
    let brand = problems.text(
        Field::AmmoBrand,
        cells.get(Field::AmmoBrand).trim(),
        crate::api::lists::NAME_MAX,
        false,
    );
    let description = {
        let written = cells.get(Field::Description).trim();
        let written = if written.is_empty() || name_key(written).is_empty() {
            calibre.as_ref().map_or("", |c| c.name.as_str())
        } else {
            written
        };
        if written.is_empty() && brand.is_none() {
            problems.error(Field::Description, "required");
            None
        } else {
            Some(
                problems
                    .text(Field::Description, written, FOREIGN_AMMO_MAX, false)
                    .unwrap_or_default(),
            )
        }
    };
    let mut count =
        |field: Field, required: bool| match value::count(cells.get(field), 0, ROUNDS_MAX) {
            Ok(Some(n)) => Some(n),
            Ok(None) if required => {
                problems.error(field, "required");
                None
            }
            Ok(None) => Some(0),
            Err(value::Invalid) => {
                problems.error(field, "invalid");
                None
            }
        };
    let shots = count(Field::Shots, true);
    let defective = count(Field::Defective, false);
    let defect_cause = problems.text(
        Field::DefectCause,
        cells.get(Field::DefectCause).trim(),
        DEFECT_CAUSE_MAX,
        false,
    );
    if defect_cause.is_some() && defective == Some(0) {
        problems.error(Field::Defective, "required");
    }
    if let (Some(shots), Some(defective)) = (shots, defective)
        && i64::from(shots) + i64::from(defective) > i64::from(ROUNDS_MAX)
    {
        problems.error(Field::Defective, "invalid");
    }
    let remark = remark_of(cells, Field::Remark);
    let mut approximate = approximate(cells.get(Field::Approximate)).unwrap_or_else(|_| {
        problems.error(Field::Approximate, "invalid");
        false
    });
    approximate |= says_approximate(&remark);
    let note = problems.text(Field::Remark, remark.trim(), LINE_NOTE_MAX, true);
    let session_note = problems.text(
        Field::SessionNote,
        remark_of(cells, Field::SessionNote).trim(),
        NOTE_MAX,
        true,
    );
    let row = match (date, description, shots, defective) {
        (Some(date), Some(description), Some(shots), Some(defective)) => Some(LineRow {
            date,
            place,
            facility,
            weapon,
            calibre,
            brand,
            description,
            shots,
            defective,
            defect_cause,
            approximate,
            note,
            session_note,
            weapon_at: None,
            ammo_at: None,
            session_at: None,
        }),
        _ => None,
    };
    (row, problems.0)
}

/// What the user chose for a weapon of the preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum WeaponAction {
    /// An item of the inventory (`item_id`), or the one found.
    Map,
    /// A new item (own), marked "zu ergänzen".
    Create,
    /// A new item as a Leihwaffe, marked "zu ergänzen".
    CreateBorrowed,
    /// The lines keep the weapon as text (Fremdwaffe).
    Foreign,
}

/// A choice for one weapon of the preview (`weapons[].key`).
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct WeaponChoice {
    pub key: String,
    pub action: WeaponAction,
    /// For `map`: a weapon of the inventory (kind `shooting`, not in the trash). Left out: the
    /// one found.
    pub item_id: Option<Uuid>,
    /// For `create` and `create_borrowed`: a category of kind `shooting`. Left out: the first
    /// one ("Schusswaffe").
    pub category_id: Option<Uuid>,
}

/// A choice for one ammunition of the preview (`ammo[].key`).
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AmmoChoice {
    pub key: String,
    /// A product of the inventory. Left out (`null`): foreign ammunition, kept as text.
    pub ammo_type_id: Option<Uuid>,
}

/// A weapon of the inventory, as matching needs it.
#[derive(Debug, Clone)]
pub struct KnownWeapon {
    pub id: Uuid,
    /// "Hersteller Modell (Kürzel)".
    pub name: String,
    pub manufacturer_key: Option<String>,
    pub model_key: String,
    pub serial_index: Option<[u8; 32]>,
    /// Lower case.
    pub label: Option<String>,
}

/// Where a weapon of a line is: an item of the inventory, or one of the same import (by its
/// sheet and row).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WeaponRef {
    Existing(Uuid),
    Planned(super::ammo::RowRef),
}

/// What becomes of a weapon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WeaponDecision {
    Item(WeaponRef),
    Create {
        borrowed: bool,
        category: Uuid,
    },
    Foreign(String),
    /// Found twice or more and not chosen: its rows have an error.
    Undecided,
}

/// A weapon of the import.
#[derive(Debug)]
pub struct Weapon {
    pub key: String,
    pub title: String,
    pub manufacturer: Option<ListRef>,
    pub model: Option<String>,
    pub label: Option<String>,
    /// Class A: of its first row.
    pub serial: Option<Zeroizing<String>>,
    pub serial_index: Option<[u8; 32]>,
    /// The first calibre its rows name.
    pub calibre: Option<ListRef>,
    pub rows: u32,
    /// What matching found: one, several (their names), none.
    pub found: Vec<(WeaponRef, String)>,
    pub decision: WeaponDecision,
    /// The name of the item a `map` or a match uses.
    pub item_name: Option<String>,
}

/// What the preview shows of a weapon.
#[derive(Debug, Serialize, ToSchema)]
pub struct WeaponPreview {
    /// For `weapons[].key` of the plan.
    pub key: String,
    /// "Hersteller Modell (Kürzel)" as written in its first row.
    pub title: String,
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub label: Option<String>,
    /// Whether the rows name a serial number (never the number).
    pub has_serial: bool,
    pub calibre: Option<String>,
    /// Rows to import that name it.
    pub rows: u32,
    /// `found` (one weapon), `ambiguous` (several), `not_found`.
    pub status: WeaponStatus,
    /// What the commit does; `null` while a weapon found twice is not chosen.
    pub action: Option<WeaponAction>,
    /// For `map`: the weapon used, an item of the inventory (`id`) or one of this import
    /// (`id` null).
    pub item: Option<WeaponItem>,
    /// For `ambiguous`: the weapons of the inventory it may be.
    pub candidates: Vec<ListEntry>,
    /// For `foreign`: the text the lines keep.
    pub foreign_weapon: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum WeaponStatus {
    Found,
    Ambiguous,
    NotFound,
}

/// A weapon a line uses.
#[derive(Debug, Serialize, ToSchema)]
pub struct WeaponItem {
    pub id: Option<Uuid>,
    pub name: String,
}

impl Weapon {
    #[must_use]
    pub fn preview(&self) -> WeaponPreview {
        let status = match self.found.len() {
            0 => WeaponStatus::NotFound,
            1 => WeaponStatus::Found,
            _ => WeaponStatus::Ambiguous,
        };
        let (action, item, foreign_weapon) = match &self.decision {
            WeaponDecision::Item(at) => (
                Some(WeaponAction::Map),
                Some(WeaponItem {
                    id: match at {
                        WeaponRef::Existing(id) => Some(*id),
                        WeaponRef::Planned(_) => None,
                    },
                    name: self.item_name.clone().unwrap_or_default(),
                }),
                None,
            ),
            WeaponDecision::Create { borrowed, .. } => (
                Some(if *borrowed {
                    WeaponAction::CreateBorrowed
                } else {
                    WeaponAction::Create
                }),
                None,
                None,
            ),
            WeaponDecision::Foreign(text) => {
                (Some(WeaponAction::Foreign), None, Some(text.clone()))
            }
            WeaponDecision::Undecided => (None, None, None),
        };
        WeaponPreview {
            key: self.key.clone(),
            title: self.title.clone(),
            manufacturer: self.manufacturer.as_ref().map(|m| m.name.clone()),
            model: self.model.clone(),
            label: self.label.clone(),
            has_serial: self.serial.is_some(),
            calibre: self.calibre.as_ref().map(|c| c.name.clone()),
            rows: self.rows,
            status,
            action,
            item,
            candidates: if self.found.len() > 1 {
                self.found
                    .iter()
                    .filter_map(|(at, name)| match at {
                        WeaponRef::Existing(id) => Some(ListEntry {
                            id: *id,
                            name: name.clone(),
                        }),
                        WeaponRef::Planned(_) => None,
                    })
                    .collect()
            } else {
                Vec::new()
            },
            foreign_weapon,
        }
    }
}

/// A product a line uses: of the inventory, or one the same import creates (an index of the
/// plan's products).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProductRef {
    Existing(Uuid),
    Planned(usize),
}

/// An ammunition of the import.
#[derive(Debug)]
pub struct Ammo {
    pub key: String,
    pub brand: Option<String>,
    pub calibre: Option<ListRef>,
    pub description: String,
    pub rows: u32,
    /// The product found, with its name.
    pub found: Option<(ProductRef, String)>,
    /// The product used, with its name; `None`: foreign ammunition.
    pub product: Option<(ProductRef, String)>,
    /// The text of foreign ammunition: brand and description.
    pub foreign: String,
}

/// What the preview shows of an ammunition.
#[derive(Debug, Serialize, ToSchema)]
pub struct AmmoPreview {
    /// For `ammo[].key` of the plan.
    pub key: String,
    pub brand: Option<String>,
    pub calibre: Option<String>,
    pub description: String,
    pub rows: u32,
    /// Whether a product was found.
    pub found: bool,
    /// `use_existing`: the lines name the product; `foreign`: the text.
    pub action: AmmoAction,
    /// The product used: of the inventory (`id`), or one this import creates (`id` null).
    pub product: Option<WeaponItem>,
    /// For `foreign`: the text the lines keep.
    pub foreign_ammo: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AmmoAction {
    UseExisting,
    Foreign,
}

impl Ammo {
    #[must_use]
    pub fn preview(&self) -> AmmoPreview {
        AmmoPreview {
            key: self.key.clone(),
            brand: self.brand.clone(),
            calibre: self.calibre.as_ref().map(|c| c.name.clone()),
            description: self.description.clone(),
            rows: self.rows,
            found: self.found.is_some(),
            action: if self.product.is_some() {
                AmmoAction::UseExisting
            } else {
                AmmoAction::Foreign
            },
            product: self.product.as_ref().map(|(at, name)| WeaponItem {
                id: match at {
                    ProductRef::Existing(id) => Some(*id),
                    ProductRef::Planned(_) => None,
                },
                name: name.clone(),
            }),
            foreign_ammo: self.product.is_none().then(|| self.foreign.clone()),
        }
    }
}

/// A session the commit creates.
#[derive(Debug)]
pub struct Session {
    pub date: Date,
    pub place: Option<ListRef>,
    pub facility: Option<ListRef>,
    pub note: Option<String>,
    pub lines: usize,
}

/// The weapons, ammunition and sessions of the usage rows.
#[derive(Debug, Default)]
pub struct Matching {
    pub weapons: Vec<Weapon>,
    pub ammo: Vec<Ammo>,
    pub sessions: Vec<Session>,
}

/// A weapon of the same import (an item row of kind `shooting`).
#[derive(Debug, Clone)]
pub struct PlannedWeapon {
    pub at: super::ammo::RowRef,
    pub name: String,
    pub manufacturer_key: Option<String>,
    pub model_key: String,
    pub serial_index: Option<[u8; 32]>,
    pub label: Option<String>,
}

/// The weapons a weapon of a row may be: by its label, else its serial number, else maker and
/// model; each step only when it finds one, the last also when it finds several (ambiguous).
fn candidates(
    weapon: &WeaponText,
    known: &[KnownWeapon],
    planned: &[PlannedWeapon],
) -> Vec<(WeaponRef, String)> {
    struct Candidate<'a> {
        at: WeaponRef,
        name: &'a str,
        maker: Option<&'a str>,
        model: &'a str,
        serial: Option<&'a [u8; 32]>,
        label: Option<&'a str>,
    }
    let all: Vec<Candidate<'_>> = known
        .iter()
        .map(|k| Candidate {
            at: WeaponRef::Existing(k.id),
            name: &k.name,
            maker: k.manufacturer_key.as_deref(),
            model: &k.model_key,
            serial: k.serial_index.as_ref(),
            label: k.label.as_deref(),
        })
        .chain(planned.iter().map(|p| Candidate {
            at: WeaponRef::Planned(p.at),
            name: &p.name,
            maker: p.manufacturer_key.as_deref(),
            model: &p.model_key,
            serial: p.serial_index.as_ref(),
            label: p.label.as_deref(),
        }))
        .collect();
    let pick = |found: Vec<&Candidate<'_>>| -> Vec<(WeaponRef, String)> {
        found
            .into_iter()
            .map(|c| (c.at, c.name.to_owned()))
            .collect()
    };
    if let Some(label) = weapon.label.as_deref().map(str::to_lowercase) {
        let found: Vec<&Candidate<'_>> = all
            .iter()
            .filter(|c| c.label == Some(label.as_str()))
            .collect();
        if found.len() == 1 {
            return pick(found);
        }
    }
    if let Some(serial) = &weapon.serial_index {
        let found: Vec<&Candidate<'_>> = all.iter().filter(|c| c.serial == Some(serial)).collect();
        if found.len() == 1 {
            return pick(found);
        }
    }
    let Some(model) = weapon.model.as_deref().map(name_key) else {
        return Vec::new();
    };
    let maker = weapon.manufacturer.as_ref().map(|m| m.key.as_str());
    let found: Vec<&Candidate<'_>> = all
        .iter()
        .filter(|c| {
            c.model == model
                && match (maker, c.maker) {
                    (Some(a), Some(b)) => a == b,
                    _ => true,
                }
        })
        .collect();
    if found.len() > 1
        && let Some(serial) = &weapon.serial_index
    {
        let narrowed: Vec<&Candidate<'_>> = found
            .iter()
            .copied()
            .filter(|c| c.serial == Some(serial))
            .collect();
        if narrowed.len() == 1 {
            return pick(narrowed);
        }
    }
    pick(found)
}

/// What weapon matching needs besides the rows.
pub struct WeaponContext<'a> {
    pub known: &'a [KnownWeapon],
    pub planned: &'a [PlannedWeapon],
    /// The categories of kind `shooting` by ID, the first (by sort) the default for new items.
    pub categories: &'a [ListEntry],
    pub choices: &'a [WeaponChoice],
}

/// The text a foreign weapon keeps: maker and model, else the label; never the serial number.
fn foreign_text(weapon: &WeaponText) -> String {
    let title = weapon.title();
    title.chars().take(FOREIGN_WEAPON_MAX).collect()
}

/// Groups the rows' weapons and decides each (step 1 of [`check`]; the plan needs the
/// decisions before the lists are resolved, for the makers of new items). `rows` are the rows
/// to import. Returns the weapons; sets each row's `weapon_at`.
pub fn weapons(
    rows: &mut [(&mut LineRow, &mut Vec<Problem>)],
    context: &WeaponContext<'_>,
) -> Result<Vec<Weapon>, ApiError> {
    let mut weapons: Vec<Weapon> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for (row, _) in rows.iter_mut() {
        let calibre = row.calibre.clone();
        let Some(weapon) = &row.weapon else { continue };
        let at = *index.entry(weapon.key.clone()).or_insert_with(|| {
            weapons.push(Weapon {
                key: weapon.key.clone(),
                title: weapon.title(),
                manufacturer: weapon.manufacturer.clone(),
                model: weapon.model.clone(),
                label: weapon.label.clone(),
                serial: weapon.serial.clone(),
                serial_index: weapon.serial_index,
                calibre: None,
                rows: 0,
                found: candidates(weapon, context.known, context.planned),
                decision: WeaponDecision::Undecided,
                item_name: None,
            });
            weapons.len() - 1
        });
        let found = &mut weapons[at];
        found.rows += 1;
        if found.calibre.is_none() {
            found.calibre = calibre;
        }
        row.weapon_at = Some(at);
    }
    for weapon in &mut weapons {
        let choice = context.choices.iter().find(|c| c.key == weapon.key);
        weapon.decision = match choice.map(|c| (c.action, c.item_id, c.category_id)) {
            Some((WeaponAction::Map, Some(id), _)) => {
                let known = context
                    .known
                    .iter()
                    .find(|k| k.id == id)
                    .ok_or(ApiError::NotFound)?;
                weapon.item_name = Some(known.name.clone());
                WeaponDecision::Item(WeaponRef::Existing(id))
            }
            Some((WeaponAction::Create | WeaponAction::CreateBorrowed, _, category)) => {
                let category = match category {
                    Some(id) => {
                        context
                            .categories
                            .iter()
                            .find(|c| c.id == id)
                            .ok_or(ApiError::NotFound)?
                            .id
                    }
                    None => {
                        context
                            .categories
                            .first()
                            .ok_or_else(|| ApiError::field("weapons", "no_weapon_category"))?
                            .id
                    }
                };
                WeaponDecision::Create {
                    borrowed: choice.is_some_and(|c| c.action == WeaponAction::CreateBorrowed),
                    category,
                }
            }
            Some((WeaponAction::Foreign, _, _)) => WeaponDecision::Foreign(String::new()),
            // The one found (also `map` without an item).
            _ if weapon.found.len() == 1 => {
                weapon.item_name = Some(weapon.found[0].1.clone());
                WeaponDecision::Item(weapon.found[0].0)
            }
            _ if weapon.found.len() > 1 => WeaponDecision::Undecided,
            _ => WeaponDecision::Foreign(String::new()),
        };
    }
    // The texts of foreign weapons, and the problems of the rows.
    for (row, problems) in rows.iter_mut() {
        let (Some(at), Some(text)) = (row.weapon_at, row.weapon.as_ref()) else {
            continue;
        };
        let weapon = &mut weapons[at];
        match &mut weapon.decision {
            WeaponDecision::Foreign(foreign) => {
                if foreign.is_empty() {
                    *foreign = foreign_text(text);
                }
                if foreign.is_empty() {
                    // Only a serial number: it never goes into a text.
                    problems.push(error(Field::Model, "required"));
                }
            }
            WeaponDecision::Create { .. } if text.model.is_none() => {
                problems.push(error(Field::Model, "required"));
            }
            WeaponDecision::Undecided => problems.push(error(Field::Model, AMBIGUOUS)),
            _ => {}
        }
    }
    Ok(weapons)
}

fn error(field: Field, code: &'static str) -> Problem {
    Problem {
        field: Some(field),
        code,
        severity: Severity::Error,
    }
}

/// What ammunition matching needs of the plan.
pub trait Products {
    /// How a list value is resolved, if it is.
    fn resolved(&self, value: &ListRef) -> Option<Resolved>;
    /// The brand of this key: an entry of the inventory, or one the import creates.
    fn brand(&self, key: &str) -> Option<Resolved>;
    /// Every product of the inventory and of the import: where it is, its brand, calibre, name
    /// key and name.
    fn products(&self) -> Vec<(ProductRef, Resolved, Resolved, String, String)>;
    /// A product of the inventory by its ID, with its name.
    fn existing(&self, id: Uuid) -> Option<String>;
}

/// The product an ammunition names: brand, calibre and description; without a calibre brand
/// and description, without a brand calibre and description; each only when it finds one.
fn product_of(row: &LineRow, products: &impl Products) -> Option<(ProductRef, String)> {
    let key = name_key(&row.description);
    let brand = row.brand.as_deref().map(name_key).filter(|k| !k.is_empty());
    let brand = match brand {
        Some(brand) => Some(products.brand(&brand)?),
        None => None,
    };
    let calibre = match &row.calibre {
        Some(calibre) => Some(products.resolved(calibre)?),
        None => None,
    };
    if brand.is_none() && calibre.is_none() {
        return None;
    }
    let found: Vec<(ProductRef, String)> = products
        .products()
        .into_iter()
        .filter(|(_, b, c, k, _)| {
            *k == key
                && brand.is_none_or(|brand| brand == *b)
                && calibre.is_none_or(|cal| cal == *c)
        })
        .map(|(at, _, _, _, name)| (at, name))
        .collect();
    match found.as_slice() {
        [one] => Some(one.clone()),
        _ => None,
    }
}

/// Groups the rows' ammunition, matches and decides each, groups the rows into sessions (step
/// 2 of [`check`], after the lists are resolved). Sets each row's `ammo_at` and `session_at`.
pub fn ammo_and_sessions(
    rows: &mut [(&mut LineRow, &mut Vec<Problem>)],
    products: &impl Products,
    choices: &[AmmoChoice],
) -> Result<(Vec<Ammo>, Vec<Session>), ApiError> {
    let mut ammo: Vec<Ammo> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for (row, _) in rows.iter_mut() {
        let key = row.ammo_key();
        let at = if let Some(at) = index.get(&key) {
            *at
        } else {
            let found = product_of(row, products);
            let product = match choices.iter().find(|c| c.key == key) {
                Some(AmmoChoice {
                    ammo_type_id: Some(id),
                    ..
                }) => Some((
                    ProductRef::Existing(*id),
                    products.existing(*id).ok_or(ApiError::NotFound)?,
                )),
                Some(AmmoChoice {
                    ammo_type_id: None, ..
                }) => None,
                None => found.clone(),
            };
            let foreign = match &row.brand {
                Some(brand) if !name_key(&row.description).starts_with(&name_key(brand)) => {
                    format!("{brand} {}", row.description)
                }
                _ => row.description.clone(),
            };
            ammo.push(Ammo {
                key: key.clone(),
                brand: row.brand.clone(),
                calibre: row.calibre.clone(),
                description: row.description.clone(),
                rows: 0,
                found,
                product,
                foreign,
            });
            index.insert(key, ammo.len() - 1);
            ammo.len() - 1
        };
        ammo[at].rows += 1;
        row.ammo_at = Some(at);
    }
    for (row, problems) in rows.iter_mut() {
        if let Some(at) = row.ammo_at
            && ammo[at].product.is_none()
            && ammo[at].foreign.chars().count() > FOREIGN_AMMO_MAX
        {
            problems.push(error(Field::Description, "too_long"));
        }
    }
    // Sessions: the same date, Ort and Anlage, in the order of their first row.
    let mut sessions: Vec<Session> = Vec::new();
    let mut open: HashMap<(Date, Option<String>, Option<String>), usize> = HashMap::new();
    for (row, _) in rows.iter_mut() {
        let key = (
            row.date,
            row.place.as_ref().map(|p| p.key.clone()),
            row.facility.as_ref().map(|f| f.key.clone()),
        );
        let at = match open.get(&key) {
            Some(&at) if sessions[at].lines < LINES_MAX => at,
            _ => {
                sessions.push(Session {
                    date: row.date,
                    place: row.place.clone(),
                    facility: row.facility.clone(),
                    note: None,
                    lines: 0,
                });
                open.insert(key, sessions.len() - 1);
                sessions.len() - 1
            }
        };
        let session = &mut sessions[at];
        session.lines += 1;
        if session.note.is_none() {
            session.note.clone_from(&row.session_note);
        }
        row.session_at = Some(at);
    }
    Ok((ammo, sessions))
}

/// The IDs the commit gave: list entries, items of the same import (by their row), products.
pub trait Written: Ids {
    fn item(&self, at: super::ammo::RowRef) -> Result<Uuid, ApiError>;
    fn product(&self, n: usize) -> Result<Uuid, ApiError>;
}

/// Creates the weapons the user chose to create, each "zu ergänzen", its serial number sealed
/// for its row. Their IDs, by the weapon's position (`None` for the others).
pub async fn write_weapons(
    tx: &mut PgConnection,
    scope: InventoryId,
    keys: &FieldKeys,
    batch: Uuid,
    weapons: &[Weapon],
    ids: &impl Ids,
) -> Result<Vec<Option<Uuid>>, ApiError> {
    let mut created = Vec::with_capacity(weapons.len());
    for weapon in weapons {
        let WeaponDecision::Create { borrowed, category } = weapon.decision else {
            created.push(None);
            continue;
        };
        let id = Uuid::now_v7();
        let serial = weapon
            .serial
            .as_ref()
            .map(|serial| sensitive::SERIAL_NUMBER.seal(keys, id, scope.get(), serial));
        let serial_bidx = weapon.serial_index.map(|hash| hash.to_vec());
        let manufacturer = weapon
            .manufacturer
            .as_ref()
            .map(|m| ids.id(m))
            .transpose()?;
        sqlx::query!(
            "INSERT INTO items (id, inventory_id, category_id, manufacturer_id, model, label,
                                serial_number_enc, serial_bidx, ownership, to_complete,
                                import_batch_id)
             VALUES ($1, $2, $3, $4, $5,
                     (SELECT $6::text WHERE NOT EXISTS (SELECT 1 FROM items
                        WHERE inventory_id = $2 AND lower(label) = lower($6::text))),
                     $7, $8, $9, true, $10)",
            id,
            scope.get(),
            category,
            manufacturer,
            weapon.model.as_deref().unwrap_or_default(),
            weapon.label,
            serial,
            serial_bidx,
            if borrowed { "borrowed" } else { "own" },
            batch,
        )
        .execute(&mut *tx)
        .await?;
        if let Some(calibre) = &weapon.calibre {
            sqlx::query!(
                "INSERT INTO item_calibres (inventory_id, item_id, calibre_id, is_primary)
                 VALUES ($1, $2, $3, true)",
                scope.get(),
                id,
                ids.id(calibre)?,
            )
            .execute(&mut *tx)
            .await?;
        }
        created.push(Some(id));
    }
    Ok(created)
}

/// Writes the sessions of the batch with their lines (`history`, no stock booked). `rows` are
/// the usage rows to import, in the order of the file.
#[allow(clippy::too_many_arguments)]
pub async fn write(
    tx: &mut PgConnection,
    scope: InventoryId,
    batch: Uuid,
    matching: &Matching,
    rows: &[&LineRow],
    created: &[Option<Uuid>],
    ids: &impl Written,
) -> Result<(), ApiError> {
    let mut session_ids: Vec<Uuid> = Vec::with_capacity(matching.sessions.len());
    for session in &matching.sessions {
        let place = session.place.as_ref().map(|p| ids.id(p)).transpose()?;
        let facility = session.facility.as_ref().map(|f| ids.id(f)).transpose()?;
        let id = sqlx::query_scalar!(
            "INSERT INTO range_sessions (inventory_id, date, place_id, facility_id, note,
                                         history, import_batch_id)
             VALUES ($1, $2, $3, $4, $5, true, $6) RETURNING id",
            scope.get(),
            session.date,
            place,
            facility,
            session.note,
            batch,
        )
        .fetch_one(&mut *tx)
        .await?;
        session_ids.push(id);
    }
    // Whether the rounds of a product are used again (its `consumed` counts the defective
    // ones only then).
    let mut product_ids: Vec<Uuid> = Vec::new();
    for ammo in &matching.ammo {
        product_ids.push(match ammo.product {
            Some((ProductRef::Existing(id), _)) => id,
            Some((ProductRef::Planned(n), _)) => ids.product(n)?,
            None => Uuid::nil(),
        });
    }
    let reusable: HashSet<Uuid> = sqlx::query_scalar!(
        "SELECT id FROM ammo_types WHERE inventory_id = $1 AND id = ANY($2) AND reusable",
        scope.get(),
        &product_ids,
    )
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .collect();
    let mut sort: Vec<i32> = vec![0; session_ids.len()];
    for row in rows {
        let (Some(session), Some(ammo_at)) = (row.session_at, row.ammo_at) else {
            return Err(ApiError::Internal("a usage row without its session".into()));
        };
        let (item, foreign_weapon) = match row.weapon_at.map(|at| (&matching.weapons[at], at)) {
            None => (None, None),
            Some((weapon, at)) => match &weapon.decision {
                WeaponDecision::Item(WeaponRef::Existing(id)) => (Some(*id), None),
                WeaponDecision::Item(WeaponRef::Planned(row)) => (Some(ids.item(*row)?), None),
                WeaponDecision::Create { .. } => (created.get(at).copied().flatten(), None),
                WeaponDecision::Foreign(text) => (None, Some(text.clone())),
                WeaponDecision::Undecided => {
                    return Err(ApiError::Internal("a weapon not decided".into()));
                }
            },
        };
        let ammo = &matching.ammo[ammo_at];
        let product = ammo.product.as_ref().map(|_| product_ids[ammo_at]);
        let (foreign_ammo, foreign_calibre) = match product {
            Some(_) => (None, None),
            None => (
                Some(ammo.foreign.clone()),
                row.calibre.as_ref().map(|c| ids.id(c)).transpose()?,
            ),
        };
        let consumed = kalibri_calc::consumed(
            i64::from(row.shots),
            i64::from(row.defective),
            None,
            product.is_some_and(|p| reusable.contains(&p)),
        )
        .ok()
        .and_then(|n| i32::try_from(n).ok())
        .ok_or_else(|| ApiError::Internal("the rounds of a usage row".into()))?;
        sqlx::query!(
            "INSERT INTO session_lines (inventory_id, session_id, sort, item_id, foreign_weapon,
                    ammo_type_id, foreign_ammo, foreign_calibre_id, shots, consumed,
                    approximate, books_stock, note, defective, defect_cause)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, false, $12, $13, $14)",
            scope.get(),
            session_ids[session],
            sort[session],
            item,
            foreign_weapon,
            product,
            foreign_ammo,
            foreign_calibre,
            row.shots,
            consumed,
            row.approximate,
            row.note,
            row.defective,
            row.defect_cause,
        )
        .execute(&mut *tx)
        .await?;
        sort[session] += 1;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_row(cells: &[(Field, &str, &str)]) -> (Option<LineRow>, Vec<(Field, &'static str)>) {
        let row = RowCells::new(cells.to_vec());
        let (data, problems) = parse(&row);
        (
            data,
            problems
                .into_iter()
                .map(|p| (p.field.unwrap(), p.code))
                .collect(),
        )
    }

    #[test]
    fn a_usage_row_is_read_with_its_weapon_and_ammunition() {
        let (row, problems) = parse_row(&[
            (Field::Date, "Datum", "04.05.2024"),
            (Field::Manufacturer, "Hersteller", "MUSTER ARMS"),
            (Field::Model, "Modell", "P 10"),
            (Field::SerialNumber, "Seriennummer", "DEMO-0001"),
            (Field::Calibre, "Grösse", "9mm Para/Luger"),
            (Field::AmmoBrand, "Marke", "Muster Munition"),
            (Field::Description, "Beschreibung", "FMJ 124gr"),
            (Field::Shots, "Verbrauch", "50"),
            (Field::Place, "Ort", "Schiessanlage Beispiel"),
            (Field::Facility, "Anlage", "25m"),
            (Field::Remark, "Bemerkung", "ca., Person 2 hat geschossen"),
        ]);
        assert_eq!(problems, []);
        let row = row.unwrap();
        assert_eq!(row.date, time::macros::date!(2024 - 05 - 04));
        assert_eq!(row.shots, 50);
        assert!(row.approximate);
        assert_eq!(row.note.as_deref(), Some("ca., Person 2 hat geschossen"));
        assert_eq!(
            row.facility.as_ref().unwrap().parent.as_deref(),
            Some("schiessanlagebeispiel")
        );
        let weapon = row.weapon.as_ref().unwrap();
        assert_eq!(weapon.title(), "MUSTER ARMS P 10");
        assert_eq!(row.ammo_key(), "mustermunition/9mmparaluger/fmj124gr");
        assert!(!format!("{row:?}").contains("DEMO"));
    }

    #[test]
    fn missing_and_invalid_values_are_problems() {
        let (row, problems) = parse_row(&[
            (Field::Date, "Datum", "morgen"),
            (Field::Shots, "Verbrauch", ""),
            (Field::Defective, "Defekt", "0"),
            (Field::DefectCause, "Ursache", "Zündversager"),
            (Field::Approximate, "ungefähr", "vielleicht"),
            (Field::Facility, "Anlage", "25m"),
        ]);
        assert!(row.is_none());
        for expected in [
            (Field::Date, "invalid"),
            (Field::Shots, "required"),
            (Field::Defective, "required"),
            (Field::Approximate, "invalid"),
            (Field::Place, "required"),
            (Field::Description, "required"),
        ] {
            assert!(problems.contains(&expected), "{expected:?} in {problems:?}");
        }
        // Without a description the calibre names the ammunition.
        let (row, problems) = parse_row(&[
            (Field::Date, "Datum", "2024-05-04"),
            (Field::Calibre, "Grösse", "12/70"),
            (Field::Shots, "Verbrauch", "25"),
            (Field::Defective, "Defekt", "2"),
        ]);
        assert_eq!(problems, []);
        let row = row.unwrap();
        assert_eq!(row.description, "12/70");
        assert_eq!(row.defective, 2);
        assert!(row.weapon.is_none());
    }

    fn weapon(maker: &str, model: &str, label: &str, serial: Option<u8>) -> WeaponText {
        WeaponText {
            key: String::new(),
            manufacturer: (!maker.is_empty()).then(|| ListRef {
                list: ImportList::Manufacturer,
                parent: None,
                key: name_key(maker),
                name: maker.to_owned(),
            }),
            model: (!model.is_empty()).then(|| model.to_owned()),
            label: (!label.is_empty()).then(|| label.to_owned()),
            serial: serial.map(|s| Zeroizing::new(format!("DEMO-{s}"))),
            serial_index: serial.map(|s| [s; 32]),
        }
    }

    fn known(name: &str, maker: &str, model: &str, label: &str, serial: Option<u8>) -> KnownWeapon {
        KnownWeapon {
            id: Uuid::now_v7(),
            name: name.to_owned(),
            manufacturer_key: (!maker.is_empty()).then(|| name_key(maker)),
            model_key: name_key(model),
            serial_index: serial.map(|s| [s; 32]),
            label: (!label.is_empty()).then(|| label.to_lowercase()),
        }
    }

    #[test]
    fn weapons_are_found_by_label_serial_or_maker_and_model() {
        let all = [
            known("A", "Muster Arms", "P 10", "P10", Some(1)),
            known("B", "Muster Arms", "Flinte", "", Some(9)),
            known("C", "Beispiel Werke", "Flinte", "", Some(9)),
            known("D", "Muster Arms", "P 12", "", None),
        ];
        let names = |w: &WeaponText| -> Vec<String> {
            candidates(w, &all, &[])
                .into_iter()
                .map(|(_, n)| n)
                .collect()
        };
        assert_eq!(names(&weapon("", "", "p10", None)), ["A"]);
        assert_eq!(names(&weapon("MUSTER ARMS", "P10", "", None)), ["A"]);
        assert_eq!(names(&weapon("", "", "", Some(1))), ["A"]);
        // A serial number two items have (a placeholder): maker and model decide.
        assert_eq!(
            names(&weapon("Beispiel Werke", "Flinte", "", Some(9))),
            ["C"]
        );
        // Without the maker: both.
        assert_eq!(names(&weapon("", "Flinte", "", None)), ["B", "C"]);
        assert_eq!(names(&weapon("Demo", "Stgw", "", None)), [] as [String; 0]);
        // Only a serial number that no item has: nothing.
        assert_eq!(names(&weapon("", "", "", Some(5))), [] as [String; 0]);
    }
}
