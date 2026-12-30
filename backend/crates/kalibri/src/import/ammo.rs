//! Sheets of kind [`SheetKind::Ammo`] ("Amunation", `concept/flows.md` 6): one box per row.
//!
//! - The product (`ammo_types`) is the brand, the calibre and the description, after the lists
//!   are resolved: descriptions that differ only in case, spaces or punctuation (their name
//!   key) are one product, spelled as in its first row; calibre spellings that are one calibre
//!   ("9mm Para/Luger", "9mm Luger") are one product. A product of the inventory with the same
//!   brand, calibre and name key is used; else the commit creates it, with the Art of its first
//!   row and the values of its latest box (by purchase date, then row) for the next purchase.
//! - Numbers (R-08, data-model.md 4.2): `InvNr` is kept as it is, although the old file
//!   counted per brand and calibre. A number that two boxes of one product carry, or that the
//!   product has given before, is an error of each of those rows ([`DUPLICATE`],
//!   [`GIVEN_BEFORE`]) and listed with its product: the commit is refused until it is resolved
//!   by renumbering a box (`boxes[].renumber`), moving a box to a product of another description
//!   (`boxes[].description`) or leaving a row out. Rows without a number, and renumbered ones,
//!   get the numbers after the product's highest one (kept numbers and `next_box_no`), in the
//!   order of purchase date, then sheet and row. The database records each number when its box
//!   is written and moves `next_box_no` past it (M1.8), so each product continues after its own
//!   highest number.
//! - Verschleiss becomes one `opening` movement on the purchase date; Noch verfügbar is checked
//!   against Stück and Verschleiss, or gives the Verschleiss when that is empty.
//! - Price: "Preis Total" is the box price; empty or "-" is unknown (R-24); a price per round
//!   without a total makes the box price through `calc::box_price` (thousandths × Stück,
//!   rounded to Rappen). A price per round next to a total is not read (the old sheet
//!   calculates it).
//! - Boxes with the same purchase date and Kaufort are one purchase.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::Serialize;
use sqlx::PgConnection;
use time::Date;
use utoipa::ToSchema;
use uuid::Uuid;

use super::{
    Field, SheetKind,
    items::{Ids, Problems, list_value, url},
    plan::{ImportList, ListEntry, ListRef, Problem, Resolved, RowCells, Severity},
    value,
};
use crate::{
    access::InventoryId,
    api::{
        ammo::{ARTICLE_NO_MAX, BOX_ROUNDS_MAX, NAME_MAX},
        ammo_boxes::{BOX_NO_MAX, LOT_NO_MAX, NOTE_MAX},
    },
    db::{
        self,
        ammo::{Booking, BookingError, MovementReason},
    },
    error::ApiError,
    lists::name_key,
    text,
};

pub const FIELDS: &[Field] = &[
    Field::Category,
    Field::Calibre,
    Field::Manufacturer,
    Field::Description,
    Field::BoxNo,
    Field::Rounds,
    Field::RoundsUsed,
    Field::RoundsRemaining,
    Field::PaidPrice,
    Field::PricePerRound,
    Field::PurchaseDate,
    Field::Vendor,
    Field::ArticleNo,
    Field::Url,
    Field::LotNo,
    Field::Remark,
];

pub const REQUIRED: &[Field] = &[
    Field::Category,
    Field::Calibre,
    Field::Manufacturer,
    Field::Description,
    Field::Rounds,
    Field::PurchaseDate,
];

/// A number two boxes of one product carry in the file.
pub const DUPLICATE: &str = "duplicate_number";
/// A number the product has given before (to a box of the inventory, also one deleted since).
pub const GIVEN_BEFORE: &str = "number_given";

/// The kind of sheet of this module.
pub const KIND: SheetKind = SheetKind::Ammo;

/// One box as it will be written.
#[derive(Debug)]
pub struct BoxRow {
    /// The Art: a category of scope `ammo`.
    pub category: ListRef,
    pub calibre: ListRef,
    pub brand: ListRef,
    pub vendor: Option<ListRef>,
    /// The description: the product's name.
    pub product_name: String,
    /// The number in the file.
    pub number: Option<i32>,
    pub rounds: i32,
    /// Verschleiss.
    pub used: i32,
    pub price_rappen: Option<i64>,
    pub purchase_date: Date,
    pub article_no: Option<String>,
    pub url: Option<String>,
    pub lot_no: Option<String>,
    pub note: Option<String>,
    /// Set by [`check`]: the number the box gets, and its product (an index of the plan's
    /// products).
    pub box_no: Option<i32>,
    pub product: Option<usize>,
}

impl BoxRow {
    /// The list values the row names.
    pub fn list_refs(&self) -> impl Iterator<Item = &ListRef> {
        [
            Some(&self.category),
            Some(&self.calibre),
            Some(&self.brand),
            self.vendor.as_ref(),
        ]
        .into_iter()
        .flatten()
    }
}

