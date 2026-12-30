//! The plan of an import: what the preview shows and what the commit writes, made by one
//! function from the upload, the user's choices and the inventory as it is ([`Context`]).
//!
//! 1. The choices are checked: sheets, header rows, columns, required fields (`422`).
//! 2. Every row with a value below the header row is read by its kind's `parse`. A row the user
//!    excluded, or one that a batch imported before ([`super::fingerprint`]; unless the user
//!    asks to import it again), is shown but not imported and has no problems.
//! 3. The list values of the rows to import are resolved: an entry with the same name key
//!    (calibres: also an alias), an entry the user chose instead (`use_id`), else a proposal
//!    (M1.12; the user may decline it with `take_proposal: false`), else a new entry with the
//!    first spelling in the file. Proposals: a calibre spelled like one of the inventory
//!    ([`super::similar`]) is that calibre, its spelling recorded as an alias (`alias`); a
//!    subcategory of an accessory category named under another Art (a suppressor under
//!    "Schusswaffe") is that subcategory, its rows go to the accessory category (`move`).
//! 4. The kind's `check` adds the rules across rows and against the inventory; for boxes the
//!    products and their numbers ([`super::ammo`]), with the user's choices per box
//!    ([`BoxChoice`]).
//! 5. Usage rows ([`super::sessions`]): their weapons are matched and decided before the lists
//!    are resolved (a weapon the user creates brings its maker into the lists); their
//!    ammunition and sessions after, with the products of the same import.
//! 6. A row with an error blocks the commit (`ready` is false) until it is fixed in the file,
//!    resolved by a choice or excluded. Warnings do not block.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use kalibri_crypto::FieldKeys;
use serde::{Deserialize, Serialize};
use time::Date;
use utoipa::ToSchema;
use uuid::Uuid;

use super::{
    Field, SheetKind,
    ammo::{self, ExistingProduct, ProductPreview, RowRef},
    fingerprint, items, sessions, similar,
    store::Upload,
};
use crate::{
    db::lists::{ItemKind, VendorKind},
    error::{ApiError, FieldError},
};

/// The choices of the wizard, the same for the preview and the commit.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanRequest {
    /// The sheets to import; the others are skipped.
    pub sheets: Vec<SheetRequest>,
    /// Choices for list values; a value without one takes the proposal of the preview.
    #[serde(default)]
    pub lists: Vec<ListChoice>,
    /// Choices for single boxes of an ammunition sheet: how a number that is a duplicate within
    /// its product is resolved, or another product for the box.
    #[serde(default)]
    pub boxes: Vec<BoxChoice>,
    /// Choices for the weapons of usage rows (`weapons[].key` of the preview); a weapon without
    /// one is the one found, else foreign.
    #[serde(default)]
    pub weapons: Vec<sessions::WeaponChoice>,
    /// Choices for the ammunition of usage rows (`ammo[].key` of the preview); without one the
    /// product found is used, else the text is kept.
    #[serde(default)]
    pub ammo: Vec<sessions::AmmoChoice>,
}

/// A choice for one box (one row of a sheet of kind `ammo`). A duplicate number within a
/// product (`products[].duplicates` in the preview) is resolved by one of: `renumber` on all
/// but one of its rows, a `description` that puts the box into another product, or leaving the
/// row out (`exclude_rows`).
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct BoxChoice {
    /// The sheet's position in the upload, from 0.
    pub sheet: u32,
    /// The row, from 1 as in the spreadsheet program.
    pub row: u32,
    /// The box gets the next number of its product (after its highest one) instead of the
    /// number in the file.
    #[serde(default)]
    pub renumber: bool,
    /// The box belongs to the product of this description (same brand and calibre) instead of
    /// the one in the file: a product of its own when no other box or product has it.
    pub description: Option<String>,
}

/// One sheet to import.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SheetRequest {
    /// The sheet's position in the upload, from 0.
    pub sheet: u32,
    pub kind: SheetKind,
    /// The row of the headers, from 1 as in the spreadsheet program; the rows below it are
    /// imported.
    pub header_row: u32,
    /// The columns to import, each with its field; a column not named is skipped.
    pub columns: Vec<ColumnRequest>,
    /// Rows (numbered from 1) not to import.
    #[serde(default)]
    pub exclude_rows: Vec<u32>,
    /// Rows (numbered from 1) imported before that are to be imported again.
    #[serde(default)]
    pub import_again_rows: Vec<u32>,
}

#[derive(Debug, Clone, Copy, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ColumnRequest {
    /// From 0 (A is 0).
    pub column: u32,
    pub field: Field,
}

/// A list an import resolves values in.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ImportList {
    Category,
    Subcategory,
    Manufacturer,
    Vendor,
    Calibre,
    /// The Art of a box: a category of scope `ammo`.
    AmmoCategory,
    /// Ort of a usage row.
    Place,
    /// Anlage of a usage row, within its place.
    Facility,
}

/// What to do with one value of a list.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ListChoice {
    pub list: ImportList,
    /// The value's `key` from the preview.
    pub key: String,
    /// For a subcategory: the `parent_key` from the preview (its category); for a facility its
    /// place.
    pub parent_key: Option<String>,
    /// Use this entry of the list instead (of this inventory; for a subcategory one of its
    /// category, for a facility one of its place). Left out: the entry with the same key, else
    /// a new one.
    pub use_id: Option<Uuid>,
    /// For a new category: its kind (else `shooting` when one of its rows has a calibre, else
    /// `other`).
    pub category_kind: Option<ItemKind>,
    /// For a new vendor: its kind (else `shop`).
    pub vendor_kind: Option<VendorKind>,
    /// `false`: decline the proposal of the preview (`alias` or `move`); the value is created
    /// (a subcategory: under its own Art). Default `true`.
    pub take_proposal: Option<bool>,
    /// For a calibre that becomes an existing calibre under another spelling (a proposal or
    /// `use_id`): record the spelling as an alias of it, so that it is found next time. Default
    /// `true`.
    pub alias: Option<bool>,
}

/// The cells of one row that are mapped, with their field and header.
pub struct RowCells<'a> {
    cells: Vec<(Field, &'a str, &'a str)>,
}

impl<'a> RowCells<'a> {
    #[must_use]
    pub fn new(cells: Vec<(Field, &'a str, &'a str)>) -> Self {
        Self { cells }
    }

    /// The value of a field (the first column of it), empty when none.
    #[must_use]
    pub fn get(&self, field: Field) -> &'a str {
        self.cells
            .iter()
            .find(|(f, _, value)| *f == field && !value.is_empty())
            .map_or("", |(_, _, value)| value)
    }

    /// Header and value of every column of a field that has a value.
    pub fn all(&self, field: Field) -> impl Iterator<Item = (&'a str, &'a str)> + '_ {
        self.cells
            .iter()
            .filter(move |(f, _, value)| *f == field && !value.is_empty())
            .map(|(_, header, value)| (*header, *value))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// The row cannot be imported as it is.
    Error,
    /// The row is imported; the user should know.
    Warning,
}

