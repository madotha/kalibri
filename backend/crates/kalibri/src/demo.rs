//! The demo seed (M1.14, `concept/repo-and-process.md` 1): `kalibri admin demo-seed <user>`
//! fills an empty inventory with an invented one, for trying the app and for screenshots.
//!
//! Everything here is made up: the brands, models, shops and persons are placeholders
//! ("Muster", "Beispiel", "Demo"), every serial number starts with `DEMO-`. The seed writes
//! what the app would: the lists of the owner's language (seeded first if they are not yet),
//! items with their calibres and class A values sealed with the data key, accessories assigned
//! to weapons and one left free (the open task "Zubehör zuordnen"), a borrowed weapon, a sold
//! one, and ammunition bought in purchases of numbered boxes with movements through the one
//! booking path ([`db::ammo::book`]), one product without a price, and a few shooting sessions
//! saved as the app saves them ([`range_sessions::add`]).
//!
//! It refuses an inventory that holds anything of its own (items, products, purchases,
//! sessions or an import, also in the trash): the seed never mixes with real data. All of it is one
//! transaction.

use std::collections::HashMap;

use kalibri_crypto::FieldKeys;
use sqlx::{PgConnection, PgPool};
use time::{Date, macros::date};
use uuid::Uuid;

use crate::{
    access::InventoryId,
    api::range_sessions::{self, LineInput, SessionInput},
    auth::username,
    db::{
        self,
        ammo::{Booking, BookingError, MovementReason},
    },
    lists::{name_key, seeds},
    sensitive,
};

/// The prefix of every serial number of the demo data.
pub const SERIAL_PREFIX: &str = "DEMO-";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("there is no user {0:?}")]
    UnknownUser(String),
    #[error(
        "the inventory of {0:?} is not empty (items, ammunition, purchases, sessions or an import, \
         also in the trash): the demo seed only fills an empty one"
    )]
    NotEmpty(String),
    #[error("database: {}", db::error_for_log(.0))]
    Database(#[from] sqlx::Error),
    #[error("the demo data does not fit the inventory: {0}")]
    Data(String),
}

impl From<BookingError> for Error {
    fn from(error: BookingError) -> Self {
        match error {
            BookingError::Database(error) => Self::Database(error),
            BookingError::NotFound | BookingError::OutOfBox => {
                Self::Data("a movement outside its box".into())
            }
        }
    }
}

/// What the seed wrote.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Seeded {
    pub items: usize,
    pub products: usize,
    pub boxes: usize,
    pub movements: usize,
    pub sessions: usize,
}

/// Where an item's category comes from: the first category of this kind, and the subcategory
/// of that name (German, English) in it.
struct ItemSeed {
    kind: &'static str,
    subcategory: Option<(&'static str, &'static str)>,
    manufacturer: &'static str,
    model: &'static str,
    label: Option<&'static str>,
    serial: Option<&'static str>,
    calibre: Option<&'static str>,
    borrowed_from: Option<&'static str>,
    paid_rappen: Option<i64>,
    list_rappen: Option<i64>,
    bought: Option<Date>,
    vendor: Option<&'static str>,
    round_count_start: i32,
    history_unknown: bool,
    quantity: i32,
    /// The label of the weapon it is assigned to (accessories), from the day it was bought.
    mounted_on: Option<&'static str>,
    /// Sold on that day for that price.
    sold: Option<(Date, i64)>,
}

const ITEM: ItemSeed = ItemSeed {
    kind: "shooting",
    subcategory: None,
    manufacturer: "Muster Arms",
    model: "",
    label: None,
    serial: None,
    calibre: None,
    borrowed_from: None,
    paid_rappen: None,
    list_rappen: None,
    bought: None,
    vendor: None,
    round_count_start: 0,
    history_unknown: false,
    quantity: 1,
    mounted_on: None,
    sold: None,
};

const PISTOL: (&str, &str) = ("Pistole", "Pistol");
const RIFLE: (&str, &str) = ("Gewehr", "Rifle");
const SHOP: &str = "Musterwaffen AG";
const CLUB: &str = "Schützenverein Beispiel";