/// A description the user gives a box instead of the one in the file (`boxes[].description`),
/// checked like a product name.
pub fn checked_name(name: &str) -> Result<String, &'static str> {
    let name = name.trim();
    if name.is_empty() || name_key(name).is_empty() {
        Err("required")
    } else if name.chars().count() > NAME_MAX {
        Err("too_long")
    } else if text::has_hidden(name) {
        Err("invalid")
    } else {
        Ok(name.to_owned())
    }
}

/// Reads one row. `None` when a required value is missing or unreadable (the problems say
/// which).
#[must_use]
#[allow(clippy::too_many_lines)] // one flat list of fields reads best
pub fn parse(cells: &RowCells<'_>) -> (Option<BoxRow>, Vec<Problem>) {
    let mut problems = Problems::default();
    let mut list = |field: Field, list: ImportList| {
        let value = list_value(&mut problems, cells, field, list, None);
        if value.is_none() && cells.get(field).is_empty() {
            problems.error(field, "required");
        }
        value
    };
    let category = list(Field::Category, ImportList::AmmoCategory);
    let calibre = list(Field::Calibre, ImportList::Calibre);
    let brand = list(Field::Manufacturer, ImportList::Manufacturer);
    let vendor = list_value(
        &mut problems,
        cells,
        Field::Vendor,
        ImportList::Vendor,
        None,
    );
    let product_name = {
        let name = cells.get(Field::Description).trim();
        if name.is_empty() || name_key(name).is_empty() {
            problems.error(Field::Description, "required");
            None
        } else {
            problems.text(Field::Description, name, NAME_MAX, false)
        }
    };
    let number = value::box_no(cells.get(Field::BoxNo), BOX_NO_MAX).unwrap_or_else(|_| {
        problems.error(Field::BoxNo, "invalid");
        None
    });
    let rounds = match value::count(cells.get(Field::Rounds), 1, BOX_ROUNDS_MAX) {
        Ok(Some(rounds)) => Some(rounds),
        Ok(None) => {
            problems.error(Field::Rounds, "required");
            None
        }
        Err(value::Invalid) => {
            problems.error(Field::Rounds, "invalid");
            None
        }
    };
    let mut count = |field: Field| {
        value::count(cells.get(field), 0, BOX_ROUNDS_MAX).unwrap_or_else(|_| {
            problems.error(field, "invalid");
            None
        })
    };
    let used = count(Field::RoundsUsed);
    let remaining = count(Field::RoundsRemaining);
    let mut used_rounds = 0;
    if let Some(rounds) = rounds {
        if used.is_some_and(|used| used > rounds) {
            problems.error(Field::RoundsUsed, "more_than_box");
        } else if remaining.is_some_and(|remaining| remaining > rounds) {
            problems.error(Field::RoundsRemaining, "more_than_box");
        } else if let (Some(used), Some(remaining)) = (used, remaining)
            && used + remaining != rounds
        {
            problems.error(Field::RoundsRemaining, "mismatch");
        }
        used_rounds = used
            .or_else(|| remaining.map(|remaining| rounds - remaining))
            .unwrap_or(0)
            .clamp(0, rounds);
    }
    // A price per round only where there is no total: the old sheet calculates it otherwise.
    let price_rappen = match value::price(cells.get(Field::PaidPrice)) {
        Ok(Some(total)) => Some(total),
        Ok(None) => match value::per_round(cells.get(Field::PricePerRound)) {
            Ok(Some(per_round)) => rounds.and_then(|rounds| {
                kalibri_calc::box_price(per_round, i64::from(rounds))
                    .map_err(|_| problems.error(Field::PricePerRound, "invalid"))
                    .ok()
            }),
            Ok(None) => None,
            Err(value::Invalid) => {
                problems.error(Field::PricePerRound, "invalid");
                None
            }
        },
        Err(value::Invalid) => {
            problems.error(Field::PaidPrice, "invalid");
            None
        }
    };
    let purchase_date = match value::date(cells.get(Field::PurchaseDate)) {
        Ok(Some(date)) => Some(date),
        Ok(None) => {
            problems.error(Field::PurchaseDate, "required");
            None
        }
        Err(value::Invalid) => {
            problems.error(Field::PurchaseDate, "invalid");
            None
        }
    };
    let article_no = problems.text(
        Field::ArticleNo,
        cells.get(Field::ArticleNo),
        ARTICLE_NO_MAX,
        false,
    );
    let url = url(&mut problems, cells.get(Field::Url));
    let lot_no = problems.text(Field::LotNo, cells.get(Field::LotNo), LOT_NO_MAX, false);
    let mut note = String::new();
    for (header, remark) in cells.all(Field::Remark) {
        if !note.is_empty() {
            note.push('\n');
        }
        if header.is_empty() {
            note.push_str(remark);
        } else {
            note.push_str(header);
            note.push_str(": ");
            note.push_str(remark);
        }
    }
    let note = problems.text(Field::Remark, &note, NOTE_MAX, true);
    let row = match (
        category,
        calibre,
        brand,
        product_name,
        rounds,
        purchase_date,
    ) {
        (
            Some(category),
            Some(calibre),
            Some(brand),
            Some(product_name),
            Some(rounds),
            Some(purchase_date),
        ) => Some(BoxRow {
            category,
            calibre,
            brand,
            vendor,
            product_name,
            number,
            rounds,
            used: used_rounds,
            price_rappen,
            purchase_date,
            article_no,
            url,
            lot_no,
            note,
            box_no: None,
            product: None,
        }),
        _ => None,
    };
    (row, problems.0)
}