/// A problem of a row; never with the value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[schema(as = RowProblem)]
pub struct Problem {
    pub field: Option<Field>,
    /// Errors: `required`, `too_long`, `invalid`, `taken` (an own label of another item),
    /// `twice_in_file`, `not_for_kind` (a calibre for an Art that has none); for boxes
    /// `duplicate_number` (two boxes of one product carry the number), `number_given` (the
    /// product gave it before), `more_than_box` (Verschleiss or Noch verfügbar above Stück),
    /// `mismatch` (Stück is not Verschleiss plus Noch verfügbar); for usage rows
    /// `weapon_ambiguous` (more than one weapon of the inventory fits: choose one). Warnings:
    /// `future_date`,
    /// `serial_twice` (another row of the file has the serial number), `serial_exists` (an
    /// item of the inventory has it).
    #[schema(value_type = String)]
    pub code: &'static str,
    pub severity: Severity,
}

/// A value of a list as named in the file.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ListRef {
    pub list: ImportList,
    /// For a subcategory: the key of its category.
    pub parent: Option<String>,
    pub key: String,
    /// As written in the first row that names it.
    pub name: String,
}

type ListKey = (ImportList, Option<String>, String);

fn key_of(value: &ListRef) -> ListKey {
    (value.list, value.parent.clone(), value.key.clone())
}

/// An entry of a list as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct ListEntry {
    pub id: Uuid,
    pub name: String,
}

/// An entry known by its ID: the entry, the category of a subcategory, the kind of a category.
pub type Known = (ListEntry, Option<Uuid>, Option<ItemKind>);

/// The inventory as the plan needs it: its lists by name key, its labels, the rows imported
/// before.
#[derive(Debug, Default)]
pub struct Context {
    /// Item categories by name key, with their kind.
    pub categories: HashMap<String, (ListEntry, ItemKind)>,
    /// Subcategories by (category, name key).
    pub subcategories: HashMap<(Uuid, String), ListEntry>,
    pub manufacturers: HashMap<String, ListEntry>,
    pub vendors: HashMap<String, ListEntry>,
    /// Calibres by the key of their name and of each alias.
    pub calibres: HashMap<String, ListEntry>,
    /// Every entry by its list and ID (for `use_id`): the entry, the category of a
    /// subcategory, the kind of a category.
    pub by_id: HashMap<(ImportList, Uuid), Known>,
    /// Ammunition categories by name key, with whether their rounds are used again.
    pub ammo_categories: HashMap<String, (ListEntry, bool)>,
    /// Subcategories of accessory categories by name key, with their category; only keys that
    /// one accessory category has.
    pub accessory_subcategories: HashMap<String, (ListEntry, ListEntry)>,
    /// Every name and alias of the calibres, with its calibre's ID (for proposals).
    pub calibre_spellings: Vec<(String, Uuid)>,
    /// Products by (brand, calibre, name key).
    pub products: HashMap<(Uuid, Uuid, String), ExistingProduct>,
    /// Places by name key.
    pub places: HashMap<String, ListEntry>,
    /// Facilities by (place, name key).
    pub facilities: HashMap<(Uuid, String), ListEntry>,
    /// The weapons (kind `shooting`, not in the trash) for usage rows.
    pub weapons: Vec<sessions::KnownWeapon>,
    /// The categories of kind `shooting`, in their order (the first for new weapons).
    pub weapon_categories: Vec<ListEntry>,
    /// `serial_bidx` of the items.
    pub serials: HashSet<[u8; 32]>,
    /// Today, for dates in the future; `None`: not checked.
    pub today: Option<Date>,
    /// Own labels of the items, lower case.
    pub labels: HashSet<String>,
    /// Rows imported before by batches not undone: how many with a fingerprint, and the
    /// highest occurrence.
    pub imported: HashMap<(SheetKind, [u8; 32]), (i64, i32)>,
}

/// How a list value is resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Resolved {
    Existing(Uuid),
    /// The n-th entry of [`Plan::new_entries`].
    New(usize),
}

/// An entry the commit creates.
#[derive(Debug, Clone)]
pub struct NewEntry {
    pub value: ListRef,
    pub category_kind: Option<ItemKind>,
    pub vendor_kind: Option<VendorKind>,
}

/// A spelling the commit records as an alias of a calibre.
#[derive(Debug, Clone)]
pub struct NewAlias {
    pub calibre: Uuid,
    pub alias: String,
}

/// The row's typed values, by kind.
#[derive(Debug)]
pub enum RowData {
    Item(items::ItemRow),
    Box(ammo::BoxRow),
    Line(sessions::LineRow),
}

/// A row the commit writes.
#[derive(Debug)]
pub struct PlannedRow {
    pub kind: SheetKind,
    pub at: RowRef,
    pub fingerprint: [u8; 32],
    pub occurrence: i32,
    pub data: RowData,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RowStatus {
    /// Imported by the commit.
    New,
    /// Equal to a row a batch imported before: skipped.
    ImportedBefore,
    /// Excluded by the user.
    Excluded,
    /// Has an error: blocks the commit.
    Error,
}

/// One row of the preview.
#[derive(Debug, Serialize, ToSchema)]
pub struct RowPreview {
    /// From 1, as in the spreadsheet program.
    pub row: u32,
    pub status: RowStatus,
    /// The mapped values as in the file, by field; never a class A value.
    pub values: BTreeMap<String, String>,
    /// Class A fields that have a value (only that they have one).
    pub sensitive: Vec<Field>,
    pub problems: Vec<Problem>,
    /// A box: the number it gets (the file's, or the next of its product).
    pub box_no: Option<i32>,
    /// A box: its product, the position in `products`.
    pub product: Option<u32>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct RowCounts {
    pub new: u32,
    pub imported_before: u32,
    pub excluded: u32,
    pub errors: u32,
    /// Rows with a warning (new rows only).
    pub warnings: u32,
}

impl RowCounts {
    fn add(&mut self, row: &RowPreview) {
        match row.status {
            RowStatus::New => self.new += 1,
            RowStatus::ImportedBefore => self.imported_before += 1,
            RowStatus::Excluded => self.excluded += 1,
            RowStatus::Error => self.errors += 1,
        }
        if row.status == RowStatus::New
            && row.problems.iter().any(|p| p.severity == Severity::Warning)
        {
            self.warnings += 1;
        }
    }