const ITEMS: &[ItemSeed] = &[
    ItemSeed {
        subcategory: Some(PISTOL),
        model: "MP9 Sport",
        label: Some("P1"),
        serial: Some("DEMO-0001"),
        calibre: Some("9mm Luger"),
        paid_rappen: Some(98_000),
        list_rappen: Some(105_000),
        bought: Some(date!(2023 - 04 - 15)),
        vendor: Some(SHOP),
        ..ITEM
    },
    ItemSeed {
        subcategory: Some(RIFLE),
        model: "MR308 Match",
        label: Some("G1"),
        serial: Some("DEMO-0002"),
        calibre: Some(".308 Winchester"),
        paid_rappen: Some(245_000),
        bought: Some(date!(2022 - 09 - 03)),
        vendor: Some("Alex Muster"),
        round_count_start: 1200,
        history_unknown: true,
        ..ITEM
    },
    ItemSeed {
        subcategory: Some(RIFLE),
        model: "MK22 Trainer",
        label: Some("K1"),
        serial: Some("DEMO-0003"),
        calibre: Some(".22 LR"),
        paid_rappen: Some(42_000),
        bought: Some(date!(2021 - 06 - 12)),
        vendor: Some(SHOP),
        ..ITEM
    },
    ItemSeed {
        subcategory: Some(RIFLE),
        model: "MR75 Vereinsgewehr",
        serial: Some("DEMO-0004"),
        calibre: Some("7.5x55 Swiss"),
        borrowed_from: Some(CLUB),
        ..ITEM
    },
    ItemSeed {
        subcategory: Some(PISTOL),
        model: "MP7 Classic",
        serial: Some("DEMO-0005"),
        calibre: Some("9mm Luger"),
        paid_rappen: Some(60_000),
        bought: Some(date!(2019 - 03 - 02)),
        vendor: Some(SHOP),
        sold: Some((date!(2024 - 11 - 02), 45_000)),
        ..ITEM
    },
    ItemSeed {
        kind: "blade",
        subcategory: Some(("Taschenmesser", "Pocket knife")),
        manufacturer: "Demo Messerwerk",
        model: "Classic 91",
        paid_rappen: Some(3_500),
        bought: Some(date!(2020 - 12 - 24)),
        ..ITEM
    },
    ItemSeed {
        kind: "tool",
        subcategory: Some(("Multitool", "Multitool")),
        manufacturer: "Demo Messerwerk",
        model: "Werkzeug 12",
        ..ITEM
    },
    ItemSeed {
        kind: "accessory",
        subcategory: Some(("Rotpunkt", "Red dot")),
        manufacturer: "Beispiel Optik",
        model: "RD1 Mini",
        paid_rappen: Some(39_000),
        bought: Some(date!(2023 - 05 - 06)),
        vendor: Some(SHOP),
        mounted_on: Some("P1"),
        ..ITEM
    },
    ItemSeed {
        kind: "accessory",
        subcategory: Some(("Zielfernrohr", "Rifle scope")),
        manufacturer: "Beispiel Optik",
        model: "ZF 3-15x50",
        paid_rappen: Some(129_000),
        bought: Some(date!(2022 - 09 - 03)),
        vendor: Some("Alex Muster"),
        mounted_on: Some("G1"),
        ..ITEM
    },
    ItemSeed {
        kind: "accessory",
        subcategory: Some(("Magazin", "Magazine")),
        model: "Magazin 9mm 17 Schuss",
        quantity: 3,
        paid_rappen: Some(4_500),
        bought: Some(date!(2023 - 04 - 15)),
        vendor: Some(SHOP),
        ..ITEM
    },
];

