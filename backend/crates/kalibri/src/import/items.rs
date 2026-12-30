//! Sheets of kind [`SheetKind::Items`]: one item per row, with the rules of the items API
//! (`api/items.rs`): Art and Modell required, texts within their lengths and without hidden
//! characters, links `http(s)` only, a calibre only for kinds `shooting` and `accessory`, an
//! own label unique in the inventory. Empty cells stay empty; the quantity is 1 when empty; a
//! price "-" is unknown (R-24).
//!
//! M1.12 (`concept/flows.md` 6): a purchase date in the future is a warning (`future_date`),
//! not an error; a serial number on more than one row, or one that an item of the inventory
//! has, is a hint (`serial_twice`, `serial_exists`; R-18), never an error. A row whose
//! Unterklasse is one of an accessory category but whose Art is another ("Schalldämpfer" under
//! "Schusswaffe", R-19) goes to that category when the user takes the proposal of the preview
//! (see [`super::plan`]); it is not assigned to a weapon and shows as the open task "Zubehör
//! zuordnen". More than one calibre in a cell stays one calibre value (not split).

use std::collections::{HashMap, HashSet};

use kalibri_crypto::{FieldKeys, Zeroizing, field::normalise_serial};
use sqlx::PgConnection;
use time::Date;
use uuid::Uuid;

use super::{
    Field, SheetKind,
    plan::{ImportList, ListRef, Problem, RowCells, Severity},
    value,
};
use crate::{
    access::InventoryId,
    api::items::{
        ARTICLE_NO_MAX, DESCRIPTION_MAX, LABEL_MAX, MODEL_MAX, QUANTITY_MAX, SERIAL_NUMBER_MAX,
        URL_MAX,
    },
    db::lists::ItemKind,
    error::ApiError,
    sensitive, text,
};

pub const FIELDS: &[Field] = &[
    Field::Category,
    Field::Subcategory,
    Field::Manufacturer,
    Field::Model,
    Field::Calibre,
    Field::SerialNumber,
    Field::Description,
    Field::Remark,
    Field::Label,
    Field::Quantity,
    Field::ListPrice,
    Field::PaidPrice,
    Field::PurchaseDate,
    Field::Vendor,
    Field::Url,
    Field::ArticleNo,
];

pub const REQUIRED: &[Field] = &[Field::Category, Field::Model];

/// One row as it will be written.
pub struct ItemRow {
    pub category: ListRef,
    pub subcategory: Option<ListRef>,
    pub manufacturer: Option<ListRef>,
    pub calibre: Option<ListRef>,
    pub vendor: Option<ListRef>,
    pub model: String,
    /// Class A.
    pub serial_number: Option<Zeroizing<String>>,
    pub description: Option<String>,
    pub label: Option<String>,
    pub quantity: i32,
    pub list_price_rappen: Option<i64>,
    pub paid_price_rappen: Option<i64>,
    pub purchase_date: Option<Date>,
    pub purchase_url: Option<String>,
    pub article_no: Option<String>,
    /// The keyed hash of the serial number (as `serial_bidx`), set by the plan for the hint.
    pub serial_index: Option<[u8; 32]>,
}

impl std::fmt::Debug for ItemRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ItemRow([redacted])")
    }
}

impl ItemRow {
    /// The list values the row names.
    pub fn list_refs(&self) -> impl Iterator<Item = &ListRef> {
        [
            Some(&self.category),
            self.subcategory.as_ref(),
            self.manufacturer.as_ref(),
            self.calibre.as_ref(),
            self.vendor.as_ref(),
        ]
        .into_iter()
        .flatten()
    }
}

/// Problems of one row, by field.
#[derive(Default)]
pub(super) struct Problems(pub(super) Vec<Problem>);

impl Problems {
    pub(super) fn error(&mut self, field: Field, code: &'static str) {
        self.0.push(Problem {
            field: Some(field),
            code,
            severity: Severity::Error,
        });
    }