    fn sum(&mut self, other: RowCounts) {
        self.new += other.new;
        self.imported_before += other.imported_before;
        self.excluded += other.excluded;
        self.errors += other.errors;
        self.warnings += other.warnings;
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SheetPreview {
    pub sheet: u32,
    pub name: String,
    pub kind: SheetKind,
    pub counts: RowCounts,
    pub rows: Vec<RowPreview>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ListAction {
    /// The value is an entry that exists (by its key, or chosen).
    UseExisting,
    /// A new entry is created with the value's name.
    Create,
    /// Proposed for a calibre spelled like one of the inventory: that calibre is used and the
    /// spelling recorded as its alias.
    Alias,
    /// Proposed for a subcategory of an accessory category under another Art: that
    /// subcategory is used and its rows go to the accessory category (`category`).
    Move,
}

/// A value of a list named by rows to import, and what the commit does with it.
#[derive(Debug, Serialize, ToSchema)]
pub struct ListValue {
    pub list: ImportList,
    /// The name key (lower case, letters and digits): "GLOCK" and "Glock" are one value.
    pub key: String,
    /// For a subcategory: the key of its category.
    pub parent_key: Option<String>,
    /// As written in the first row that names it.
    pub name: String,
    /// Rows to import that name it.
    pub rows: u32,
    pub action: ListAction,
    /// The entry used, for `use_existing`.
    pub existing: Option<ListEntry>,
    /// For a new category: the kind it gets.
    pub category_kind: Option<ItemKind>,
    /// For a new vendor: the kind it gets.
    pub vendor_kind: Option<VendorKind>,
    /// For `move`: the accessory category the rows go to.
    pub category: Option<ListEntry>,
}

/// What a commit would do; nothing is written for it.
#[derive(Debug, Serialize, ToSchema)]
pub struct Preview {
    pub sheets: Vec<SheetPreview>,
    pub lists: Vec<ListValue>,
    /// The products of the boxes to import, with their numbers.
    pub products: Vec<ProductPreview>,
    /// The weapons of the usage rows to import, with what becomes of each.
    pub weapons: Vec<sessions::WeaponPreview>,
    /// The ammunition of the usage rows to import, with the product each names.
    pub ammo: Vec<sessions::AmmoPreview>,
    /// Sessions the commit creates from the usage rows.
    pub sessions: u32,
    pub counts: RowCounts,
    /// Whether the commit would run: no row to import has an error, and there is one to import.
    pub ready: bool,
}

/// The plan.
#[derive(Debug)]
pub struct Plan {
    pub preview: Preview,
    pub new_entries: Vec<NewEntry>,
    pub resolved: HashMap<ListKey, Resolved>,
    /// Spellings recorded as aliases of existing calibres.
    pub aliases: Vec<NewAlias>,
    /// Subcategories whose rows go to an accessory category: that category.
    pub moved: HashMap<ListKey, Uuid>,
    /// The products of the boxes.
    pub products: Vec<ammo::Product>,
    /// The weapons, ammunition and sessions of the usage rows.
    pub matching: sessions::Matching,
    /// The rows to write, in the order of the file.
    pub rows: Vec<PlannedRow>,
}

impl Plan {
    /// How a value of a row is resolved.
    pub fn resolution(&self, value: &ListRef) -> Result<Resolved, ApiError> {
        self.resolved
            .get(&key_of(value))
            .copied()
            .ok_or_else(|| ApiError::Internal("a list value without its resolution".into()))
    }

    /// The accessory category the rows of a subcategory go to.
    #[must_use]
    pub fn moved_to(&self, subcategory: &ListRef) -> Option<Uuid> {
        self.moved.get(&key_of(subcategory)).copied()
    }

    /// Whether a number is a duplicate within a product still.
    #[must_use]
    pub fn duplicates(&self) -> bool {
        self.products.iter().any(|p| !p.duplicates.is_empty())
    }
}

/// A [`BoxChoice`], checked.
#[derive(Debug, Default, Clone)]
struct Chosen {
    renumber: bool,
    description: Option<String>,
}

/// A sheet request, checked.
struct Spec {
    index: usize,
    kind: SheetKind,
    header_row: usize,
    columns: Vec<(usize, Field)>,
    exclude: HashSet<u32>,
    again: HashSet<u32>,
}

type Choices = HashMap<(usize, u32), Chosen>;

fn specs(upload: &Upload, request: &PlanRequest) -> Result<(Vec<Spec>, Choices), ApiError> {
    let mut errors = Vec::new();
    if request.sheets.is_empty() {
        errors.push(FieldError::new("sheets", "required"));
    }
    let mut specs = Vec::new();
    let mut seen = HashSet::new();
    for (n, sheet) in request.sheets.iter().enumerate() {
        let at = |what: &str| format!("sheets[{n}].{what}");
        let index = usize::try_from(sheet.sheet).unwrap_or(usize::MAX);
        let Some(found) = upload.workbook.sheets.get(index) else {
            errors.push(FieldError::new(&at("sheet"), "invalid"));
            continue;
        };
        if !seen.insert(index) {
            errors.push(FieldError::new(&at("sheet"), "twice"));
        }
        let header_row = usize::try_from(sheet.header_row).unwrap_or(0);
        if header_row == 0 || header_row > found.rows.len() || found.is_empty_row(header_row - 1) {
            errors.push(FieldError::new(&at("header_row"), "invalid"));
        }
        let width = found.width();
        let mut columns = Vec::new();
        let mut fields = Vec::new();
        for column in &sheet.columns {
            let index = usize::try_from(column.column).unwrap_or(usize::MAX);
            if index >= width || !sheet.kind.fields().contains(&column.field) {
                errors.push(FieldError::new(&at("columns"), "invalid"));
            } else if fields.contains(&column.field) && !column.field.repeatable()
                || columns.iter().any(|(c, _)| *c == index)
            {
                errors.push(FieldError::new(&at("columns"), "twice"));
            } else {
                fields.push(column.field);
                columns.push((index, column.field));
            }
        }
        if sheet
            .kind
            .required()
            .iter()
            .any(|field| !fields.contains(field))
        {
            errors.push(FieldError::new(&at("columns"), "required"));
        }
        specs.push(Spec {
            index,
            kind: sheet.kind,
            header_row: header_row.saturating_sub(1),
            columns,
            exclude: sheet.exclude_rows.iter().copied().collect(),
            again: sheet.import_again_rows.iter().copied().collect(),
        });
    }
    let mut chosen: Choices = HashMap::new();
    for (n, choice) in request.boxes.iter().enumerate() {
        let at = |what: &str| format!("boxes[{n}]{what}");
        let index = usize::try_from(choice.sheet).unwrap_or(usize::MAX);
        let sheet = specs
            .iter()
            .find(|spec| spec.index == index && spec.kind == SheetKind::Ammo);
        let row = usize::try_from(choice.row).unwrap_or(usize::MAX);
        let fits = sheet.is_some_and(|spec| {
            row > spec.header_row + 1 && row <= upload.workbook.sheets[spec.index].rows.len()
        });
        if !fits {
            errors.push(FieldError::new(&at(""), "invalid"));
            continue;
        }
        let description = match choice.description.as_deref().map(ammo::checked_name) {
            None => None,
            Some(Ok(name)) => Some(name),
            Some(Err(code)) => {
                errors.push(FieldError::new(&at(".description"), code));
                None
            }
        };
        let earlier = chosen.insert(
            (index, choice.row),
            Chosen {
                renumber: choice.renumber,
                description,
            },
        );
        if earlier.is_some() {
            errors.push(FieldError::new(&at(""), "twice"));
        }
    }
    if errors.is_empty() {
        Ok((specs, chosen))
    } else {
        Err(ApiError::Validation(errors))
    }
}

/// A row while the plan is made.
struct Work {
    sheet: usize,
    kind: SheetKind,
    fingerprint: [u8; 32],
    preview: RowPreview,
    data: Option<RowData>,
    /// Neither excluded nor imported before.
    to_import: bool,
}

/// Collects the list values of the rows to import, in the order they appear.
#[derive(Default)]
struct Values {
    order: Vec<ListKey>,
    found: HashMap<ListKey, (ListRef, u32, bool)>,
}

impl Values {
    fn add(&mut self, value: &ListRef, with_calibre: bool) {
        let key = key_of(value);
        if let Some((_, rows, calibre)) = self.found.get_mut(&key) {
            *rows += 1;
            *calibre |= with_calibre;
        } else {
            self.order.push(key.clone());
            self.found.insert(key, (value.clone(), 1, with_calibre));
        }
    }
}

/// Makes the plan. Writes nothing; the same call with the same inputs gives the same plan.
#[allow(clippy::too_many_lines)] // the steps of one row in order read best
pub fn plan(
    upload: &Upload,
    request: &PlanRequest,
    context: &Context,
    keys: &FieldKeys,
) -> Result<Plan, ApiError> {
    let (specs, chosen) = specs(upload, request)?;
    let mut work: Vec<Work> = Vec::new();
    let mut in_file: HashMap<(SheetKind, [u8; 32]), i64> = HashMap::new();
    for spec in &specs {
        let sheet = &upload.workbook.sheets[spec.index];
        let headers: Vec<String> = sheet.rows[spec.header_row].clone();
        let header = |column: usize| headers.get(column).map_or("", String::as_str);
        for r in spec.header_row + 1..sheet.rows.len() {
            if sheet.is_empty_row(r) {
                continue;
            }
            let number = u32::try_from(r + 1).unwrap_or(u32::MAX);
            let cells = RowCells::new(
                spec.columns
                    .iter()
                    .map(|(column, field)| (*field, header(*column), sheet.cell(r, *column)))
                    .collect(),
            );
            let print = fingerprint::fingerprint(keys, spec.kind, &headers, &sheet.rows[r]);
            let seen = in_file.entry((spec.kind, print)).or_default();
            *seen += 1;
            let before = context
                .imported
                .get(&(spec.kind, print))
                .map_or(0, |(count, _)| *count);
            let (status, to_import) = if spec.exclude.contains(&number) {
                (RowStatus::Excluded, false)
            } else if *seen <= before && !spec.again.contains(&number) {
                (RowStatus::ImportedBefore, false)
            } else {
                (RowStatus::New, true)
            };
            let (data, mut problems) = match spec.kind {
                SheetKind::Items => {
                    let (row, problems) = items::parse(&cells);
                    let row = row.map(|mut row| {
                        row.serial_index = row
                            .serial_number
                            .as_ref()
                            .and_then(|serial| keys.serial_index(serial));
                        row
                    });
                    (row.map(RowData::Item), problems)
                }
                SheetKind::Ammo => {
                    let (row, problems) = ammo::parse(&cells);
                    let row = row.map(|mut row| {
                        if let Some(name) = chosen
                            .get(&(spec.index, number))
                            .and_then(|c| c.description.clone())
                        {
                            row.product_name = name;
                        }
                        row
                    });
                    (row.map(RowData::Box), problems)
                }
                SheetKind::Sessions => {
                    let (row, problems) = sessions::parse(&cells);
                    let row = row.map(|mut row| {
                        if let Some(weapon) = &mut row.weapon {
                            weapon.serial_index = weapon
                                .serial
                                .as_ref()
                                .and_then(|serial| keys.serial_index(serial));
                            let parts = weapon.key_parts();
                            let mut all: Vec<&[u8]> = vec![b"weapon"];
                            all.extend(parts.iter().map(Vec::as_slice));
                            weapon.key = keys.row_fingerprint(&all)[..8].iter().fold(
                                String::with_capacity(16),
                                |mut hex, b| {
                                    let _ = write!(hex, "{b:02x}");
                                    hex
                                },
                            );
                        }
                        row
                    });
                    (row.map(RowData::Line), problems)
                }
            };
            if !to_import {
                problems.clear();
            }
            let mut values = BTreeMap::new();
            let mut sensitive = Vec::new();
            for (_, field) in &spec.columns {
                if field.sensitive() {
                    if !cells.get(*field).is_empty() && !sensitive.contains(field) {
                        sensitive.push(*field);
                    }
                    continue;
                }
                let text: Vec<String> = cells
                    .all(*field)
                    .map(|(header, value)| {
                        if field.repeatable() && !header.is_empty() {
                            format!("{header}: {value}")
                        } else {
                            value.to_owned()
                        }
                    })
                    .collect();
                if !text.is_empty() {
                    values.insert(field.as_str().to_owned(), text.join("\n"));
                }
            }
            work.push(Work {
                sheet: spec.index,
                kind: spec.kind,
                fingerprint: print,
                preview: RowPreview {
                    row: number,
                    status,
                    values,
                    sensitive,
                    problems,
                    box_no: None,
                    product: None,
                },
                data,
                to_import,
            });
        }
    }

    // The list values of the rows to import.
    let mut values = Values::default();
    for row in work.iter().filter(|row| row.to_import) {
        match &row.data {
            Some(RowData::Item(item)) => {
                for value in item.list_refs() {
                    values.add(value, item.calibre.is_some());
                }
            }
            Some(RowData::Box(row)) => {
                for value in row.list_refs() {
                    values.add(value, false);
                }
            }
            Some(RowData::Line(row)) => {
                for value in row.list_refs() {
                    values.add(value, false);
                }
            }
            None => {}
        }
    }
    let mut resolution = resolve(&values, &request.lists, context)?;

    // The weapons of the usage rows, among the inventory's and those of the item rows; a
    // weapon the user creates brings its maker into the lists.
    let weapons = {
        let kinds = KindsOf {
            context,
            resolved: &resolution.resolved,
            new_entries: &resolution.new_entries,
            moved: &resolution.moved,
        };
        let planned: Vec<sessions::PlannedWeapon> = work
            .iter()
            .filter(|row| row.to_import)
            .filter_map(|row| match &row.data {
                Some(RowData::Item(item))
                    if items::Kinds::category_kind(&kinds, item) == Some(ItemKind::Shooting) =>
                {
                    Some(planned_weapon(row, item))
                }
                _ => None,
            })
            .collect();
        let mut rows: Vec<(&mut sessions::LineRow, &mut Vec<Problem>)> = work
            .iter_mut()
            .filter(|row| row.to_import)
            .filter_map(|row| match &mut row.data {
                Some(RowData::Line(line)) => Some((line, &mut row.preview.problems)),
                _ => None,
            })
            .collect();
        sessions::weapons(
            &mut rows,
            &sessions::WeaponContext {
                known: &context.weapons,
                planned: &planned,
                categories: &context.weapon_categories,
                choices: &request.weapons,
            },
        )?
    };
    let mut makers = false;
    for row in work.iter().filter(|row| row.to_import) {
        if let Some(RowData::Line(line)) = &row.data
            && let Some(at) = line.weapon_at
            && matches!(
                weapons[at].decision,
                sessions::WeaponDecision::Create { .. }
            )
            && let Some(maker) = line.weapon.as_ref().and_then(|w| w.manufacturer.as_ref())
        {
            values.add(maker, false);
            makers = true;
        }
    }
    if makers {
        resolution = resolve(&values, &request.lists, context)?;
    }
    let Resolution {
        resolved,
        new_entries,
        lists,
        aliases,
        moved,
    } = resolution;

    // Rules across rows and against the inventory.
    {
        let kinds = KindsOf {
            context,
            resolved: &resolved,
            new_entries: &new_entries,
            moved: &moved,
        };
        let mut rows: Vec<(&items::ItemRow, &mut Vec<Problem>)> = work
            .iter_mut()
            .filter(|row| row.to_import)
            .filter_map(|row| match &row.data {
                Some(RowData::Item(item)) => Some((item, &mut row.preview.problems)),
                _ => None,
            })
            .collect();
        items::check(
            &mut rows,
            &kinds,
            &items::Inventory {
                labels: &context.labels,
                serials: &context.serials,
                today: context.today,
            },
        );
    }
    let products = {
        let lookup = Lookup {
            context,
            resolved: &resolved,
        };
        let mut rows: Vec<ammo::Numbering<'_>> = work
            .iter_mut()
            .filter(|row| row.to_import)
            .filter_map(|row| {
                let at = RowRef {
                    sheet: u32::try_from(row.sheet).unwrap_or(u32::MAX),
                    row: row.preview.row,
                };
                let renumber = chosen
                    .get(&(row.sheet, row.preview.row))
                    .is_some_and(|c| c.renumber);
                match &mut row.data {
                    Some(RowData::Box(data)) => Some(ammo::Numbering {
                        at,
                        data,
                        renumber,
                        problems: &mut row.preview.problems,
                    }),
                    _ => None,
                }
            })
            .collect();
        ammo::check(&mut rows, &lookup, context.today)
    };
    let matching = {
        let mut rows: Vec<(&mut sessions::LineRow, &mut Vec<Problem>)> = work
            .iter_mut()
            .filter(|row| row.to_import)
            .filter_map(|row| match &mut row.data {
                Some(RowData::Line(line)) => Some((line, &mut row.preview.problems)),
                _ => None,
            })
            .collect();
        let (ammo, sessions) = sessions::ammo_and_sessions(
            &mut rows,
            &SessionProducts {
                context,
                resolved: &resolved,
                products: &products,
            },
            &request.ammo,
        )?;
        sessions::Matching {
            weapons,
            ammo,
            sessions,
        }
    };

    // Statuses, occurrences, counts.
    let mut next: HashMap<(SheetKind, [u8; 32]), i32> = HashMap::new();
    let mut planned = Vec::new();
    let mut sheets: Vec<SheetPreview> = specs
        .iter()
        .map(|spec| SheetPreview {
            sheet: u32::try_from(spec.index).unwrap_or(u32::MAX),
            name: upload.workbook.sheets[spec.index].name.clone(),
            kind: spec.kind,
            counts: RowCounts::default(),
            rows: Vec::new(),
        })
        .collect();
    for mut row in work {
        if let Some(RowData::Box(data)) = &row.data
            && row.to_import
        {
            row.preview.box_no = data.box_no;
            row.preview.product = data.product.and_then(|p| u32::try_from(p).ok());
        }
        if row.to_import
            && (row.data.is_none()
                || row
                    .preview
                    .problems
                    .iter()
                    .any(|p| p.severity == Severity::Error))
        {
            row.preview.status = RowStatus::Error;
        }
        if row.preview.status == RowStatus::New
            && let Some(data) = row.data
        {
            let occurrence = next.entry((row.kind, row.fingerprint)).or_insert_with(|| {
                context
                    .imported
                    .get(&(row.kind, row.fingerprint))
                    .map_or(0, |(_, max)| *max)
            });
            *occurrence += 1;
            planned.push(PlannedRow {
                kind: row.kind,
                at: RowRef {
                    sheet: u32::try_from(row.sheet).unwrap_or(u32::MAX),
                    row: row.preview.row,
                },
                fingerprint: row.fingerprint,
                occurrence: *occurrence,
                data,
            });
        }
        let sheet = sheets
            .iter_mut()
            .find(|sheet| sheet.sheet == u32::try_from(row.sheet).unwrap_or(u32::MAX))
            .ok_or_else(|| ApiError::Internal("a row without its sheet".into()))?;
        sheet.counts.add(&row.preview);
        sheet.rows.push(row.preview);
    }
    let mut counts = RowCounts::default();
    for sheet in &sheets {
        counts.sum(sheet.counts);
    }
    Ok(Plan {
        preview: Preview {
            ready: counts.errors == 0 && counts.new > 0,
            sheets,
            lists,
            products: products.iter().map(ammo::Product::preview).collect(),
            weapons: matching
                .weapons
                .iter()
                .map(sessions::Weapon::preview)
                .collect(),
            ammo: matching.ammo.iter().map(sessions::Ammo::preview).collect(),
            sessions: u32::try_from(matching.sessions.len()).unwrap_or(u32::MAX),
            counts,
        },
        new_entries,
        resolved,
        aliases,
        moved,
        products,
        matching,
        rows: planned,
    })
}

/// An item row of kind `shooting` as a weapon usage rows may name.
fn planned_weapon(row: &Work, item: &items::ItemRow) -> sessions::PlannedWeapon {
    let mut name = String::new();
    if let Some(maker) = &item.manufacturer {
        name.push_str(&maker.name);
        name.push(' ');
    }
    name.push_str(&item.model);
    if let Some(label) = &item.label {
        let _ = write!(name, " ({label})");
    }
    sessions::PlannedWeapon {
        at: RowRef {
            sheet: u32::try_from(row.sheet).unwrap_or(u32::MAX),
            row: row.preview.row,
        },
        name,
        manufacturer_key: item.manufacturer.as_ref().map(|m| m.key.clone()),
        model_key: crate::lists::name_key(&item.model),
        serial_index: item.serial_index,
        label: item.label.as_ref().map(|l| l.to_lowercase()),
    }
}

/// The products of the inventory and of the import, for the ammunition of usage rows.
struct SessionProducts<'a> {
    context: &'a Context,
    resolved: &'a HashMap<ListKey, Resolved>,
    products: &'a [ammo::Product],
}

impl sessions::Products for SessionProducts<'_> {
    fn resolved(&self, value: &ListRef) -> Option<Resolved> {
        self.resolved.get(&key_of(value)).copied()
    }

    fn brand(&self, key: &str) -> Option<Resolved> {
        self.resolved
            .get(&(ImportList::Manufacturer, None, key.to_owned()))
            .copied()
            .or_else(|| {
                self.context
                    .manufacturers
                    .get(key)
                    .map(|entry| Resolved::Existing(entry.id))
            })
    }

    fn products(&self) -> Vec<(sessions::ProductRef, Resolved, Resolved, String, String)> {
        let mut all: Vec<_> = self
            .context
            .products
            .iter()
            .map(|((brand, calibre, key), product)| {
                (
                    sessions::ProductRef::Existing(product.entry.id),
                    Resolved::Existing(*brand),
                    Resolved::Existing(*calibre),
                    key.clone(),
                    product.entry.name.clone(),
                )
            })
            .collect();
        for (n, product) in self.products.iter().enumerate() {
            if product.existing.is_some() {
                continue;
            }
            if let (Some(brand), Some(calibre)) = (
                self.resolved(&product.brand),
                self.resolved(&product.calibre),
            ) {
                all.push((
                    sessions::ProductRef::Planned(n),
                    brand,
                    calibre,
                    product.key.clone(),
                    product.name.clone(),
                ));
            }
        }
        all
    }

    fn existing(&self, id: Uuid) -> Option<String> {
        self.context
            .products
            .values()
            .find(|product| product.entry.id == id)
            .map(|product| product.entry.name.clone())
    }
}

/// The resolved lists and the inventory's products, for [`ammo::check`].
struct Lookup<'a> {
    context: &'a Context,
    resolved: &'a HashMap<ListKey, Resolved>,
}

impl ammo::Lookup for Lookup<'_> {
    fn resolved(&self, value: &ListRef) -> Option<Resolved> {
        self.resolved.get(&key_of(value)).copied()
    }