/// A product of the inventory, as the plan needs it.
#[derive(Debug, Clone)]
pub struct ExistingProduct {
    pub entry: ListEntry,
    pub next_box_no: i32,
    /// Every number it has given (`ammo_box_numbers`).
    pub numbers: HashSet<i32>,
}

/// Where a row is: the sheet (from 0) and the row (from 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, ToSchema)]
pub struct RowRef {
    pub sheet: u32,
    pub row: u32,
}

/// A number that more than one box of a product would carry: the commit is refused until it
/// is resolved.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Duplicate {
    pub box_no: i32,
    /// The rows of the file that carry it.
    pub rows: Vec<RowRef>,
    /// The product gave it before (to a box of the inventory, also to one deleted since).
    pub given_before: bool,
}

/// The values a new product takes for the next purchase: those of its latest box.
#[derive(Debug, Clone, Default)]
pub struct Defaults {
    pub rounds: Option<i32>,
    pub price_rappen: Option<i64>,
    pub vendor: Option<ListRef>,
    pub article_no: Option<String>,
    pub url: Option<String>,
}

/// A product of the import.
#[derive(Debug, Clone)]
pub struct Product {
    pub brand: ListRef,
    pub calibre: ListRef,
    /// The Art of its first row (for a new product).
    pub category: ListRef,
    /// As written in its first row, or the existing product's name.
    pub name: String,
    pub key: String,
    /// The other spellings of the description in the file.
    pub spellings: Vec<String>,
    pub existing: Option<ExistingProduct>,
    pub boxes: u32,
    /// Boxes that keep the number of the file.
    pub kept: u32,
    /// Boxes that get the next numbers.
    pub numbered: u32,
    /// `next_box_no` after the commit.
    pub next_box_no: i32,
    pub duplicates: Vec<Duplicate>,
    pub defaults: Defaults,
}

/// What the preview shows of a product.
#[derive(Debug, Serialize, ToSchema)]
pub struct ProductPreview {
    /// The brand as written in the file (a value of the list `manufacturer`).
    pub brand: String,
    pub brand_key: String,
    /// The calibre as written in the file (a value of the list `calibre`).
    pub calibre: String,
    pub calibre_key: String,
    /// The description as written in its first row (for a product that exists: its name).
    pub name: String,
    /// Other spellings of the description in the file that are taken as this product (they
    /// differ only in case, spaces or punctuation). To keep one apart, give its boxes another
    /// description (`boxes[].description`).
    pub spellings: Vec<String>,
    /// `use_existing`: a product of the inventory; `create`: a new one.
    pub action: super::plan::ListAction,
    pub existing: Option<ListEntry>,
    /// Boxes to import.
    pub boxes: u32,
    /// Of them, boxes that keep the number of the file.
    pub kept_numbers: u32,
    /// Of them, boxes that get the next numbers (no number in the file, or renumbered).
    pub new_numbers: u32,
    /// The number the next box of this product gets after the commit.
    pub next_box_no: i32,
    /// Numbers that more than one box would carry: each blocks the commit until resolved.
    pub duplicates: Vec<Duplicate>,
}

impl Product {
    #[must_use]
    pub fn preview(&self) -> ProductPreview {
        ProductPreview {
            brand: self.brand.name.clone(),
            brand_key: self.brand.key.clone(),
            calibre: self.calibre.name.clone(),
            calibre_key: self.calibre.key.clone(),
            name: self.name.clone(),
            spellings: self.spellings.clone(),
            action: if self.existing.is_some() {
                super::plan::ListAction::UseExisting
            } else {
                super::plan::ListAction::Create
            },
            existing: self.existing.as_ref().map(|e| e.entry.clone()),
            boxes: self.boxes,
            kept_numbers: self.kept,
            new_numbers: self.numbered,
            next_box_no: self.next_box_no,
            duplicates: self.duplicates.clone(),
        }
    }
}