    /// A text within `max` characters, without hidden characters (line breaks only where
    /// `lines`); empty is none.
    pub(super) fn text(
        &mut self,
        field: Field,
        value: &str,
        max: usize,
        lines: bool,
    ) -> Option<String> {
        if value.is_empty() {
            return None;
        }
        if value.chars().count() > max {
            self.error(field, "too_long");
        } else if value
            .chars()
            .any(|c| !(lines && c == '\n') && text::is_hidden(c))
        {
            self.error(field, "invalid");
        }
        Some(value.to_owned())
    }
}

/// Reads one row. `None` when a required value is missing (the problems say which).
#[must_use]
#[allow(clippy::too_many_lines)] // one flat list of fields reads best
pub fn parse(cells: &RowCells<'_>) -> (Option<ItemRow>, Vec<Problem>) {
    let mut problems = Problems::default();
    let category = list_value(
        &mut problems,
        cells,
        Field::Category,
        ImportList::Category,
        None,
    );
    let subcategory = category.as_ref().and_then(|category| {
        list_value(
            &mut problems,
            cells,
            Field::Subcategory,
            ImportList::Subcategory,
            Some(category.key.clone()),
        )
    });
    let manufacturer = list_value(
        &mut problems,
        cells,
        Field::Manufacturer,
        ImportList::Manufacturer,
        None,
    );
    let calibre = list_value(
        &mut problems,
        cells,
        Field::Calibre,
        ImportList::Calibre,
        None,
    );
    let vendor = list_value(
        &mut problems,
        cells,
        Field::Vendor,
        ImportList::Vendor,
        None,
    );
    let model = problems.text(Field::Model, cells.get(Field::Model), MODEL_MAX, false);
    if cells.get(Field::Category).is_empty() {
        problems.error(Field::Category, "required");
    }
    if model.is_none() {
        problems.error(Field::Model, "required");
    }
    let serial_number = {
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
    let mut description = cells.get(Field::Description).to_owned();
    for (header, remark) in cells.all(Field::Remark) {
        if !description.is_empty() {
            description.push('\n');
        }
        if header.is_empty() {
            description.push_str(remark);
        } else {
            description.push_str(header);
            description.push_str(": ");
            description.push_str(remark);
        }
    }
    let description = problems.text(Field::Description, &description, DESCRIPTION_MAX, true);
    let label = problems.text(Field::Label, cells.get(Field::Label), LABEL_MAX, false);
    let quantity = value::count(cells.get(Field::Quantity), 1, QUANTITY_MAX)
        .unwrap_or_else(|value::Invalid| {
            problems.error(Field::Quantity, "invalid");
            None
        })
        .unwrap_or(1);
    let mut amount = |field: Field| {
        value::price(cells.get(field)).unwrap_or_else(|value::Invalid| {
            problems.error(field, "invalid");
            None
        })
    };
    let list_price_rappen = amount(Field::ListPrice);
    let paid_price_rappen = amount(Field::PaidPrice);
    let purchase_date =
        value::date(cells.get(Field::PurchaseDate)).unwrap_or_else(|value::Invalid| {
            problems.error(Field::PurchaseDate, "invalid");
            None
        });
    let purchase_url = url(&mut problems, cells.get(Field::Url));
    let article_no = problems.text(
        Field::ArticleNo,
        cells.get(Field::ArticleNo),
        ARTICLE_NO_MAX,
        false,
    );
    let row = match (category, model) {
        (Some(category), Some(model)) => Some(ItemRow {
            category,
            subcategory,
            manufacturer,
            calibre,
            vendor,
            model,
            serial_number,
            description,
            label,
            quantity,
            list_price_rappen,
            paid_price_rappen,
            purchase_date,
            purchase_url,
            article_no,
            serial_index: None,
        }),
        _ => None,
    };
    (row, problems.0)
}

/// A value of a list: its name as written (checked like a list name), its name key.
pub(super) fn list_value(
    problems: &mut Problems,
    cells: &RowCells<'_>,
    field: Field,
    list: ImportList,
    parent: Option<String>,
) -> Option<ListRef> {
    let name = cells.get(field);
    if name.is_empty() {
        return None;
    }
    let key = crate::lists::name_key(name);
    if name.chars().count() > crate::api::lists::NAME_MAX {
        problems.error(field, "too_long");
        return None;
    }
    if text::has_hidden(name) || key.is_empty() {
        problems.error(field, "invalid");
        return None;
    }
    Some(ListRef {
        list,
        parent,
        key,
        name: name.to_owned(),
    })
}

/// `http` or `https` only, as in the items API.
pub(super) fn url(problems: &mut Problems, value: &str) -> Option<String> {
    let url = problems.text(Field::Url, value, URL_MAX, false)?;
    let lower = url.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"));
    if rest.is_none_or(str::is_empty) || url.contains(char::is_whitespace) {
        problems.error(Field::Url, "invalid");
    }
    Some(url)
}

/// What a row needs of the resolved lists: the kind of the category it goes to (its Art, or
/// the accessory category its Unterklasse moves it to).
pub trait Kinds {
    fn category_kind(&self, row: &ItemRow) -> Option<ItemKind>;
}

/// What the rules across rows compare with in the inventory.
pub struct Inventory<'a, S: std::hash::BuildHasher> {
    /// Own labels, lower case.
    pub labels: &'a HashSet<String, S>,
    /// `serial_bidx` of the items.
    pub serials: &'a HashSet<[u8; 32], S>,
    /// Dates after it are in the future; `None`: not checked.
    pub today: Option<Date>,
}