    fn existing(&self, brand: Uuid, calibre: Uuid, key: &str) -> Option<&ExistingProduct> {
        self.context.products.get(&(brand, calibre, key.to_owned()))
    }
}

/// The kind of a row's category, existing or new.
struct KindsOf<'a> {
    context: &'a Context,
    resolved: &'a HashMap<ListKey, Resolved>,
    new_entries: &'a [NewEntry],
    moved: &'a HashMap<ListKey, Uuid>,
}

impl items::Kinds for KindsOf<'_> {
    fn category_kind(&self, row: &items::ItemRow) -> Option<ItemKind> {
        if row
            .subcategory
            .as_ref()
            .is_some_and(|s| self.moved.contains_key(&key_of(s)))
        {
            return Some(ItemKind::Accessory);
        }
        match self.resolved.get(&key_of(&row.category))? {
            Resolved::Existing(id) => self
                .context
                .by_id
                .get(&(ImportList::Category, *id))
                .and_then(|(_, _, kind)| *kind),
            Resolved::New(n) => self.new_entries.get(*n)?.category_kind,
        }
    }
}

/// The lists resolved.
struct Resolution {
    resolved: HashMap<ListKey, Resolved>,
    new_entries: Vec<NewEntry>,
    lists: Vec<ListValue>,
    aliases: Vec<NewAlias>,
    moved: HashMap<ListKey, Uuid>,
}