/// A row to import, for [`check`].
pub struct Numbering<'a> {
    pub at: RowRef,
    pub data: &'a mut BoxRow,
    /// The user asked for the next number instead of the file's.
    pub renumber: bool,
    pub problems: &'a mut Vec<Problem>,
}

/// What [`check`] needs of the resolved lists and the inventory.
pub trait Lookup {
    fn resolved(&self, value: &ListRef) -> Option<Resolved>;
    /// The product with this brand, calibre and name key, if both are entries that exist.
    fn existing(&self, brand: Uuid, calibre: Uuid, key: &str) -> Option<&ExistingProduct>;
}

type ProductKey = (Resolved, Resolved, String);

fn error(problems: &mut Vec<Problem>, field: Field, code: &'static str) {
    problems.push(Problem {
        field: Some(field),
        code,
        severity: Severity::Error,
    });
}

/// Rules across rows and against the inventory, after the lists are resolved: the products,
/// the numbers (kept, duplicate, given before, next), a date in the future. Sets each row's
/// `product` and `box_no`; returns the products in the order of their first row.
#[allow(clippy::too_many_lines)] // the numbering in its steps
pub fn check(
    rows: &mut [Numbering<'_>],
    lookup: &impl Lookup,
    today: Option<Date>,
) -> Vec<Product> {
    let mut products: Vec<Product> = Vec::new();
    let mut index: HashMap<ProductKey, usize> = HashMap::new();
    let mut members: Vec<Vec<usize>> = Vec::new();
    for (n, row) in rows.iter_mut().enumerate() {
        if today.is_some_and(|today| row.data.purchase_date > today) {
            row.problems.push(Problem {
                field: Some(Field::PurchaseDate),
                code: "future_date",
                severity: Severity::Warning,
            });
        }
        let (Some(brand), Some(calibre)) = (
            lookup.resolved(&row.data.brand),
            lookup.resolved(&row.data.calibre),
        ) else {
            continue;
        };
        let key = name_key(&row.data.product_name);
        let at = *index
            .entry((brand, calibre, key.clone()))
            .or_insert_with(|| {
                let existing = match (brand, calibre) {
                    (Resolved::Existing(brand), Resolved::Existing(calibre)) => {
                        lookup.existing(brand, calibre, &key).cloned()
                    }
                    _ => None,
                };
                products.push(Product {
                    brand: row.data.brand.clone(),
                    calibre: row.data.calibre.clone(),
                    category: row.data.category.clone(),
                    name: existing
                        .as_ref()
                        .map_or_else(|| row.data.product_name.clone(), |e| e.entry.name.clone()),
                    key: key.clone(),
                    spellings: Vec::new(),
                    next_box_no: existing.as_ref().map_or(1, |e| e.next_box_no),
                    existing,
                    boxes: 0,
                    kept: 0,
                    numbered: 0,
                    duplicates: Vec::new(),
                    defaults: Defaults::default(),
                });
                members.push(Vec::new());
                products.len() - 1
            });
        let product = &mut products[at];
        if row.data.product_name != product.name
            && !product.spellings.contains(&row.data.product_name)
        {
            product.spellings.push(row.data.product_name.clone());
        }
        product.boxes += 1;
        row.data.product = Some(at);
        members[at].push(n);
    }
    for (at, product) in products.iter_mut().enumerate() {
        let given = product
            .existing
            .as_ref()
            .map_or_default(|e| e.numbers.clone());
        // The numbers kept, and the rows that carry each.
        let mut kept: BTreeMap<i32, Vec<usize>> = BTreeMap::new();
        let mut to_number: Vec<usize> = Vec::new();
        for &n in &members[at] {
            match (rows[n].data.number, rows[n].renumber) {
                (Some(number), false) => kept.entry(number).or_default().push(n),
                _ => to_number.push(n),
            }
        }
        for (&number, carriers) in &kept {
            let given_before = given.contains(&number);
            if carriers.len() > 1 || given_before {
                for &n in carriers {
                    error(
                        rows[n].problems,
                        Field::BoxNo,
                        if given_before {
                            GIVEN_BEFORE
                        } else {
                            DUPLICATE
                        },
                    );
                }
                let mut at_rows: Vec<RowRef> = carriers.iter().map(|&n| rows[n].at).collect();
                at_rows.sort_unstable();
                product.duplicates.push(Duplicate {
                    box_no: number,
                    rows: at_rows,
                    given_before,
                });
            }
            for &n in carriers {
                rows[n].data.box_no = Some(number);
            }
            product.kept += u32::try_from(carriers.len()).unwrap_or(u32::MAX);
        }
        // The others in the order of purchase date, then sheet and row, after the highest.
        to_number.sort_by_key(|&n| (rows[n].data.purchase_date, rows[n].at));
        let highest = kept.keys().next_back().copied().unwrap_or(0);
        let mut next = product.next_box_no.max(highest.saturating_add(1));
        for n in to_number {
            if next > BOX_NO_MAX {
                error(rows[n].problems, Field::BoxNo, "invalid");
            } else {
                rows[n].data.box_no = Some(next);
                product.numbered += 1;
            }
            next = next.saturating_add(1);
        }
        product.next_box_no = next.min(BOX_NO_MAX.saturating_add(1));
        // The values for the next purchase: those of the latest box.
        if let Some(&latest) = members[at]
            .iter()
            .max_by_key(|&&n| (rows[n].data.purchase_date, rows[n].at))
        {
            let box_row = &rows[latest].data;
            product.defaults = Defaults {
                rounds: Some(box_row.rounds),
                price_rappen: box_row.price_rappen,
                vendor: box_row.vendor.clone(),
                article_no: box_row.article_no.clone(),
                url: box_row.url.clone(),
            };
        }
    }
    products
}

/// Writes the boxes of a batch: the new products, one purchase per purchase date and Kaufort,
/// each box with its number (recorded by the database), and an `opening` movement for its
/// Verschleiss. `reusable` tells it of an ammunition category (by ID). The IDs of the
/// products, in their order.
pub async fn write(
    tx: &mut PgConnection,
    scope: InventoryId,
    batch: Uuid,
    products: &[Product],
    rows: &[&BoxRow],
    ids: &impl Ids,
    reusable: &impl Fn(Uuid) -> bool,
) -> Result<Vec<Uuid>, ApiError> {
    let product_ids = write_products(tx, scope, batch, products, ids, reusable).await?;
    write_boxes(tx, scope, batch, &product_ids, rows, ids).await?;
    Ok(product_ids)
}

/// Creates the products that are not there yet; the IDs of all, in their order.
async fn write_products(
    tx: &mut PgConnection,
    scope: InventoryId,
    batch: Uuid,
    products: &[Product],
    ids: &impl Ids,
    reusable: &impl Fn(Uuid) -> bool,
) -> Result<Vec<Uuid>, ApiError> {
    let mut product_ids: Vec<Uuid> = Vec::with_capacity(products.len());
    for product in products {
        if let Some(existing) = &product.existing {
            product_ids.push(existing.entry.id);
            continue;
        }
        let category = ids.id(&product.category)?;
        let vendor = product
            .defaults
            .vendor
            .as_ref()
            .map(|v| ids.id(v))
            .transpose()?;
        let id = sqlx::query_scalar!(
            "INSERT INTO ammo_types (inventory_id, category_id, calibre_id, manufacturer_id, name,
                                     name_key, default_rounds, default_price_rappen,
                                     default_vendor_id, article_no, url, reusable, import_batch_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
             RETURNING id",
            scope.get(),
            category,
            ids.id(&product.calibre)?,
            ids.id(&product.brand)?,
            product.name,
            product.key,
            product.defaults.rounds,
            product.defaults.price_rappen,
            vendor,
            product.defaults.article_no,
            product.defaults.url,
            reusable(category),
            batch,
        )
        .fetch_one(&mut *tx)
        .await?;
        product_ids.push(id);
    }
    Ok(product_ids)
}

/// Writes one box after the other: its purchase (once per purchase date and Kaufort), the box
/// with its number, its `opening` movement.
async fn write_boxes(
    tx: &mut PgConnection,
    scope: InventoryId,
    batch: Uuid,
    product_ids: &[Uuid],
    rows: &[&BoxRow],
    ids: &impl Ids,
) -> Result<(), ApiError> {
    let mut purchases: HashMap<(Date, Option<Uuid>), Uuid> = HashMap::new();
    for row in rows {
        let (Some(product), Some(box_no)) = (row.product, row.box_no) else {
            return Err(ApiError::Internal(
                "a box without its product or number".into(),
            ));
        };
        let vendor = row.vendor.as_ref().map(|v| ids.id(v)).transpose()?;
        let purchase = if let Some(id) = purchases.get(&(row.purchase_date, vendor)) {
            *id
        } else {
            let id = sqlx::query_scalar!(
                "INSERT INTO purchases (inventory_id, date, vendor_id, import_batch_id)
                 VALUES ($1, $2, $3, $4) RETURNING id",
                scope.get(),
                row.purchase_date,
                vendor,
                batch,
            )
            .fetch_one(&mut *tx)
            .await?;
            purchases.insert((row.purchase_date, vendor), id);
            id
        };
        let box_id = sqlx::query_scalar!(
            "INSERT INTO ammo_boxes (inventory_id, ammo_type_id, box_no, purchase_id,
                                     rounds_initial, rounds_remaining, price_rappen, lot_no,
                                     article_no, url, note, import_batch_id)
             VALUES ($1, $2, $3, $4, $5, $5, $6, $7, $8, $9, $10, $11)
             RETURNING id",
            scope.get(),
            product_ids[product],
            box_no,
            purchase,
            row.rounds,
            row.price_rappen,
            row.lot_no,
            row.article_no,
            row.url,
            row.note,
            batch,
        )
        .fetch_one(&mut *tx)
        .await?;
        if row.used > 0 {
            let booking = Booking {
                box_id,
                reason: MovementReason::Opening,
                rounds: -row.used,
                date: row.purchase_date,
                note: None,
                import_batch_id: Some(batch),
                session_line_id: None,
            };
            db::ammo::book(tx, scope, &booking)
                .await
                .map_err(|error| match error {
                    BookingError::Database(error) => ApiError::from(error),
                    BookingError::NotFound | BookingError::OutOfBox => {
                        ApiError::Internal("an opening movement outside its box".into())
                    }
                })?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_row(cells: &[(Field, &str, &str)]) -> (Option<BoxRow>, Vec<(Field, &'static str)>) {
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

    fn row<'a>(extra: &[(Field, &'a str, &'a str)]) -> Vec<(Field, &'a str, &'a str)> {
        let mut cells = vec![
            (Field::Category, "Art", "Pistolenpatrone"),
            (Field::Calibre, "Kaliber", "9mm Luger"),
            (Field::Manufacturer, "Marke", "Muster Munition"),
            (Field::Description, "Beschreibung", "FMJ 124gr"),
            (Field::Rounds, "Stück", "50"),
            (Field::PurchaseDate, "Kaufdatum", "12.03.2020"),
        ];
        for cell in extra {
            cells.retain(|(field, _, _)| *field != cell.0);
            cells.push(*cell);
        }
        cells
    }

    #[test]
    fn a_full_row_is_read_with_its_values() {
        let (data, problems) = parse_row(&row(&[
            (Field::BoxNo, "InvNr", "64"),
            (Field::RoundsUsed, "Verschleiss", "12"),
            (Field::RoundsRemaining, "Noch verfügbar", "38"),
            (Field::PaidPrice, "Preis Total", "24.50"),
            (Field::PricePerRound, "Preis pro Stück", "0.49"),
            (Field::Vendor, "Kaufort", "Musterwaffen AG"),
            (Field::LotNo, "Losnummer", "L-1"),
            (Field::Remark, "Bemerkung", "=am Stand"),
        ]));
        assert_eq!(problems, []);
        let data = data.unwrap();
        assert_eq!(data.category.list, ImportList::AmmoCategory);
        assert_eq!(data.brand.key, "mustermunition");
        assert_eq!(data.number, Some(64));
        assert_eq!((data.rounds, data.used), (50, 12));
        assert_eq!(data.price_rappen, Some(2450));
        assert_eq!(data.purchase_date, time::macros::date!(2020 - 03 - 12));
        assert_eq!(data.note.as_deref(), Some("Bemerkung: =am Stand"));
        assert_eq!(data.lot_no.as_deref(), Some("L-1"));
    }

    #[test]
    fn prices_are_unknown_or_from_the_price_per_round() {
        let price = |cells: &[(Field, &'static str, &'static str)]| {
            let (data, problems) = parse_row(&row(cells));
            (data.and_then(|d| d.price_rappen), problems)
        };
        // "-" and empty: unknown, also with a price per round of the formula next to it.
        assert_eq!(
            price(&[(Field::PaidPrice, "Preis Total", "-")]),
            (None, vec![])
        );
        assert_eq!(
            price(&[
                (Field::PaidPrice, "Preis Total", ""),
                (Field::PricePerRound, "Preis pro Stück", "")
            ]),
            (None, vec![])
        );
        // A price per round without a total: times Stück, through calc (0.45 × 50 = 22.50).
        assert_eq!(
            price(&[(Field::PricePerRound, "Preis pro Stück", "0.45")]),
            (Some(2250), vec![])
        );
        assert_eq!(
            price(&[
                (Field::PaidPrice, "Preis Total", "-"),
                (Field::PricePerRound, "Preis pro Stück", "0.333"),
                (Field::Rounds, "Stück", "3"),
            ]),
            (Some(100), vec![])
        );
        // Next to a total, a price per round is not read (not even a long formula value).
        assert_eq!(
            price(&[
                (Field::PaidPrice, "Preis Total", "13.70"),
                (
                    Field::PricePerRound,
                    "Preis pro Stück",
                    "0.27400000000000002"
                ),
            ]),
            (Some(1370), vec![])
        );
        assert_eq!(
            price(&[(Field::PricePerRound, "Preis pro Stück", "0.4495")]),
            (None, vec![(Field::PricePerRound, "invalid")])
        );
        assert_eq!(
            price(&[(Field::PaidPrice, "Preis Total", "gratis")]),
            (None, vec![(Field::PaidPrice, "invalid")])
        );
    }

    #[test]
    fn verschleiss_and_noch_verfuegbar_agree() {
        let used = |cells: &[(Field, &'static str, &'static str)]| {
            let (data, problems) = parse_row(&row(cells));
            (data.map(|d| d.used), problems)
        };
        assert_eq!(used(&[]), (Some(0), vec![]));
        assert_eq!(
            used(&[(Field::RoundsUsed, "Verschleiss", "50")]),
            (Some(50), vec![])
        );
        // Only Noch verfügbar: the Verschleiss follows from it.
        assert_eq!(
            used(&[(Field::RoundsRemaining, "Noch verfügbar", "20")]),
            (Some(30), vec![])
        );
        assert_eq!(
            used(&[
                (Field::RoundsUsed, "Verschleiss", "10"),
                (Field::RoundsRemaining, "Noch verfügbar", "20")
            ])
            .1,
            [(Field::RoundsRemaining, "mismatch")]
        );
        assert_eq!(
            used(&[(Field::RoundsUsed, "Verschleiss", "51")]).1,
            [(Field::RoundsUsed, "more_than_box")]
        );
        assert_eq!(
            used(&[(Field::RoundsUsed, "Verschleiss", "-1")]).1,
            [(Field::RoundsUsed, "invalid")]
        );
    }

    #[test]
    fn missing_and_invalid_values_are_problems_of_their_field() {
        let (data, problems) = parse_row(&[
            (Field::Category, "Art", ""),
            (Field::Calibre, "Kaliber", "9mm Luger"),
            (Field::Manufacturer, "Marke", "Muster Munition"),
            (Field::Description, "Beschreibung", "--"),
            (Field::Rounds, "Stück", "0"),
            (Field::BoxNo, "InvNr", "1.5"),
            (Field::PurchaseDate, "Kaufdatum", ""),
        ]);
        assert!(data.is_none());
        for expected in [
            (Field::Category, "required"),
            (Field::Description, "required"),
            (Field::Rounds, "invalid"),
            (Field::BoxNo, "invalid"),
            (Field::PurchaseDate, "required"),
        ] {
            assert!(problems.contains(&expected), "{expected:?} in {problems:?}");
        }
        assert_eq!(checked_name(" FMJ 124 gr "), Ok("FMJ 124 gr".to_owned()));
        assert_eq!(checked_name(" - "), Err("required"));
        assert_eq!(checked_name(&"x".repeat(101)), Err("too_long"));
        assert_eq!(checked_name("a\u{202e}b"), Err("invalid"));
    }

    struct Lists {
        existing: HashMap<(Uuid, Uuid, String), ExistingProduct>,
    }

    const BRAND: Uuid = Uuid::from_u128(1);
    const CALIBRE: Uuid = Uuid::from_u128(2);

    impl Lookup for Lists {
        fn resolved(&self, value: &ListRef) -> Option<Resolved> {
            Some(match value.list {
                ImportList::Manufacturer => Resolved::Existing(BRAND),
                // "9mm Para/Luger" is the same calibre.
                _ => Resolved::Existing(CALIBRE),
            })
        }

        fn existing(&self, brand: Uuid, calibre: Uuid, key: &str) -> Option<&ExistingProduct> {
            self.existing.get(&(brand, calibre, key.to_owned()))
        }
    }

    /// Rows of (description, calibre, number, date) through [`check`]: each row's number and
    /// problem codes, and the products.
    /// Each row's number and problem codes.
    type Numbers = Vec<(Option<i32>, Vec<&'static str>)>;

    fn numbered(
        lines: &[(&str, &str, &str, &str)],
        renumber: &[usize],
        lists: &Lists,
    ) -> (Numbers, Vec<Product>) {
        let mut data: Vec<BoxRow> = lines
            .iter()
            .map(|(name, calibre, number, date)| {
                parse_row(&row(&[
                    (Field::Description, "Beschreibung", name),
                    (Field::Calibre, "Kaliber", calibre),
                    (Field::BoxNo, "InvNr", number),
                    (Field::PurchaseDate, "Kaufdatum", date),
                ]))
                .0
                .unwrap()
            })
            .collect();
        let mut problems: Vec<Vec<Problem>> = vec![Vec::new(); data.len()];
        let mut rows: Vec<Numbering<'_>> = data
            .iter_mut()
            .zip(problems.iter_mut())
            .zip(2_u32..)
            .enumerate()
            .map(|(n, ((data, problems), row))| Numbering {
                at: RowRef { sheet: 0, row },
                data,
                renumber: renumber.contains(&n),
                problems,
            })
            .collect();
        let products = check(&mut rows, lists, Some(time::macros::date!(2026 - 12 - 29)));
        drop(rows);
        (
            data.iter()
                .zip(&problems)
                .map(|(d, p)| (d.box_no, p.iter().map(|p| p.code).collect()))
                .collect(),
            products,
        )
    }

    #[test]
    fn numbers_are_kept_and_the_others_follow_the_highest() {
        let lists = Lists {
            existing: HashMap::new(),
        };
        let (rows, products) = numbered(
            &[
                // Counted per brand and calibre: this product has 1, 3, 4.
                ("FMJ 124gr", "9mm Luger", "1", "01.01.2020"),
                ("JHP 115gr", "9mm Luger", "2", "01.01.2020"),
                ("FMJ 124 GR", "9mm Para/Luger", "3", "02.02.2020"),
                ("fmj 124gr", "9mm Luger", "4", "02.02.2020"),
                // Without a number: after the highest, by purchase date, then row.
                ("FMJ 124gr", "9mm Luger", "", "05.05.2021"),
                ("FMJ 124gr", "9mm Luger", "", "03.03.2021"),
                ("JHP 115gr", "9mm Luger", "", "2031-01-01"),
            ],
            &[],
            &lists,
        );
        let numbers: Vec<Option<i32>> = rows.iter().map(|(n, _)| *n).collect();
        assert_eq!(
            numbers,
            [
                Some(1),
                Some(2),
                Some(3),
                Some(4),
                Some(6),
                Some(5),
                Some(3)
            ]
        );
        assert_eq!(rows[6].1, ["future_date"]);
        assert_eq!(products.len(), 2);
        assert_eq!(products[0].name, "FMJ 124gr");
        assert_eq!(products[0].spellings, ["FMJ 124 GR", "fmj 124gr"]);
        assert_eq!(
            (
                products[0].kept,
                products[0].numbered,
                products[0].next_box_no
            ),
            (3, 2, 7)
        );
        assert_eq!(products[1].next_box_no, 4);
        assert!(products.iter().all(|p| p.duplicates.is_empty()));
        // The latest box gives the values of the next purchase.
        assert_eq!(products[0].defaults.rounds, Some(50));
    }

    #[test]
    fn a_duplicate_within_a_product_is_reported_until_renumbered() {
        let lines = [
            ("FMJ 124gr", "9mm Luger", "1", "01.01.2020"),
            ("FMJ 124gr", "9mm Luger", "2", "01.01.2020"),
            ("FMJ 124gr", "9mm Luger", "2", "01.06.2020"),
            ("JHP 115gr", "9mm Luger", "2", "01.06.2020"),
            ("FMJ 124gr", "9mm Luger", "", "01.03.2020"),
        ];
        let lists = Lists {
            existing: HashMap::new(),
        };
        let (rows, products) = numbered(&lines, &[], &lists);
        assert_eq!(rows[1].1, [DUPLICATE]);
        assert_eq!(rows[2].1, [DUPLICATE]);
        assert!(rows[3].1.is_empty(), "another product may have #2");
        assert_eq!(products[0].duplicates.len(), 1);
        assert_eq!(products[0].duplicates[0].box_no, 2);
        assert_eq!(
            products[0].duplicates[0].rows,
            [RowRef { sheet: 0, row: 3 }, RowRef { sheet: 0, row: 4 }]
        );
        // Renumbered, the box gets a number after the highest, in date order with the box
        // without a number.
        let (rows, products) = numbered(&lines, &[2], &lists);
        assert!(rows.iter().all(|(_, codes)| codes.is_empty()));
        let numbers: Vec<Option<i32>> = rows.iter().map(|(n, _)| *n).collect();
        assert_eq!(numbers, [Some(1), Some(2), Some(4), Some(2), Some(3)]);
        assert_eq!(products[0].next_box_no, 5);
    }

    #[test]
    fn a_product_that_exists_continues_after_its_numbers() {
        let mut existing = HashMap::new();
        existing.insert(
            (BRAND, CALIBRE, "fmj124gr".to_owned()),
            ExistingProduct {
                entry: ListEntry {
                    id: Uuid::from_u128(9),
                    name: "FMJ 124 gr".to_owned(),
                },
                next_box_no: 11,
                numbers: HashSet::from([1, 2, 10]),
            },
        );
        let lists = Lists { existing };
        let (rows, products) = numbered(
            &[
                ("FMJ 124gr", "9mm Luger", "10", "01.01.2020"),
                ("FMJ 124gr", "9mm Luger", "7", "01.01.2020"),
                ("FMJ 124gr", "9mm Luger", "", "01.01.2020"),
            ],
            &[],
            &lists,
        );
        assert_eq!(rows[0].1, [GIVEN_BEFORE]);
        assert!(products[0].duplicates[0].given_before);
        // A gap below next_box_no is kept as written (never given); the new one follows 10.
        assert_eq!(rows[1], (Some(7), vec![]));
        assert_eq!(rows[2], (Some(11), vec![]));
        assert_eq!(products[0].name, "FMJ 124 gr");
        assert_eq!(products[0].next_box_no, 12);
    }
}