/// Rules across rows and against the inventory, after the lists are resolved: a calibre only
/// for kinds `shooting` and `accessory`; an own label not taken in the inventory and not twice
/// in the file; a date in the future and a serial number twice as warnings. `rows` are the
/// rows to import, with their problems.
pub fn check<S: std::hash::BuildHasher>(
    rows: &mut [(&ItemRow, &mut Vec<Problem>)],
    kinds: &impl Kinds,
    inventory: &Inventory<'_, S>,
) {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut serials: HashMap<[u8; 32], usize> = HashMap::new();
    for (row, _) in rows.iter() {
        if let Some(label) = &row.label {
            *seen.entry(label.to_lowercase()).or_default() += 1;
        }
        if let Some(index) = row.serial_index {
            *serials.entry(index).or_default() += 1;
        }
    }
    let warn = |problems: &mut Vec<Problem>, field: Field, code: &'static str| {
        problems.push(Problem {
            field: Some(field),
            code,
            severity: Severity::Warning,
        });
    };
    for (row, problems) in rows.iter_mut() {
        if inventory
            .today
            .is_some_and(|today| row.purchase_date.is_some_and(|date| date > today))
        {
            warn(problems, Field::PurchaseDate, "future_date");
        }
        if let Some(index) = row.serial_index {
            if inventory.serials.contains(&index) {
                warn(problems, Field::SerialNumber, "serial_exists");
            } else if serials.get(&index).copied().unwrap_or(0) > 1 {
                warn(problems, Field::SerialNumber, "serial_twice");
            }
        }
        if row.calibre.is_some()
            && !matches!(
                kinds.category_kind(row),
                Some(ItemKind::Shooting | ItemKind::Accessory)
            )
        {
            problems.push(Problem {
                field: Some(Field::Calibre),
                code: "not_for_kind",
                severity: Severity::Error,
            });
        }
        if let Some(label) = &row.label {
            let key = label.to_lowercase();
            let code = if inventory.labels.contains(&key) {
                Some("taken")
            } else if seen.get(&key).copied().unwrap_or(0) > 1 {
                Some("twice_in_file")
            } else {
                None
            };
            if let Some(code) = code {
                problems.push(Problem {
                    field: Some(Field::Label),
                    code,
                    severity: Severity::Error,
                });
            }
        }
    }
}

/// The IDs of the list values, after the new ones were written.
pub trait Ids {
    fn id(&self, value: &ListRef) -> Result<Uuid, ApiError>;
    /// The accessory category the rows of this subcategory go to, when the user took that
    /// proposal.
    fn moved_to(&self, subcategory: &ListRef) -> Option<Uuid>;
}