/// What a value becomes beyond an entry: an alias recorded, rows moved to a category.
enum Proposal {
    Alias,
    Move(ListEntry),
}

/// Resolves every value: categories first, so that a subcategory knows its category.
#[allow(clippy::too_many_lines)] // the lists in the order they depend on each other
fn resolve(
    values: &Values,
    choices: &[ListChoice],
    context: &Context,
) -> Result<Resolution, ApiError> {
    let mut order = values.order.clone();
    order.sort_by_key(|(list, _, _)| *list);
    let mut resolved: HashMap<ListKey, Resolved> = HashMap::new();
    let mut new_entries: Vec<NewEntry> = Vec::new();
    let mut lists = Vec::new();
    let mut aliases = Vec::new();
    let mut moved = HashMap::new();
    for key in order {
        let (value, rows, with_calibre) = &values.found[&key];
        let choice = choices.iter().find(|choice| {
            choice.list == value.list
                && choice.key == value.key
                && choice.parent_key == value.parent
        });
        let proposals = choice.and_then(|c| c.take_proposal).unwrap_or(true);
        let chosen = |list: ImportList| -> Result<Option<Known>, ApiError> {
            match choice.and_then(|choice| choice.use_id) {
                None => Ok(None),
                Some(id) => context
                    .by_id
                    .get(&(list, id))
                    .cloned()
                    .map(Some)
                    .ok_or(ApiError::NotFound),
            }
        };
        let mut proposal = None;
        let existing: Option<ListEntry> = match value.list {
            ImportList::Category => match chosen(ImportList::Category)? {
                Some((entry, _, _)) => Some(entry),
                None => context
                    .categories
                    .get(&value.key)
                    .map(|(entry, _)| entry.clone()),
            },
            ImportList::Subcategory => {
                let parent = value.parent.clone().unwrap_or_default();
                let category = resolved.get(&(ImportList::Category, None, parent)).copied();
                let found = match (category, chosen(ImportList::Subcategory)?) {
                    (Some(Resolved::Existing(category)), Some((entry, Some(of), _)))
                        if of == category =>
                    {
                        Some(entry)
                    }
                    (_, Some(_)) => return Err(ApiError::field("lists", "invalid")),
                    (Some(Resolved::Existing(category)), None) => context
                        .subcategories
                        .get(&(category, value.key.clone()))
                        .cloned(),
                    (_, None) => None,
                };
                // A subcategory of an accessory category under another Art (R-19).
                match (found, context.accessory_subcategories.get(&value.key)) {
                    (Some(entry), _) => Some(entry),
                    (None, Some((accessories, entry)))
                        if proposals
                            && choice.and_then(|c| c.use_id).is_none()
                            && category != Some(Resolved::Existing(accessories.id)) =>
                    {
                        proposal = Some(Proposal::Move(accessories.clone()));
                        Some(entry.clone())
                    }
                    (None, _) => None,
                }
            }
            ImportList::Manufacturer => match chosen(ImportList::Manufacturer)? {
                Some((entry, _, _)) => Some(entry),
                None => context.manufacturers.get(&value.key).cloned(),
            },
            ImportList::Vendor => match chosen(ImportList::Vendor)? {
                Some((entry, _, _)) => Some(entry),
                None => context.vendors.get(&value.key).cloned(),
            },
            ImportList::Calibre => {
                let by_key = context.calibres.get(&value.key).cloned();
                let found = match chosen(ImportList::Calibre)? {
                    Some((entry, _, _)) => Some(entry),
                    None => by_key.clone().or_else(|| {
                        proposals
                            .then(|| {
                                similar::calibre(
                                    &value.name,
                                    context
                                        .calibre_spellings
                                        .iter()
                                        .map(|(name, id)| (name.as_str(), *id)),
                                )
                            })
                            .flatten()
                            .and_then(|id| context.by_id.get(&(ImportList::Calibre, id)))
                            .map(|(entry, _, _)| entry.clone())
                    }),
                };
                // A spelling that is no name or alias yet is recorded as an alias (R-22).
                if found.is_some()
                    && by_key.is_none()
                    && choice.and_then(|c| c.alias).unwrap_or(true)
                {
                    proposal = Some(Proposal::Alias);
                }
                found
            }
            ImportList::AmmoCategory => match chosen(ImportList::AmmoCategory)? {
                Some((entry, _, _)) => Some(entry),
                None => context
                    .ammo_categories
                    .get(&value.key)
                    .map(|(entry, _)| entry.clone()),
            },
            ImportList::Place => match chosen(ImportList::Place)? {
                Some((entry, _, _)) => Some(entry),
                None => context.places.get(&value.key).cloned(),
            },
            ImportList::Facility => {
                let parent = value.parent.clone().unwrap_or_default();
                let place = resolved.get(&(ImportList::Place, None, parent)).copied();
                match (place, chosen(ImportList::Facility)?) {
                    (Some(Resolved::Existing(place)), Some((entry, Some(of), _)))
                        if of == place =>
                    {
                        Some(entry)
                    }
                    (_, Some(_)) => return Err(ApiError::field("lists", "invalid")),
                    (Some(Resolved::Existing(place)), None) => {
                        context.facilities.get(&(place, value.key.clone())).cloned()
                    }
                    (_, None) => None,
                }
            }
        };
        let mut preview = ListValue {
            list: value.list,
            key: value.key.clone(),
            parent_key: value.parent.clone(),
            name: value.name.clone(),
            rows: *rows,
            action: ListAction::UseExisting,
            existing: None,
            category_kind: None,
            vendor_kind: None,
            category: None,
        };
        if let Some(entry) = existing {
            resolved.insert(key.clone(), Resolved::Existing(entry.id));
            match proposal {
                Some(Proposal::Alias) => {
                    preview.action = ListAction::Alias;
                    aliases.push(NewAlias {
                        calibre: entry.id,
                        alias: value.name.clone(),
                    });
                }
                Some(Proposal::Move(category)) => {
                    preview.action = ListAction::Move;
                    moved.insert(key.clone(), category.id);
                    preview.category = Some(category);
                }
                None => {}
            }
            preview.existing = Some(entry);
        } else {
            let category_kind = (value.list == ImportList::Category).then(|| {
                choice
                    .and_then(|c| c.category_kind)
                    .unwrap_or(if *with_calibre {
                        ItemKind::Shooting
                    } else {
                        ItemKind::Other
                    })
            });
            let vendor_kind = (value.list == ImportList::Vendor).then(|| {
                choice
                    .and_then(|c| c.vendor_kind)
                    .unwrap_or(VendorKind::Shop)
            });
            resolved.insert(key.clone(), Resolved::New(new_entries.len()));
            new_entries.push(NewEntry {
                value: value.clone(),
                category_kind,
                vendor_kind,
            });
            preview.action = ListAction::Create;
            preview.category_kind = category_kind;
            preview.vendor_kind = vendor_kind;
        }
        lists.push(preview);
    }
    Ok(Resolution {
        resolved,
        new_entries,
        lists,
        aliases,
        moved,
    })
}