/// A purchase of one product: date, vendor, boxes, rounds per box, price per box.
type PurchaseSeed = (Date, Option<&'static str>, i32, i32, Option<i64>);

/// A product with its purchases.
struct ProductSeed {
    /// The ammunition category by its place among the seeded ones.
    category: usize,
    calibre: &'static str,
    brand: &'static str,
    name: &'static str,
    purchases: &'static [PurchaseSeed],
    /// (box number, reason, rounds, date): booked after the purchases.
    movements: &'static [(i32, MovementReason, i32, Date)],
}

const PISTOL_CARTRIDGE: usize = 0;
const RIFLE_CARTRIDGE: usize = 1;
const RIMFIRE: usize = 4;

const PRODUCTS: &[ProductSeed] = &[
    ProductSeed {
        category: PISTOL_CARTRIDGE,
        calibre: "9mm Luger",
        brand: "Muster Munition",
        name: "FMJ 124gr",
        purchases: &[
            (date!(2024 - 02 - 10), Some(SHOP), 6, 50, Some(1_425)),
            (date!(2025 - 03 - 08), Some(SHOP), 4, 50, Some(1_550)),
        ],
        movements: &[
            (1, MovementReason::Opening, -50, date!(2024 - 03 - 02)),
            (2, MovementReason::Opening, -20, date!(2024 - 04 - 13)),
        ],
    },
    ProductSeed {
        category: RIFLE_CARTRIDGE,
        calibre: ".308 Winchester",
        brand: "Beispiel Patronen",
        name: "Match 168gr",
        purchases: &[(date!(2024 - 05 - 20), Some(SHOP), 5, 20, Some(3_290))],
        movements: &[(1, MovementReason::Given, -10, date!(2024 - 08 - 17))],
    },
    ProductSeed {
        category: RIMFIRE,
        calibre: ".22 LR",
        brand: "Muster Munition",
        name: "Standard 40gr",
        purchases: &[(date!(2023 - 11 - 11), None, 3, 500, None)],
        movements: &[
            (1, MovementReason::Defective, -5, date!(2024 - 01 - 20)),
            (1, MovementReason::Opening, -150, date!(2024 - 01 - 20)),
            (1, MovementReason::Adjustment, 3, date!(2024 - 06 - 01)),
        ],
    },
    ProductSeed {
        category: RIFLE_CARTRIDGE,
        calibre: "7.5x55 Swiss",
        brand: "Beispiel Patronen",
        name: "Ordonnanz 174gr",
        purchases: &[(date!(2024 - 09 - 14), Some(CLUB), 2, 60, Some(3_000))],
        movements: &[(1, MovementReason::Lost, -3, date!(2024 - 10 - 05))],
    },
];

/// A line of a session: weapon (by model; else a foreign one), ammunition (by the product's
/// name; else foreign), shots and defective rounds.
struct LineSeed {
    weapon: Result<&'static str, &'static str>,
    ammo: Result<&'static str, &'static str>,
    shots: i32,
    defective: i32,
}

const fn line(weapon: &'static str, ammo: &'static str, shots: i32) -> LineSeed {
    LineSeed {
        weapon: Ok(weapon),
        ammo: Ok(ammo),
        shots,
        defective: 0,
    }
}

/// A session: date, place and facility (from [`PLACES`]), lines.
type SessionSeed = (Date, &'static str, &'static str, &'static [LineSeed]);

const SESSIONS: &[SessionSeed] = &[
    (
        date!(2025 - 04 - 12),
        "Schiessanlage Muster",
        "Halle 25 m",
        &[line("MP9 Sport", "FMJ 124gr", 50)],
    ),
    (
        date!(2025 - 06 - 21),
        "Schiessanlage Muster",
        "300 m",
        &[LineSeed {
            defective: 1,
            ..line("MR308 Match", "Match 168gr", 30)
        }],
    ),
    (
        date!(2025 - 08 - 09),
        "Schiessanlage Muster",
        "Halle 25 m",
        &[
            line("MP9 Sport", "FMJ 124gr", 80),
            line("MK22 Trainer", "Standard 40gr", 100),
        ],
    ),
    (
        date!(2025 - 10 - 18),
        "Schiessanlage Muster",
        "300 m",
        &[LineSeed {
            weapon: Ok("MR75 Vereinsgewehr"),
            ammo: Err("Beispiel Vereinsmunition"),
            shots: 20,
            defective: 0,
        }],
    ),
    (
        date!(2025 - 11 - 15),
        "Jagdstand Beispiel",
        "Tontaubenstand",
        &[LineSeed {
            weapon: Err("Demo Flinte vom Stand"),
            ammo: Err("Beispiel Schrot 24 g"),
            shots: 25,
            defective: 0,
        }],
    ),
    (
        date!(2026 - 03 - 07),
        "Schiessanlage Muster",
        "Halle 25 m",
        &[line("MP9 Sport", "FMJ 124gr", 60)],
    ),
];

/// The threshold set on a calibre that has none, so the overview shows a low-stock mark.
const LOW_STOCK: (&str, i32) = ("7.5x55 Swiss", 200);

/// The vendors with their kind.
const VENDORS: &[(&str, &str)] = &[(SHOP, "shop"), (CLUB, "club"), ("Alex Muster", "person")];

/// A facility with its rate per hour in Rappen.
type FacilitySeed = (&'static str, Option<i64>);

/// Places with their facilities. Invented, as everything here.
const PLACES: &[(&str, &[FacilitySeed])] = &[
    (
        "Schiessanlage Muster",
        &[("Halle 25 m", Some(1_200)), ("300 m", Some(2_000))],
    ),
    ("Jagdstand Beispiel", &[("Tontaubenstand", None)]),
];

/// Fills the inventory of `typed_user` with the demo data; `keys` seal the class A values.
pub async fn seed(pool: &PgPool, keys: &FieldKeys, typed_user: &str) -> Result<Seeded, Error> {
    let unknown = || Error::UnknownUser(typed_user.to_owned());
    let name = username::canonical(typed_user).ok_or_else(unknown)?;
    let user = db::users::id_by_username(pool, &name)
        .await?
        .ok_or_else(unknown)?;
    let inventory = sqlx::query_scalar!("SELECT id FROM inventories WHERE owner_id = $1", user)
        .fetch_optional(pool)
        .await?
        .ok_or_else(unknown)?;
    let scope = InventoryId::from_session(inventory);
    db::lists::ensure_seeded(pool, scope).await?;
    let mut tx = db::lists::locked(pool, scope).await?;
    let filled = sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM items WHERE inventory_id = $1)
               OR EXISTS (SELECT 1 FROM ammo_types WHERE inventory_id = $1)
               OR EXISTS (SELECT 1 FROM purchases WHERE inventory_id = $1)
               OR EXISTS (SELECT 1 FROM range_sessions WHERE inventory_id = $1)
               OR EXISTS (SELECT 1 FROM import_batches WHERE inventory_id = $1) AS "filled!""#,
        scope.get(),
    )
    .fetch_one(&mut *tx)
    .await?;
    if filled {
        return Err(Error::NotEmpty(name));
    }
    let mut lists = Lists::default();
    let mut seeded = Seeded::default();
    write_items(&mut tx, scope, keys, &mut lists, &mut seeded).await?;
    write_ammo(&mut tx, scope, &mut lists, &mut seeded).await?;
    write_places(&mut tx, scope).await?;
    write_sessions(&mut tx, scope, &mut seeded).await?;
    let calibre = lists.calibre(&mut tx, scope, LOW_STOCK.0).await?;
    sqlx::query!(
        "UPDATE calibres SET low_stock_rounds = $3, version = version + 1, updated_at = now()
         WHERE id = $1 AND inventory_id = $2 AND low_stock_rounds IS NULL",
        calibre,
        scope.get(),
        LOW_STOCK.1,
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(seeded)
}

async fn write_items(
    tx: &mut PgConnection,
    scope: InventoryId,
    keys: &FieldKeys,
    lists: &mut Lists,
    seeded: &mut Seeded,
) -> Result<(), Error> {
    let mut labelled: HashMap<&str, Uuid> = HashMap::new();
    for item in ITEMS {
        let category = lists.item_category(tx, scope, item.kind).await?;
        let subcategory = match item.subcategory {
            Some(names) => Some(lists.subcategory(tx, scope, category, names).await?),
            None => None,
        };
        let manufacturer = lists.manufacturer(tx, scope, item.manufacturer).await?;
        let vendor = match item.vendor {
            Some(vendor) => Some(lists.vendor(tx, scope, vendor).await?),
            None => None,
        };
        let id = Uuid::now_v7();
        let seal = |column: sensitive::Column, value: Option<&str>| {
            value.map(|value| column.seal(keys, id, scope.get(), value))
        };
        let (status, sold_on, sold_for) = match item.sold {
            Some((on, price)) => ("disposed", Some(on), Some(price)),
            None => ("active", None, None),
        };
        sqlx::query!(
            "INSERT INTO items (id, inventory_id, category_id, subcategory_id, manufacturer_id,
                                model, label, quantity, serial_number_enc, serial_bidx,
                                ownership, lender_enc, list_price_rappen, paid_price_rappen,
                                purchase_date, vendor_id, round_count_start, history_unknown,
                                status, disposal_kind, disposal_date, disposal_price_rappen)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17,
                     $18, $19, CASE WHEN $20::date IS NULL THEN NULL ELSE 'sold' END, $20, $21)",
            id,
            scope.get(),
            category,
            subcategory,
            manufacturer,
            item.model,
            item.label,
            item.quantity,
            seal(sensitive::SERIAL_NUMBER, item.serial),
            item.serial
                .and_then(|serial| keys.serial_index(serial))
                .map(|hash| hash.to_vec()),
            if item.borrowed_from.is_some() {
                "borrowed"
            } else {
                "own"
            },
            seal(sensitive::LENDER, item.borrowed_from),
            item.list_rappen,
            item.paid_rappen,
            item.bought,
            vendor,
            item.round_count_start,
            item.history_unknown,
            status,
            sold_on,
            sold_for,
        )
        .execute(&mut *tx)
        .await?;
        if let Some(calibre) = item.calibre {
            let calibre = lists.calibre(tx, scope, calibre).await?;
            sqlx::query!(
                "INSERT INTO item_calibres (inventory_id, item_id, calibre_id, is_primary)
                 VALUES ($1, $2, $3, true)",
                scope.get(),
                id,
                calibre,
            )
            .execute(&mut *tx)
            .await?;
        }
        if let Some(host) = item.mounted_on {
            let host = *labelled
                .get(host)
                .ok_or_else(|| Error::Data(format!("no weapon {host}")))?;
            let on = item.bought.unwrap_or(date!(2024 - 01 - 01));
            db::mounts::insert(&mut *tx, scope, id, host, on, None).await?;
        }
        if let Some(label) = item.label {
            labelled.insert(label, id);
        }
        seeded.items += 1;
    }
    Ok(())
}