/// Writes one item of the batch, its serial number sealed for its row; its ID.
pub async fn write(
    tx: &mut PgConnection,
    scope: InventoryId,
    keys: &FieldKeys,
    batch: Uuid,
    row: &ItemRow,
    ids: &impl Ids,
) -> Result<Uuid, ApiError> {
    let id = Uuid::now_v7();
    let serial = row
        .serial_number
        .as_ref()
        .map(|serial| sensitive::SERIAL_NUMBER.seal(keys, id, scope.get(), serial));
    let serial_bidx = row
        .serial_number
        .as_ref()
        .and_then(|serial| keys.serial_index(serial))
        .map(|hash| hash.to_vec());
    let optional = |value: &Option<ListRef>| value.as_ref().map(|v| ids.id(v)).transpose();
    let category = match row.subcategory.as_ref().and_then(|s| ids.moved_to(s)) {
        Some(category) => category,
        None => ids.id(&row.category)?,
    };
    sqlx::query!(
        "INSERT INTO items (id, inventory_id, category_id, subcategory_id, manufacturer_id, model,
                            description, label, quantity, serial_number_enc, serial_bidx,
                            list_price_rappen, paid_price_rappen, purchase_date, vendor_id,
                            purchase_url, article_no, import_batch_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18)",
        id,
        scope.get(),
        category,
        optional(&row.subcategory)?,
        optional(&row.manufacturer)?,
        row.model,
        row.description,
        row.label,
        row.quantity,
        serial,
        serial_bidx,
        row.list_price_rappen,
        row.paid_price_rappen,
        row.purchase_date,
        optional(&row.vendor)?,
        row.purchase_url,
        row.article_no,
        batch,
    )
    .execute(&mut *tx)
    .await?;
    if let Some(calibre) = &row.calibre {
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
    Ok(id)
}