#[cfg(test)]
mod tests {
    use kalibri_crypto::DataKey;

    use super::*;
    use crate::import::{
        FileType,
        read::{Sheet, Workbook},
    };

    fn upload(rows: &[&[&str]]) -> Upload {
        Upload {
            id: Uuid::now_v7(),
            file_name: "test.csv".to_owned(),
            workbook: Workbook {
                file_type: FileType::Csv,
                sheets: vec![Sheet {
                    name: "CSV".to_owned(),
                    rows: rows
                        .iter()
                        .map(|row| row.iter().map(|c| (*c).to_owned()).collect())
                        .collect(),
                }],
            },
        }
    }

    fn columns(fields: &[Field]) -> Vec<ColumnRequest> {
        (0..)
            .zip(fields)
            .map(|(column, field)| ColumnRequest {
                column,
                field: *field,
            })
            .collect()
    }

    fn request(fields: &[Field]) -> PlanRequest {
        PlanRequest {
            sheets: vec![SheetRequest {
                sheet: 0,
                kind: SheetKind::Items,
                header_row: 1,
                columns: columns(fields),
                exclude_rows: vec![],
                import_again_rows: vec![],
            }],
            lists: vec![],
            boxes: vec![],
            weapons: vec![],
            ammo: vec![],
        }
    }