async fn write_ammo(
    tx: &mut PgConnection,
    scope: InventoryId,
    lists: &mut Lists,
    seeded: &mut Seeded,
) -> Result<(), Error> {
    let mut purchases: HashMap<(Date, Option<&str>), Uuid> = HashMap::new();
    for product in PRODUCTS {
        let category = lists.ammo_category(tx, scope, product.category).await?;
        let calibre = lists.calibre(tx, scope, product.calibre).await?;
        let brand = lists.manufacturer(tx, scope, product.brand).await?;
        let (_, last_vendor, _, last_rounds, last_price) = *product
            .purchases
            .last()
            .ok_or_else(|| Error::Data("a product without a purchase".into()))?;
        let default_vendor = match last_vendor {
            Some(vendor) => Some(lists.vendor(tx, scope, vendor).await?),
            None => None,
        };
        let type_id = sqlx::query_scalar!(
            "INSERT INTO ammo_types (inventory_id, category_id, calibre_id, manufacturer_id,
                                     name, name_key, default_rounds, default_price_rappen,
                                     default_vendor_id, reusable)
             SELECT $1, $2, $3, $4, $5, $6, $7, $8, $9, c.reusable
             FROM categories c WHERE c.id = $2 AND c.inventory_id = $1
             RETURNING id",
            scope.get(),
            category,
            calibre,
            brand,
            product.name,
            name_key(product.name),
            last_rounds,
            last_price,
            default_vendor,
        )
        .fetch_one(&mut *tx)
        .await?;
        seeded.products += 1;
        let mut numbers: HashMap<i32, Uuid> = HashMap::new();
        let mut next = 1;
        for &(date, vendor, count, rounds, price) in product.purchases {
            let purchase = if let Some(id) = purchases.get(&(date, vendor)) {
                *id
            } else {
                let vendor_id = match vendor {
                    Some(vendor) => Some(lists.vendor(tx, scope, vendor).await?),
                    None => None,
                };
                let id = sqlx::query_scalar!(
                    "INSERT INTO purchases (inventory_id, date, vendor_id)
                     VALUES ($1, $2, $3) RETURNING id",
                    scope.get(),
                    date,
                    vendor_id,
                )
                .fetch_one(&mut *tx)
                .await?;
                purchases.insert((date, vendor), id);
                id
            };
            for _ in 0..count {
                let box_id = sqlx::query_scalar!(
                    "INSERT INTO ammo_boxes (inventory_id, ammo_type_id, box_no, purchase_id,
                                             rounds_initial, rounds_remaining, price_rappen)
                     VALUES ($1, $2, $3, $4, $5, $5, $6) RETURNING id",
                    scope.get(),
                    type_id,
                    next,
                    purchase,
                    rounds,
                    price,
                )
                .fetch_one(&mut *tx)
                .await?;
                numbers.insert(next, box_id);
                next += 1;
                seeded.boxes += 1;
            }
        }
        for &(number, reason, rounds, date) in product.movements {
            let box_id = *numbers
                .get(&number)
                .ok_or_else(|| Error::Data(format!("no box #{number}")))?;
            let booking = Booking {
                box_id,
                reason,
                rounds,
                date,
                note: None,
                import_batch_id: None,
                session_line_id: None,
            };
            db::ammo::book(tx, scope, &booking).await?;
            seeded.movements += 1;
        }
    }
    Ok(())
}