/// The kind of sheet of this module.
pub const KIND: SheetKind = SheetKind::Items;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::plan::RowCells;

    fn parse_row(
        cells: &[(Field, &str, &str)],
    ) -> (Option<ItemRow>, Vec<(Option<Field>, &'static str)>) {
        let row = RowCells::new(cells.to_vec());
        let (item, problems) = parse(&row);
        (
            item,
            problems.into_iter().map(|p| (p.field, p.code)).collect(),
        )
    }

    #[test]
    fn a_full_row_is_read_with_its_values() {
        let (item, problems) = parse_row(&[
            (Field::Category, "Art", "Schusswaffe"),
            (Field::Subcategory, "Unterklasse", "Pistole"),
            (Field::Manufacturer, "Hersteller", "MUSTER Arms"),
            (Field::Model, "Modell", "P 1"),
            (Field::Calibre, "Kaliber", "9mm Para"),
            (Field::SerialNumber, "Seriennummer", "DEMO-0001"),
            (Field::Description, "Beschreibung", "mit 3x Magazin"),
            (Field::Remark, "Bemerkung", "=Geschenk"),
            (Field::Quantity, "Anzahl", ""),
            (Field::PaidPrice, "Preis", "1'250.50"),
            (Field::PurchaseDate, "Kaufdatum", "15.03.2021"),
            (Field::Vendor, "Kaufort", "Musterwaffen AG"),
            (Field::Url, "Link", "https://example.org/p1"),
        ]);
        assert_eq!(problems, []);
        let item = item.unwrap();
        assert_eq!(item.category.key, "schusswaffe");
        assert_eq!(
            item.subcategory.as_ref().unwrap().parent.as_deref(),
            Some("schusswaffe")
        );
        assert_eq!(item.manufacturer.as_ref().unwrap().key, "musterarms");
        assert_eq!(item.manufacturer.as_ref().unwrap().name, "MUSTER Arms");
        assert_eq!(item.calibre.as_ref().unwrap().key, "9mmpara");
        assert_eq!(
            item.serial_number.as_deref().map(String::as_str),
            Some("DEMO-0001")
        );
        assert_eq!(
            item.description.as_deref(),
            Some("mit 3x Magazin\nBemerkung: =Geschenk")
        );
        assert_eq!(item.quantity, 1);
        assert_eq!(item.paid_price_rappen, Some(125_050));
        assert_eq!(
            item.purchase_date,
            Some(time::macros::date!(2021 - 03 - 15))
        );
        assert_eq!(item.purchase_url.as_deref(), Some("https://example.org/p1"));
    }

    #[test]
    fn missing_and_invalid_values_are_problems_of_their_field() {
        let (item, problems) = parse_row(&[
            (Field::Category, "Art", ""),
            (Field::Model, "Modell", "M"),
            (Field::Quantity, "Anzahl", "0"),
            (Field::PaidPrice, "Preis", "12.345"),
            (Field::PurchaseDate, "Kaufdatum", "morgen"),
            (Field::Url, "Link", "www.example.org"),
            (Field::Label, "Kürzel", &"x".repeat(31)),
            (Field::SerialNumber, "Seriennummer", "- -"),
        ]);
        assert!(item.is_none());
        let fields: Vec<_> = problems
            .iter()
            .map(|(field, code)| (field.unwrap(), *code))
            .collect();
        for expected in [
            (Field::Category, "required"),
            (Field::Quantity, "invalid"),
            (Field::PaidPrice, "invalid"),
            (Field::PurchaseDate, "invalid"),
            (Field::Url, "invalid"),
            (Field::Label, "too_long"),
            (Field::SerialNumber, "invalid"),
        ] {
            assert!(fields.contains(&expected), "{expected:?} in {fields:?}");
        }
        let (_, problems) = parse_row(&[(Field::Category, "Art", "Messer")]);
        assert_eq!(problems, [(Some(Field::Model), "required")]);
    }

    struct AllShooting;
    impl Kinds for AllShooting {
        fn category_kind(&self, row: &ItemRow) -> Option<ItemKind> {
            Some(if row.category.key == "messer" {
                ItemKind::Blade
            } else {
                ItemKind::Shooting
            })
        }
    }

    #[test]
    fn calibres_labels_dates_and_serials_are_checked_across_rows() {
        let rows: Vec<ItemRow> = [
            ("Messer", "9 mm", "A", "", ""),
            ("Schusswaffe", "9 mm", "b", "2031-05-01", "DEMO-0000"),
            ("Schusswaffe", "", "B", "2026-12-29", "demo 0000"),
            ("Schusswaffe", "", "taken", "", "DEMO-1"),
            ("Schusswaffe", "", "", "-", "DEMO-2"),
        ]
        .iter()
        .map(|(art, calibre, label, date_or_price, serial)| {
            let date = if date_or_price.starts_with("20") {
                *date_or_price
            } else {
                ""
            };
            let mut row = parse_row(&[
                (Field::Category, "Art", art),
                (Field::Model, "Modell", "M"),
                (Field::Calibre, "Kaliber", calibre),
                (Field::Label, "Kürzel", label),
                (Field::PurchaseDate, "Kaufdatum", date),
                (
                    Field::PaidPrice,
                    "Preis",
                    if date.is_empty() { date_or_price } else { "" },
                ),
                (Field::SerialNumber, "Seriennummer", serial),
            ])
            .0
            .unwrap();
            // The hash stands in for the keyed one: the normalised number.
            row.serial_index = row.serial_number.as_ref().map(|serial| {
                let mut index = [0_u8; 32];
                let normal = normalise_serial(serial);
                index[..normal.len()].copy_from_slice(normal.as_bytes());
                index
            });
            row
        })
        .collect();
        // A price "-" is unknown.
        assert_eq!(rows[4].paid_price_rappen, None);
        let mut problems: Vec<Vec<Problem>> = vec![Vec::new(); rows.len()];
        let mut pairs: Vec<(&ItemRow, &mut Vec<Problem>)> =
            rows.iter().zip(problems.iter_mut()).collect();
        let labels = HashSet::from(["taken".to_owned()]);
        let serials = HashSet::from([rows[4].serial_index.unwrap()]);
        check(
            &mut pairs,
            &AllShooting,
            &Inventory {
                labels: &labels,
                serials: &serials,
                today: Some(time::macros::date!(2026 - 12 - 29)),
            },
        );
        let codes: Vec<Vec<(&str, Severity)>> = problems
            .iter()
            .map(|p| p.iter().map(|p| (p.code, p.severity)).collect())
            .collect();
        let (error, warning) = (Severity::Error, Severity::Warning);
        assert_eq!(
            codes,
            [
                vec![("not_for_kind", error)],
                vec![
                    ("future_date", warning),
                    ("serial_twice", warning),
                    ("twice_in_file", error)
                ],
                vec![("serial_twice", warning), ("twice_in_file", error)],
                vec![("taken", error)],
                vec![("serial_exists", warning)],
            ]
        );
    }
}