    const FIELDS: &[Field] = &[
        Field::Category,
        Field::Manufacturer,
        Field::Model,
        Field::SerialNumber,
    ];

    fn entry(name: &str) -> ListEntry {
        ListEntry {
            id: Uuid::now_v7(),
            name: name.to_owned(),
        }
    }

    #[test]
    fn lists_resolve_by_key_and_new_values_are_created_once() {
        let rows: &[&[&str]] = &[
            &["Art", "Hersteller", "Modell", "Seriennummer"],
            &["Schusswaffe", "GLOCK", "A", "DEMO-1"],
            &["Schusswaffe", "Glock", "B", ""],
            &["Neue Art", "Muster Arms", "C", ""],
        ];
        let mut context = Context::default();
        let firearm = entry("Schusswaffe");
        context
            .categories
            .insert("schusswaffe".into(), (firearm.clone(), ItemKind::Shooting));
        let maker = entry("Glock");
        context.manufacturers.insert("glock".into(), maker.clone());
        let keys = DataKey::generate().field_keys();
        let plan = plan(&upload(rows), &request(FIELDS), &context, &keys).unwrap();
        assert!(plan.preview.ready);
        assert_eq!(plan.rows.len(), 3);
        let lists: Vec<_> = plan
            .preview
            .lists
            .iter()
            .map(|v| (v.list, v.key.as_str(), v.action, v.rows))
            .collect();
        assert_eq!(
            lists,
            [
                (
                    ImportList::Category,
                    "schusswaffe",
                    ListAction::UseExisting,
                    2
                ),
                (ImportList::Category, "neueart", ListAction::Create, 1),
                (
                    ImportList::Manufacturer,
                    "glock",
                    ListAction::UseExisting,
                    2
                ),
                (
                    ImportList::Manufacturer,
                    "musterarms",
                    ListAction::Create,
                    1
                ),
            ]
        );
        assert_eq!(plan.new_entries.len(), 2);
        assert_eq!(plan.preview.lists[1].category_kind, Some(ItemKind::Other));
        // The serial number is never in the preview, only that there is one.
        let first = &plan.preview.sheets[0].rows[0];
        assert_eq!(first.row, 2);
        assert_eq!(first.sensitive, [Field::SerialNumber]);
        assert!(!format!("{:?}", plan.preview).contains("DEMO-1"));
        assert_eq!(first.values["manufacturer"], "GLOCK");
    }