/// The places; a name that is there already is used again.
async fn write_places(tx: &mut PgConnection, scope: InventoryId) -> Result<(), Error> {
    for (place, facilities) in PLACES {
        let place_id = sqlx::query_scalar!(
            "INSERT INTO places (inventory_id, name, name_key) VALUES ($1, $2, $3)
             ON CONFLICT (inventory_id, name_key) DO UPDATE SET name_key = EXCLUDED.name_key
             RETURNING id",
            scope.get(),
            place,
            name_key(place),
        )
        .fetch_one(&mut *tx)
        .await?;
        for (name, rate) in *facilities {
            sqlx::query!(
                "INSERT INTO facilities (inventory_id, place_id, name, name_key, rate_rappen)
                 VALUES ($1, $2, $3, $4, $5) ON CONFLICT (place_id, name_key) DO NOTHING",
                scope.get(),
                place_id,
                name,
                name_key(name),
                *rate,
            )
            .execute(&mut *tx)
            .await?;
        }
    }
    Ok(())
}

/// The sessions, saved like those of the form: their rounds leave the boxes.
async fn write_sessions(
    tx: &mut PgConnection,
    scope: InventoryId,
    seeded: &mut Seeded,
) -> Result<(), Error> {
    for &(date, place, facility, lines) in SESSIONS {
        let facility_id = sqlx::query_scalar!(
            "SELECT f.id FROM facilities f JOIN places p ON p.id = f.place_id
             WHERE f.inventory_id = $1 AND p.name_key = $2 AND f.name_key = $3",
            scope.get(),
            name_key(place),
            name_key(facility),
        )
        .fetch_one(&mut *tx)
        .await?;
        let mut inputs = Vec::with_capacity(lines.len());
        for seed in lines {
            let item_id = match seed.weapon {
                Ok(model) => Some(
                    sqlx::query_scalar!(
                        "SELECT id FROM items WHERE inventory_id = $1 AND model = $2",
                        scope.get(),
                        model,
                    )
                    .fetch_one(&mut *tx)
                    .await?,
                ),
                Err(_) => None,
            };
            let ammo_type_id = match seed.ammo {
                Ok(name) => Some(
                    sqlx::query_scalar!(
                        "SELECT id FROM ammo_types WHERE inventory_id = $1 AND name = $2",
                        scope.get(),
                        name,
                    )
                    .fetch_one(&mut *tx)
                    .await?,
                ),
                Err(_) => None,
            };
            inputs.push(LineInput {
                id: None,
                item_id,
                foreign_weapon: seed.weapon.err().map(str::to_owned),
                participant_id: None,
                ammo_type_id,
                foreign_ammo: seed.ammo.err().map(str::to_owned),
                foreign_calibre_id: None,
                foreign_price_rappen: None,
                shots: seed.shots,
                defective: seed.defective,
                defect_cause: (seed.defective > 0).then(|| "Zündversager".to_owned()),
                consumed: None,
                approximate: false,
                boxes: None,
                note: None,
            });
        }
        let input = SessionInput {
            client_id: None,
            event_id: None,
            date: Some(date),
            place_id: None,
            facility_id: Some(facility_id),
            note: None,
            lines: inputs,
            version: None,
        };
        range_sessions::add(tx, scope, input)
            .await
            .map_err(|error| Error::Data(format!("session of {date}: {error:?}")))?;
        seeded.sessions += 1;
    }
    Ok(())
}

/// The list entries the seed uses, found by their key or created.
#[derive(Default)]
struct Lists {
    found: HashMap<(&'static str, String), Uuid>,
}

impl Lists {
    fn known(&self, list: &'static str, key: &str) -> Option<Uuid> {
        self.found.get(&(list, key.to_owned())).copied()
    }

    fn remember(&mut self, list: &'static str, key: String, id: Uuid) -> Uuid {
        self.found.insert((list, key), id);
        id
    }

    /// The first category of items of this kind (seeded with the lists).
    async fn item_category(
        &mut self,
        tx: &mut PgConnection,
        scope: InventoryId,
        kind: &'static str,
    ) -> Result<Uuid, Error> {
        if let Some(id) = self.known("item_category", kind) {
            return Ok(id);
        }
        let id = sqlx::query_scalar!(
            "SELECT id FROM categories WHERE inventory_id = $1 AND scope = 'item' AND kind = $2
             ORDER BY hidden, sort, id LIMIT 1",
            scope.get(),
            kind,
        )
        .fetch_optional(&mut *tx)
        .await?;
        let id = if let Some(id) = id {
            id
        } else {
            let seed = seeds::ITEM_CATEGORIES
                .iter()
                .find(|c| c.kind == kind)
                .ok_or_else(|| Error::Data(format!("no kind {kind}")))?;
            sqlx::query_scalar!(
                "INSERT INTO categories (inventory_id, scope, name, name_key, kind, sort)
                 VALUES ($1, 'item', $2, $3, $4, 100) RETURNING id",
                scope.get(),
                seed.name.0,
                name_key(seed.name.0),
                kind,
            )
            .fetch_one(&mut *tx)
            .await?
        };
        Ok(self.remember("item_category", kind.to_owned(), id))
    }