    #[test]
    fn rows_imported_before_are_skipped_once_each() {
        let rows: &[&[&str]] = &[
            &["Art", "Hersteller", "Modell", "Seriennummer"],
            &["Messer", "", "A", ""],
            &["Messer", "", "A", ""],
            &["Messer", "", "A", ""],
            &["Messer", "", "B", ""],
        ];
        let keys = DataKey::generate().field_keys();
        let upload = upload(rows);
        let headers: Vec<String> = upload.workbook.sheets[0].rows[0].clone();
        let print = fingerprint::fingerprint(
            &keys,
            SheetKind::Items,
            &headers,
            &upload.workbook.sheets[0].rows[1],
        );
        let mut context = Context::default();
        // Two equal rows came with earlier batches; one of them is number 5 (an undone batch
        // left a gap).
        context.imported.insert((SheetKind::Items, print), (2, 5));
        let plan = plan(&upload, &request(FIELDS), &context, &keys).unwrap();
        let statuses: Vec<RowStatus> = plan.preview.sheets[0]
            .rows
            .iter()
            .map(|r| r.status)
            .collect();
        assert_eq!(
            statuses,
            [
                RowStatus::ImportedBefore,
                RowStatus::ImportedBefore,
                RowStatus::New,
                RowStatus::New
            ]
        );
        assert_eq!(plan.rows[0].occurrence, 6);
        assert_eq!(plan.rows[1].occurrence, 1);
        // Asked for, a row imported before comes again.
        let mut again = request(FIELDS);
        again.sheets[0].import_again_rows = vec![2];
        again.sheets[0].exclude_rows = vec![5];
        let plan = super::plan(&upload, &again, &context, &keys).unwrap();
        let statuses: Vec<RowStatus> = plan.preview.sheets[0]
            .rows
            .iter()
            .map(|r| r.status)
            .collect();
        assert_eq!(
            statuses,
            [
                RowStatus::New,
                RowStatus::ImportedBefore,
                RowStatus::New,
                RowStatus::Excluded
            ]
        );
        assert_eq!(
            plan.rows.iter().map(|r| r.occurrence).collect::<Vec<_>>(),
            [6, 7]
        );
    }

    #[test]
    fn a_row_with_an_error_blocks_until_it_is_excluded() {
        let rows: &[&[&str]] = &[
            &["Art", "Hersteller", "Modell", "Seriennummer"],
            &["Messer", "", "", ""],
            &["Messer", "", "B", ""],
        ];
        let keys = DataKey::generate().field_keys();
        let context = Context::default();
        let plan = plan(&upload(rows), &request(FIELDS), &context, &keys).unwrap();
        assert!(!plan.preview.ready);
        assert_eq!(plan.preview.counts.errors, 1);
        assert_eq!(plan.preview.counts.new, 1);
        let mut excluded = request(FIELDS);
        excluded.sheets[0].exclude_rows = vec![2];
        let plan = super::plan(&upload(rows), &excluded, &context, &keys).unwrap();
        assert!(plan.preview.ready);
        assert_eq!(plan.preview.counts.excluded, 1);
    }

    #[test]
    fn the_choices_are_checked() {
        let rows: &[&[&str]] = &[&["Art", "Modell"], &["Messer", "A"]];
        let keys = DataKey::generate().field_keys();
        let context = Context::default();
        let codes = |request: &PlanRequest| match plan(&upload(rows), request, &context, &keys) {
            Err(ApiError::Validation(errors)) => errors
                .into_iter()
                .map(|e| format!("{}:{}", e.field, e.code))
                .collect::<Vec<_>>(),
            Err(other) => vec![other.code().to_owned()],
            Ok(_) => vec![],
        };
        assert_eq!(
            codes(&request(&[Field::Category])),
            ["sheets[0].columns:required"]
        );
        assert_eq!(
            codes(&request(&[Field::Category, Field::Category])),
            ["sheets[0].columns:twice", "sheets[0].columns:required"]
        );
        assert_eq!(
            codes(&request(&[Field::Category, Field::Model, Field::Url])),
            ["sheets[0].columns:invalid"]
        );
        let mut bad = request(&[Field::Category, Field::Model]);
        bad.sheets[0].header_row = 3;
        bad.sheets.push(SheetRequest {
            sheet: 1,
            kind: SheetKind::Items,
            header_row: 1,
            columns: vec![],
            exclude_rows: vec![],
            import_again_rows: vec![],
        });
        assert_eq!(
            codes(&bad),
            ["sheets[0].header_row:invalid", "sheets[1].sheet:invalid"]
        );
        assert_eq!(
            codes(&PlanRequest {
                sheets: vec![],
                lists: vec![],
                boxes: vec![],
                weapons: vec![],
                ammo: vec![],
            }),
            ["sheets:required"]
        );
        // A chosen entry that is not one of the inventory.
        let mut foreign = request(&[Field::Category, Field::Model]);
        foreign.lists.push(ListChoice {
            list: ImportList::Category,
            key: "messer".into(),
            parent_key: None,
            use_id: Some(Uuid::now_v7()),
            category_kind: None,
            vendor_kind: None,
            take_proposal: None,
            alias: None,
        });
        assert_eq!(codes(&foreign), ["not_found"]);
    }
}