    /// The ammunition category seeded at `place`, by its German or English name.
    async fn ammo_category(
        &mut self,
        tx: &mut PgConnection,
        scope: InventoryId,
        place: usize,
    ) -> Result<Uuid, Error> {
        let seed = seeds::AMMO_CATEGORIES
            .get(place)
            .ok_or_else(|| Error::Data(format!("no ammunition category {place}")))?;
        let key = name_key(seed.name.0);
        if let Some(id) = self.known("ammo_category", &key) {
            return Ok(id);
        }
        let id = sqlx::query_scalar!(
            "SELECT id FROM categories
             WHERE inventory_id = $1 AND scope = 'ammo' AND name_key IN ($2, $3)
             ORDER BY id LIMIT 1",
            scope.get(),
            key,
            name_key(seed.name.1),
        )
        .fetch_optional(&mut *tx)
        .await?;
        let id = if let Some(id) = id {
            id
        } else {
            sqlx::query_scalar!(
                "INSERT INTO categories (inventory_id, scope, name, name_key, reusable, sort)
                 VALUES ($1, 'ammo', $2, $3, $4, 100) RETURNING id",
                scope.get(),
                seed.name.0,
                key,
                seed.reusable,
            )
            .fetch_one(&mut *tx)
            .await?
        };
        Ok(self.remember("ammo_category", key, id))
    }

    /// The subcategory of `category` by its German or English name.
    async fn subcategory(
        &mut self,
        tx: &mut PgConnection,
        scope: InventoryId,
        category: Uuid,
        names: (&'static str, &'static str),
    ) -> Result<Uuid, Error> {
        let key = format!("{category}:{}", name_key(names.0));
        if let Some(id) = self.known("subcategory", &key) {
            return Ok(id);
        }
        let id = sqlx::query_scalar!(
            "SELECT id FROM subcategories
             WHERE inventory_id = $1 AND category_id = $2 AND name_key IN ($3, $4)
             ORDER BY id LIMIT 1",
            scope.get(),
            category,
            name_key(names.0),
            name_key(names.1),
        )
        .fetch_optional(&mut *tx)
        .await?;
        let id = if let Some(id) = id {
            id
        } else {
            sqlx::query_scalar!(
                "INSERT INTO subcategories (inventory_id, category_id, name, name_key, sort)
                 VALUES ($1, $2, $3, $4, 100) RETURNING id",
                scope.get(),
                category,
                names.0,
                name_key(names.0),
            )
            .fetch_one(&mut *tx)
            .await?
        };
        Ok(self.remember("subcategory", key, id))
    }

    /// The calibre of that name or alias.
    async fn calibre(
        &mut self,
        tx: &mut PgConnection,
        scope: InventoryId,
        name: &'static str,
    ) -> Result<Uuid, Error> {
        let key = name_key(name);
        if let Some(id) = self.known("calibre", &key) {
            return Ok(id);
        }
        let id = sqlx::query_scalar!(
            r#"SELECT id AS "id!" FROM calibres WHERE inventory_id = $1 AND name_key = $2
               UNION ALL
               SELECT calibre_id FROM calibre_aliases WHERE inventory_id = $1 AND alias_key = $2
               LIMIT 1"#,
            scope.get(),
            key,
        )
        .fetch_optional(&mut *tx)
        .await?;
        let id = if let Some(id) = id {
            id
        } else {
            sqlx::query_scalar!(
                "INSERT INTO calibres (inventory_id, name, name_key) VALUES ($1, $2, $3)
                 RETURNING id",
                scope.get(),
                name,
                key,
            )
            .fetch_one(&mut *tx)
            .await?
        };
        Ok(self.remember("calibre", key, id))
    }

    async fn manufacturer(
        &mut self,
        tx: &mut PgConnection,
        scope: InventoryId,
        name: &'static str,
    ) -> Result<Uuid, Error> {
        let key = name_key(name);
        if let Some(id) = self.known("manufacturer", &key) {
            return Ok(id);
        }
        let id = sqlx::query_scalar!(
            "INSERT INTO manufacturers (inventory_id, name, name_key) VALUES ($1, $2, $3)
             ON CONFLICT (inventory_id, name_key) DO UPDATE SET name_key = EXCLUDED.name_key
             RETURNING id",
            scope.get(),
            name,
            key,
        )
        .fetch_one(&mut *tx)
        .await?;
        Ok(self.remember("manufacturer", key, id))
    }

    async fn vendor(
        &mut self,
        tx: &mut PgConnection,
        scope: InventoryId,
        name: &'static str,
    ) -> Result<Uuid, Error> {
        let key = name_key(name);
        if let Some(id) = self.known("vendor", &key) {
            return Ok(id);
        }
        let kind = VENDORS
            .iter()
            .find(|(vendor, _)| *vendor == name)
            .map_or("other", |(_, kind)| *kind);
        let id = sqlx::query_scalar!(
            "INSERT INTO vendors (inventory_id, name, name_key, kind) VALUES ($1, $2, $3, $4)
             ON CONFLICT (inventory_id, name_key) DO UPDATE SET name_key = EXCLUDED.name_key
             RETURNING id",
            scope.get(),
            name,
            key,
            kind,
        )
        .fetch_one(&mut *tx)
        .await?;
        Ok(self.remember("vendor", key, id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_serial_number_is_a_demo_one_and_every_label_unique() {
        let mut labels = std::collections::HashSet::new();
        for item in ITEMS {
            if let Some(serial) = item.serial {
                assert!(serial.starts_with(SERIAL_PREFIX), "{serial}");
            }
            if let Some(label) = item.label {
                assert!(labels.insert(label.to_lowercase()), "{label}");
            }
            assert!(item.borrowed_from.is_none() || item.paid_rappen.is_none());
        }
    }

    #[test]
    fn the_sessions_name_seeded_weapons_products_and_places() {
        for &(_, place, facility, lines) in SESSIONS {
            assert!(PLACES.iter().any(|(name, facilities)| *name == place
                && facilities.iter().any(|(f, _)| *f == facility)));
            for seed in lines {
                if let Ok(model) = seed.weapon {
                    assert!(ITEMS.iter().any(|i| i.model == model), "{model}");
                }
                if let Ok(name) = seed.ammo {
                    assert!(PRODUCTS.iter().any(|p| p.name == name), "{name}");
                }
            }
        }
    }

    #[test]
    fn the_products_name_seeded_calibres_and_categories() {
        for product in PRODUCTS {
            assert!(product.category < seeds::AMMO_CATEGORIES.len());
            assert!(seeds::CALIBRES.iter().any(|c| c.name == product.calibre));
        }
        for item in ITEMS {
            if let Some(calibre) = item.calibre {
                assert!(seeds::CALIBRES.iter().any(|c| c.name == calibre));
            }
        }
    }
}
