//! Export (M1.10): CSV and XLSX of the items, boxes and movements and the JSON of everything
//! match the database; the class A values are in a file only when asked for; text that starts
//! like a formula is inert; every route needs the step-up, writes an audit entry without values
//! and answers `no-store`; another inventory never appears; a closed data key refuses an export
//! with the sensitive fields.

use std::io::Cursor;

use axum::{
    Router,
    http::{Method, StatusCode, header},
};
use calamine::{Data, Reader, Xlsx};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{
    common::{
        CapturedLog, PASSWORD, Reply, SignedIn, TwoUsers, auth_app_with, login, request, two_users,
    },
    items::{Lists, call, create, id, list_entry},
};

/// Another key file than the tests' `DATA_KEY`: the data key does not open.
const OTHER_DATA_KEY: &str = "a2FsaWJyaS1URVNULWFub3RoZXIta2V5LWZpbGUtMSE=";

/// Made-up class A values.
const SERIAL: &str = "DEMO-EXP-0815";
const NOTES: &str = "DEMO export note";
const LENDER: &str = "DEMO Lending Club";
const BUYER: &str = "DEMO Export Buyer";
const REMARK: &str = "DEMO export remark";
const SECRETS: [&str; 5] = [SERIAL, NOTES, LENDER, BUYER, REMARK];

const ROUTES: [(&str, &str); 5] = [
    ("items", r#"{"format":"csv","sensitive":true}"#),
    ("ammo-boxes", r#"{"format":"xlsx"}"#),
    ("movements", r#"{"format":"csv"}"#),
    ("range-sessions", r#"{"format":"csv","sensitive":true}"#),
    ("all", r#"{"sensitive":true}"#),
];

pub(crate) async fn export(app: &Router, user: &SignedIn, route: &str, body: Value) -> Reply {
    request(Method::POST, &format!("/api/v1/export/{route}"))
        .token(&user.token)
        .json(&body)
        .send(app)
        .await
}

pub(crate) async fn file(app: &Router, user: &SignedIn, route: &str, body: Value) -> Reply {
    let reply = export(app, user, route, body).await;
    reply.assert(StatusCode::OK);
    reply
}

pub(crate) fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

/// The rows of a CSV export (`;`, quoted fields, CRLF, a byte order mark first).
pub(crate) fn csv(reply: &Reply) -> Vec<Vec<String>> {
    let text = std::str::from_utf8(&reply.body).unwrap();
    let text = text.strip_prefix('\u{feff}').expect("a byte order mark");
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (quoted, c) {
            (true, '"') if chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            (true, '"') => quoted = false,
            (false, '"') => quoted = true,
            (false, ';') => row.push(std::mem::take(&mut field)),
            (false, '\r') => {
                assert_eq!(chars.next(), Some('\n'), "CRLF");
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            (_, c) => field.push(c),
        }
    }
    assert!(field.is_empty() && row.is_empty(), "the last line ends");
    rows
}

/// A decimal of the CSV as a spreadsheet shows a number: without trailing zeros.
fn as_number(text: &str) -> String {
    if text.contains('.') && text.parse::<f64>().is_ok() {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        text.to_owned()
    }
}

/// The only sheet of an XLSX export, its name, and the sheet's formulas (there must be none).
pub(crate) fn xlsx(reply: &Reply) -> (String, Vec<Vec<Data>>, usize) {
    let mut book = Xlsx::new(Cursor::new(reply.body.clone())).expect("an XLSX file");
    let names = book.sheet_names();
    assert_eq!(names.len(), 1);
    let name = names[0].clone();
    let range = book.worksheet_range(&name).unwrap();
    let formulas = book.worksheet_formula(&name).unwrap();
    let formula_count = formulas
        .used_cells()
        .filter(|(_, _, f)| !f.is_empty())
        .count();
    let rows = range.rows().map(<[Data]>::to_vec).collect();
    (name, rows, formula_count)
}

/// An XLSX cell as the CSV writes it (a formula start with its `'`).
fn as_csv_text(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::String(text) if text.starts_with(['=', '+', '-', '@', '\t', '\r']) => {
            format!("'{text}")
        }
        Data::String(text) => text.clone(),
        Data::Float(number) => format!("{number}"),
        Data::Int(number) => number.to_string(),
        Data::DateTime(date) => date
            .as_datetime()
            .unwrap()
            .date()
            .format("%Y-%m-%d")
            .to_string(),
        other => panic!("unexpected cell {other:?}"),
    }
}

/// The same table, read from the CSV and from the XLSX export.
pub(crate) fn assert_same_table(csv_rows: &[Vec<String>], xlsx_rows: &[Vec<Data>]) {
    assert_eq!(csv_rows.len(), xlsx_rows.len());
    for (csv_row, xlsx_row) in csv_rows.iter().zip(xlsx_rows) {
        let from_csv: Vec<String> = csv_row.iter().map(|t| as_number(t)).collect();
        let mut from_xlsx: Vec<String> = xlsx_row.iter().map(as_csv_text).collect();
        from_xlsx.resize(from_csv.len(), String::new());
        assert_eq!(from_csv, from_xlsx);
    }
}

/// The value of column `header` in each data row.
pub(crate) fn column(rows: &[Vec<String>], header: &str) -> Vec<String> {
    let index = rows[0]
        .iter()
        .position(|h| h == header)
        .unwrap_or_else(|| panic!("column {header}"));
    rows[1..].iter().map(|row| row[index].clone()).collect()
}

/// The row whose column `header` is `value`, by header.
fn row_where<'a>(
    rows: &'a [Vec<String>],
    header: &str,
    value: &str,
) -> impl Fn(&str) -> String + 'a {
    let index = rows[0].iter().position(|h| h == header).unwrap();
    let row = rows
        .iter()
        .find(|row| row[index] == value)
        .unwrap_or_else(|| panic!("{header} = {value}"))
        .clone();
    move |column: &str| {
        let at = rows[0]
            .iter()
            .position(|h| h == column)
            .unwrap_or_else(|| panic!("column {column}"));
        row[at].clone()
    }
}

struct Inventory {
    weapon: String,
}

/// Alice's made-up inventory: a weapon with all class A values but the buyer, an accessory on
/// it, a borrowed item, a disposed one with buyer and remark, one in the trash; a product with
/// three boxes, bookings, one box in the trash.
async fn fill(app: &Router, user: &SignedIn) -> Inventory {
    let lists = Lists::of(app, user).await;
    let maker = list_entry(app, user, "manufacturers", json!({ "name": "Demo Arms" })).await;
    let vendor = list_entry(
        app,
        user,
        "vendors",
        json!({ "name": "Demo Shop", "kind": "shop" }),
    )
    .await;
    let weapon = create(
        app,
        user,
        json!({
            "category_id": lists.firearm(),
            "subcategory_id": lists.id("subcategories", "Pistole"),
            "manufacturer_id": maker,
            "model": "Demo P1",
            "label": "W-001",
            "calibre_ids": [lists.id("calibres", "9mm Luger")],
            "serial_number": SERIAL,
            "notes": NOTES,
            "list_price_rappen": 89_900,
            "paid_price_rappen": 85_050,
            "purchase_date": "2026-03-01",
            "vendor_id": vendor,
            "condition": "new",
            "round_count_start": 120,
            "history_unknown": true,
        }),
    )
    .await;
    let weapon = id(&weapon);
    let scope = create(
        app,
        user,
        json!({ "category_id": lists.id("categories", "Zubehör"), "model": "Demo Rotpunkt" }),
    )
    .await;
    call(
        app,
        user,
        Method::PUT,
        &format!("/{}/mount", id(&scope)),
        json!({ "host_id": weapon, "on": "2026-04-02" }),
    )
    .await
    .assert(StatusCode::OK);
    create(
        app,
        user,
        json!({
            "category_id": lists.firearm(),
            "model": "Demo Leihgewehr",
            "ownership": "borrowed",
            "lender": LENDER,
        }),
    )
    .await;
    let sold = create(
        app,
        user,
        json!({ "category_id": lists.id("categories", "Messer"), "model": "Demo Messer" }),
    )
    .await;
    call(
        app,
        user,
        Method::PUT,
        &format!("/{}/disposal", id(&sold)),
        json!({
            "kind": "sold", "date": "2026-05-03", "price_rappen": 4000,
            "buyer": BUYER, "note": REMARK, "version": sold["version"],
        }),
    )
    .await
    .assert(StatusCode::OK);
    let trashed = create(
        app,
        user,
        json!({ "category_id": lists.firearm(), "model": "Demo Papierkorb" }),
    )
    .await;
    call(
        app,
        user,
        Method::DELETE,
        &format!("/{}", id(&trashed)),
        Value::Null,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    let place = list_entry(app, user, "places", json!({ "name": "Demo Anlage" })).await;
    let hall = json!({ "place_id": place, "name": "25 m", "rate_rappen": 1_250 });
    list_entry(app, user, "facilities", hall).await;
    fill_ammo(app, user, &lists, &vendor).await;
    Inventory { weapon }
}

/// A product with three boxes of 50 at 25.00, bookings on two of them, the third in the trash.
async fn fill_ammo(app: &Router, user: &SignedIn, lists: &Lists, vendor: &str) {
    let brand = list_entry(
        app,
        user,
        "manufacturers",
        json!({ "name": "Demo Munition" }),
    )
    .await;
    let product = request(Method::POST, "/api/v1/ammo/types")
        .token(&user.token)
        .json(&json!({
            "category_id": lists.id("categories", "Pistolenpatrone"),
            "calibre_id": lists.id("calibres", "9mm Luger"),
            "manufacturer_id": brand,
            "name": "Demo FMJ 124 gr",
            "bullet_weight_tenths_gr": 1240,
        }))
        .send(app)
        .await;
    product.assert(StatusCode::CREATED);
    let purchase = request(Method::POST, "/api/v1/ammo/purchases")
        .token(&user.token)
        .json(&json!({
            "date": "2026-06-01",
            "vendor_id": vendor,
            "lines": [{
                "ammo_type_id": id(&product.json), "boxes": 3, "rounds_per_box": 50,
                "price": { "per_box": 2500 }, "note": "+cmd note",
            }],
        }))
        .send(app)
        .await;
    purchase.assert(StatusCode::CREATED);
    let boxes: Vec<String> = purchase.json["boxes"]
        .as_array()
        .unwrap()
        .iter()
        .map(id)
        .collect();
    for (box_id, body) in [
        (
            &boxes[0],
            json!({ "reason": "lost", "rounds": -10, "date": "2026-06-10", "note": "=1+2" }),
        ),
        (
            &boxes[0],
            json!({ "reason": "adjustment", "rounds": 2, "date": "2026-06-11" }),
        ),
        (
            &boxes[2],
            json!({ "reason": "defective", "rounds": -1, "date": "2026-06-12" }),
        ),
    ] {
        request(
            Method::POST,
            &format!("/api/v1/ammo/boxes/{box_id}/movements"),
        )
        .token(&user.token)
        .json(&body)
        .send(app)
        .await
        .assert(StatusCode::CREATED);
    }
    request(Method::DELETE, &format!("/api/v1/ammo/boxes/{}", boxes[2]))
        .token(&user.token)
        .send(app)
        .await
        .assert(StatusCode::NO_CONTENT);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_items_table_matches_the_database_with_sensitive_fields_only_when_asked(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool).await;
    fill(&app, &alice).await;
    let log = CapturedLog::start();

    let plain = file(&app, &alice, "items", json!({ "format": "csv" })).await;
    for secret in SECRETS {
        assert!(!contains(&plain.body, secret), "{secret} without asking");
    }
    let rows = csv(&plain);
    assert_eq!(
        rows[0],
        [
            "Art",
            "Unterklasse",
            "Hersteller",
            "Modell",
            "Kaliber",
            "Beschreibung/Bemerkung",
            "Eigenes Kürzel",
            "Anzahl",
            "Besitz",
            "Zustand",
            "Katalogpreis",
            "Bezahlter Preis",
            "Kaufdatum",
            "Kaufort",
            "Link",
            "Artikelnummer",
            "Schuss vor der Erfassung",
            "Vorgeschichte unbekannt",
            "Material bereitstellen / Reinigung",
            "Zugeordnet zu",
            "Zugeordnet seit",
            "Status",
            "Veräussert (wie)",
            "Veräussert am",
            "Verkaufspreis",
        ]
    );
    // Every item not in the trash, disposed ones included, by manufacturer and model.
    assert_eq!(
        column(&rows, "Modell"),
        ["Demo Leihgewehr", "Demo Messer", "Demo Rotpunkt", "Demo P1"]
    );
    let weapon = row_where(&rows, "Modell", "Demo P1");
    assert_eq!(weapon("Art"), "Schusswaffe");
    assert_eq!(weapon("Unterklasse"), "Pistole");
    assert_eq!(weapon("Hersteller"), "Demo Arms");
    assert_eq!(weapon("Kaliber"), "9mm Luger");
    assert_eq!(weapon("Katalogpreis"), "899.00");
    assert_eq!(weapon("Bezahlter Preis"), "850.50");
    assert_eq!(weapon("Kaufdatum"), "2026-03-01");
    assert_eq!(weapon("Kaufort"), "Demo Shop");
    assert_eq!(weapon("Zustand"), "Neu");
    assert_eq!(weapon("Schuss vor der Erfassung"), "120");
    assert_eq!(weapon("Vorgeschichte unbekannt"), "ja");
    assert_eq!(weapon("Besitz"), "Eigen");
    assert_eq!(weapon("Status"), "Aktiv");
    let accessory = row_where(&rows, "Modell", "Demo Rotpunkt");
    assert_eq!(accessory("Zugeordnet zu"), "Demo Arms Demo P1 (W-001)");
    assert_eq!(accessory("Zugeordnet seit"), "2026-04-02");
    let sold = row_where(&rows, "Modell", "Demo Messer");
    assert_eq!(sold("Status"), "Veräussert");
    assert_eq!(sold("Veräussert (wie)"), "Verkauft");
    assert_eq!(sold("Veräussert am"), "2026-05-03");
    assert_eq!(sold("Verkaufspreis"), "40.00");
    assert_eq!(
        row_where(&rows, "Modell", "Demo Leihgewehr")("Besitz"),
        "Leihwaffe"
    );

    let full = file(
        &app,
        &alice,
        "items",
        json!({ "format": "csv", "sensitive": true }),
    )
    .await;
    let rows = csv(&full);
    let weapon = row_where(&rows, "Modell", "Demo P1");
    assert_eq!(weapon("Seriennummer"), SERIAL);
    assert_eq!(weapon("Private Notizen"), NOTES);
    assert_eq!(weapon("Verleiher"), "");
    assert_eq!(
        row_where(&rows, "Modell", "Demo Leihgewehr")("Verleiher"),
        LENDER
    );
    let sold = row_where(&rows, "Modell", "Demo Messer");
    assert_eq!(sold("Käufer"), BUYER);
    assert_eq!(sold("Bemerkung zur Veräusserung"), REMARK);

    // The XLSX holds the same table, as numbers and dates where they are ones.
    let book = file(
        &app,
        &alice,
        "items",
        json!({ "format": "xlsx", "sensitive": true }),
    )
    .await;
    assert!(
        contains(
            book.headers[header::CONTENT_TYPE].as_bytes(),
            "spreadsheetml.sheet"
        ),
        "XLSX type"
    );
    let (sheet, cells, formulas) = xlsx(&book);
    assert_eq!(sheet, "Inventar");
    assert_eq!(formulas, 0);
    assert_same_table(&rows, &cells);

    // Nothing of a value reached the log.
    let text = log.text();
    for secret in SECRETS {
        assert!(!text.contains(secret), "{secret} in the log");
    }
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn boxes_and_movements_match_the_database(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool).await;
    fill(&app, &alice).await;

    let rows = csv(&file(&app, &alice, "ammo-boxes", json!({ "format": "csv" })).await);
    assert_eq!(
        rows[0],
        [
            "Art",
            "Kaliber",
            "Marke",
            "Beschreibung",
            "InvNr",
            "Stück",
            "Verschleiss",
            "Noch verfügbar",
            "Preis Total",
            "Preis pro Stück",
            "Kaufdatum",
            "Kaufort",
            "Art. Nr.",
            "Link",
            "Bemerkung",
            "Losnummer",
            "Geschossgewicht (gr)",
            "Geschossart",
            "Angebrochen am",
            "Leer seit",
        ]
    );
    // Box 3 is in the trash.
    assert_eq!(column(&rows, "InvNr"), ["1", "2"]);
    let first = row_where(&rows, "InvNr", "1");
    assert_eq!(first("Art"), "Pistolenpatrone");
    assert_eq!(first("Kaliber"), "9mm Luger");
    assert_eq!(first("Marke"), "Demo Munition");
    assert_eq!(first("Beschreibung"), "Demo FMJ 124 gr");
    assert_eq!(first("Stück"), "50");
    assert_eq!(first("Verschleiss"), "8");
    assert_eq!(first("Noch verfügbar"), "42");
    assert_eq!(first("Preis Total"), "25.00");
    assert_eq!(first("Preis pro Stück"), "0.500");
    assert_eq!(first("Kaufdatum"), "2026-06-01");
    assert_eq!(first("Kaufort"), "Demo Shop");
    assert_eq!(first("Bemerkung"), "'+cmd note");
    assert_eq!(first("Geschossgewicht (gr)"), "124.0");
    assert_eq!(first("Angebrochen am"), "2026-06-10");
    assert_eq!(row_where(&rows, "InvNr", "2")("Verschleiss"), "0");
    let (sheet, cells, formulas) =
        xlsx(&file(&app, &alice, "ammo-boxes", json!({ "format": "xlsx" })).await);
    assert_eq!((sheet.as_str(), formulas), ("Munition", 0));
    assert_same_table(&rows, &cells);

    let rows = csv(&file(&app, &alice, "movements", json!({ "format": "csv" })).await);
    assert_eq!(
        rows,
        [
            vec![
                "Datum",
                "Art",
                "Kaliber",
                "Marke",
                "Beschreibung",
                "InvNr",
                "Schuss",
                "Grund",
                "Bemerkung"
            ],
            vec![
                "2026-06-10",
                "Pistolenpatrone",
                "9mm Luger",
                "Demo Munition",
                "Demo FMJ 124 gr",
                "1",
                "-10",
                "Verloren",
                "'=1+2"
            ],
            vec![
                "2026-06-11",
                "Pistolenpatrone",
                "9mm Luger",
                "Demo Munition",
                "Demo FMJ 124 gr",
                "1",
                "2",
                "Korrektur (Inventur)",
                ""
            ],
        ]
    );
    let (sheet, cells, formulas) =
        xlsx(&file(&app, &alice, "movements", json!({ "format": "xlsx" })).await);
    assert_eq!((sheet.as_str(), formulas), ("Buchungen", 0));
    // The number stays a number, the text that looks like a formula stays its text.
    assert_eq!(cells[1][6], Data::Float(f64::from(-10)));
    assert_eq!(cells[1][8], Data::String("=1+2".to_owned()));
    assert_same_table(&rows, &cells);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn text_that_starts_like_a_formula_is_inert(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool).await;
    let lists = Lists::of(&app, &alice).await;
    let maker = list_entry(&app, &alice, "manufacturers", json!({ "name": "@Demo" })).await;
    for (model, description) in [
        ("=HYPERLINK(\"https://example.org\")", "+41 00 000 00 00"),
        ("-2+3", "@SUM(1)"),
    ] {
        create(
            &app,
            &alice,
            json!({
                "category_id": lists.firearm(), "manufacturer_id": maker,
                "model": model, "description": description,
            }),
        )
        .await;
    }
    let rows = csv(&file(&app, &alice, "items", json!({ "format": "csv" })).await);
    assert_eq!(
        column(&rows, "Modell"),
        ["'-2+3", "'=HYPERLINK(\"https://example.org\")"]
    );
    assert_eq!(
        column(&rows, "Beschreibung/Bemerkung"),
        ["'@SUM(1)", "'+41 00 000 00 00"]
    );
    assert_eq!(column(&rows, "Hersteller"), ["'@Demo", "'@Demo"]);

    let (_, cells, formulas) =
        xlsx(&file(&app, &alice, "items", json!({ "format": "xlsx" })).await);
    assert_eq!(formulas, 0, "no cell is a formula");
    // The value is kept as text (marked with the quote prefix).
    assert_eq!(
        cells[2][3],
        Data::String("=HYPERLINK(\"https://example.org\")".to_owned())
    );
    assert_eq!(cells[1][2], Data::String("@Demo".to_owned()));
    assert_same_table(&rows, &cells);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_json_has_every_row_and_class_a_only_when_asked(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let inventory = fill(&app, &alice).await;
    // A session with the weapon and a chosen box, and a line of foreign ammunition.
    let product =
        sqlx::query_scalar::<_, uuid::Uuid>("SELECT id FROM ammo_types WHERE inventory_id = $1")
            .bind(alice.inventory)
            .fetch_one(&pool)
            .await
            .unwrap();
    let chosen = sqlx::query_scalar::<_, uuid::Uuid>(
        "SELECT id FROM ammo_boxes WHERE inventory_id = $1 AND deleted_at IS NULL
         ORDER BY box_no DESC LIMIT 1",
    )
    .bind(alice.inventory)
    .fetch_one(&pool)
    .await
    .unwrap();
    request(Method::POST, "/api/v1/range-sessions")
        .token(&alice.token)
        .json(
            &json!({ "date": "2026-07-01", "note": "Demo Schiessen", "lines": [
            { "item_id": inventory.weapon, "ammo_type_id": product, "shots": 4,
              "boxes": [{ "box_id": chosen, "rounds": 4 }] },
            { "foreign_weapon": "Demo Fremdwaffe", "foreign_ammo": "Demo Fremd", "shots": 2,
              "defective": 1, "defect_cause": "Demo Versager" },
        ] }),
        )
        .send(&app)
        .await
        .assert(StatusCode::CREATED);

    let events = fill_events(&app, &alice, &inventory.weapon, &product.to_string()).await;

    let plain = file(&app, &alice, "all", json!({})).await;
    assert_eq!(plain.headers[header::CONTENT_TYPE], "application/json");
    for secret in SECRETS {
        assert!(!contains(&plain.body, secret), "{secret} without asking");
    }
    let doc = &plain.json;
    assert_eq!(doc["format"], "kalibri-export");
    assert_eq!(doc["version"], 1);
    assert_eq!(doc["sensitive_fields"], false);
    let count = |table: &str| doc[table].as_array().unwrap().len();
    let rows = |sql: &'static str| {
        let pool = pool.clone();
        async move {
            let n: i64 = sqlx::query_scalar(sql)
                .bind(alice.inventory)
                .fetch_one(&pool)
                .await
                .unwrap();
            usize::try_from(n).unwrap()
        }
    };
    // Every row of the inventory, the trash included.
    for (table, sql) in [
        (
            "items",
            "SELECT count(*) FROM items WHERE inventory_id = $1",
        ),
        (
            "mounts",
            "SELECT count(*) FROM mounts WHERE inventory_id = $1",
        ),
        (
            "ammo_types",
            "SELECT count(*) FROM ammo_types WHERE inventory_id = $1",
        ),
        (
            "purchases",
            "SELECT count(*) FROM purchases WHERE inventory_id = $1",
        ),
        (
            "ammo_boxes",
            "SELECT count(*) FROM ammo_boxes WHERE inventory_id = $1",
        ),
        (
            "movements",
            "SELECT count(*) FROM ammo_movements WHERE inventory_id = $1",
        ),
        (
            "range_sessions",
            "SELECT count(*) FROM range_sessions WHERE inventory_id = $1",
        ),
        (
            "session_lines",
            "SELECT count(*) FROM session_lines WHERE inventory_id = $1",
        ),
        (
            "events",
            "SELECT count(*) FROM events WHERE inventory_id = $1",
        ),
        (
            "event_participants",
            "SELECT count(*) FROM event_participants WHERE inventory_id = $1",
        ),
        (
            "event_prep_rates",
            "SELECT count(*) FROM event_prep_rates WHERE inventory_id = $1",
        ),
        (
            "cost_lines",
            "SELECT count(*) FROM cost_lines WHERE inventory_id = $1",
        ),
        (
            "cost_shares",
            "SELECT count(*) FROM cost_shares WHERE inventory_id = $1",
        ),
        (
            "event_box_prices",
            "SELECT count(*) FROM event_box_prices WHERE inventory_id = $1",
        ),
    ] {
        assert_eq!(count(table), rows(sql).await, "{table}");
    }
    assert_eq!(count("items"), 5);
    assert_eq!(doc["lists"]["places"][0]["name"], "Demo Anlage");
    assert_eq!(doc["lists"]["facilities"][0]["rate_rappen"], 1_250);
    assert_eq!(count("ammo_boxes"), 3);
    assert_eq!(
        doc["lists"]["categories"].as_array().unwrap().len(),
        rows("SELECT count(*) FROM categories WHERE inventory_id = $1").await
    );
    let items = doc["items"].as_array().unwrap();
    assert!(items.iter().all(|item| item.get("sensitive").is_none()));
    let weapon = items
        .iter()
        .find(|item| item["id"] == inventory.weapon.as_str())
        .unwrap();
    assert_eq!(weapon["model"], "Demo P1");
    assert_eq!(weapon["paid_price_rappen"], 85_050);
    assert_eq!(weapon["purchase_date"], "2026-03-01");
    assert_eq!(
        items
            .iter()
            .filter(|item| !item["deleted_at"].is_null())
            .count(),
        1
    );
    assert_eq!(doc["ammo_types"][0]["given_box_numbers"], json!([1, 2, 3]));
    assert_eq!(doc["range_sessions"][0]["note"], "Demo Schiessen");
    let line = &doc["session_lines"][0];
    assert_eq!(line["item_id"], inventory.weapon.as_str());
    assert_eq!(
        line["chosen_boxes"],
        json!([{ "box_id": chosen, "rounds": 4 }])
    );
    assert_eq!(doc["session_lines"][1]["foreign_weapon"], "Demo Fremdwaffe");
    assert_eq!(line["defective"], 0);
    assert!(line["defect_cause"].is_null());
    let foreign = &doc["session_lines"][1];
    assert_eq!(
        [
            &foreign["defective"],
            &foreign["defect_cause"],
            &foreign["consumed"]
        ],
        [&json!(1), &json!("Demo Versager"), &json!(3)]
    );
    let booked: Vec<&Value> = doc["movements"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["reason"] == "session")
        .collect();
    // One for the chosen box, one for the event's line.
    assert_eq!(booked.len(), 2);
    assert_eq!(booked[0]["session_line_id"], line["id"]);
    assert_eq!(booked[0]["rounds"], -4);
    assert_eq!(doc["ammo_types"][0]["bullet_weight_tenths_gr"], 1240);
    assert_events_exported(doc, &events);
    // The sessions table names the event and who shot each line.
    let rows = csv(&file(&app, &alice, "range-sessions", json!({ "format": "csv" })).await);
    assert_eq!(
        column(&rows, "Anlass"),
        ["", "", "Demo Anlass", "Demo Anlass"]
    );
    assert_eq!(column(&rows, "Teilnehmer"), ["", "", "Ich", "Alex"]);

    let full = file(&app, &alice, "all", json!({ "sensitive": true })).await;
    assert_eq!(full.json["sensitive_fields"], true);
    let weapon = full.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == inventory.weapon.as_str())
        .unwrap()
        .clone();
    assert_eq!(
        weapon["sensitive"],
        json!({
            "serial_number": SERIAL, "notes": NOTES, "lender": null,
            "disposal_buyer": null, "disposal_note": null, "unreadable": [],
        })
    );
    for secret in SECRETS {
        assert!(contains(&full.body, secret), "{secret} when asked");
    }
}

/// The events of the JSON as [`fill_events`] made them.
fn assert_events_exported(doc: &Value, events: &Events) {
    let by_id = |table: &str, id: &str| {
        doc[table]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == id)
            .unwrap_or_else(|| panic!("{table} {id}"))
            .clone()
    };
    let final_event = by_id("events", &events.final_event);
    assert_eq!(final_event["name"], "Demo Anlass");
    assert_eq!(final_event["status"], "final");
    assert!(final_event["finalised_at"].is_string());
    assert_eq!(final_event["snapshot"], events.settlement);
    let trashed = by_id("events", &events.trashed);
    assert_eq!(trashed["status"], "draft");
    assert!(trashed["snapshot"].is_null());
    assert!(trashed["deleted_at"].is_string());
    let alex = by_id("event_participants", &events.alex);
    assert_eq!(alex["name"], "Alex");
    assert_eq!(alex["event_id"], events.final_event.as_str());
    assert_eq!(alex["paid_on"], "2026-09-20");
    assert_eq!(alex["sort"], 1);
    let session = by_id("range_sessions", &events.session);
    assert_eq!(session["event_id"], events.final_event.as_str());
    let line = doc["session_lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["foreign_ammo"] == "Demo Anlass Fremd")
        .unwrap();
    assert_eq!(line["participant_id"], events.alex.as_str());
    assert_eq!(line["foreign_price_rappen"], 900);
    assert_eq!(doc["cost_lines"][0]["description"], "Standmiete");
    assert_eq!(doc["cost_lines"][0]["quantity_milli"], 1500);
    assert_eq!(doc["cost_lines"][0]["split"], "equal");
    assert!(
        doc["cost_shares"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["participant_id"] == events.alex.as_str() && s["included"] == true)
    );
    assert_eq!(doc["event_prep_rates"][0]["rate_rappen"], 1500);
    assert_eq!(doc["event_box_prices"][0]["price_rappen"], 2000);
}

struct Events {
    final_event: String,
    trashed: String,
    alex: String,
    session: String,
    settlement: Value,
}

/// A final event with a session of two participants (one paid), a cost line, a price typed for
/// a box and a preparation amount; a second event in the trash.
async fn fill_events(app: &Router, user: &SignedIn, weapon: &str, product: &str) -> Events {
    let send = |method: Method, path: String, body: Value| async move {
        let reply = request(method, &path)
            .token(&user.token)
            .json(&body)
            .send(app)
            .await;
        assert!(
            reply.status.is_success(),
            "{path}: {}",
            String::from_utf8_lossy(&reply.body)
        );
        reply.json
    };
    let event = send(
        Method::POST,
        "/api/v1/events".to_owned(),
        json!({ "name": "Demo Anlass", "date": "2026-09-12",
                "participants": [{ "name": "Alex" }],
                "cost_lines": [{ "section": "service", "description": "Standmiete",
                                 "quantity_milli": 1500, "unit_price_rappen": 12000,
                                 "split": "equal", "included": [true, true] }] }),
    )
    .await;
    let final_event = id(&event);
    let alex = id(&event["participants"][1]);
    let session = send(
        Method::POST,
        "/api/v1/range-sessions".to_owned(),
        json!({ "event_id": final_event, "date": "2026-09-12", "lines": [
            { "item_id": weapon, "ammo_type_id": product, "shots": 6 },
            { "foreign_weapon": "Demo Fremdwaffe", "foreign_ammo": "Demo Anlass Fremd",
              "foreign_price_rappen": 900, "shots": 3, "participant_id": alex },
        ] }),
    )
    .await;
    let path = format!("/api/v1/events/{final_event}");
    let current = send(Method::GET, path.clone(), Value::Null).await;
    let box_id = current["settlement"]["boxes"][0]["box_id"].clone();
    let lines = current["cost_lines"].clone();
    let current = send(
        Method::PUT,
        path.clone(),
        json!({ "name": "Demo Anlass", "date": "2026-09-12",
                "participants": current["participants"].as_array().unwrap().iter()
                    .map(|p| json!({ "id": p["id"], "name": p["name"], "is_self": p["is_self"] }))
                    .collect::<Vec<_>>(),
                "cost_lines": [{ "id": lines[0]["id"], "section": "service",
                                 "description": "Standmiete", "quantity_milli": 1500,
                                 "unit_price_rappen": 12000, "split": "equal",
                                 "included": [true, true] }],
                "prep_rates": [{ "item_id": weapon, "rate_rappen": 1500 }],
                "box_prices": [{ "box_id": box_id, "price_rappen": 2000 }],
                "version": current["version"] }),
    )
    .await;
    let finalised = send(
        Method::POST,
        format!("{path}/finalise"),
        json!({ "version": current["version"] }),
    )
    .await;
    send(
        Method::PUT,
        format!("{path}/participants/{alex}/paid"),
        json!({ "paid": true, "paid_on": "2026-09-20", "version": finalised["version"] }),
    )
    .await;
    let other = send(
        Method::POST,
        "/api/v1/events".to_owned(),
        json!({ "name": "Demo Weg", "date": "2026-09-13" }),
    )
    .await;
    send(
        Method::DELETE,
        format!("/api/v1/events/{}", id(&other)),
        json!({ "version": other["version"] }),
    )
    .await;
    Events {
        final_event,
        trashed: id(&other),
        alex,
        session: id(&session),
        settlement: finalised["settlement"].clone(),
    }
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn every_export_needs_the_step_up_and_is_audited_without_values(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    fill(&app, &alice).await;

    sqlx::query("UPDATE sessions SET authenticated_at = now() - interval '11 minutes'")
        .execute(&pool)
        .await
        .unwrap();
    for (route, body) in ROUTES {
        let reply = export(&app, &alice, route, serde_json::from_str(body).unwrap()).await;
        reply.assert(StatusCode::FORBIDDEN);
        assert_eq!(reply.code(), "step_up_required", "{route}");
        for secret in SECRETS {
            assert!(!contains(&reply.body, secret));
        }
    }
    let audited: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'data_exported'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(audited, 0, "a refused export is no export");

    let alice = SignedIn {
        token: login(&app, "alice", PASSWORD).await,
        ..alice
    };
    let today = time::OffsetDateTime::now_utc().date();
    let day = format!(
        "{:04}-{:02}-{:02}",
        today.year(),
        u8::from(today.month()),
        today.day()
    );
    for ((route, body), name) in ROUTES.into_iter().zip([
        "inventar-mit-sensiblen-feldern",
        "munition",
        "buchungen",
        "schiessdaten-mit-sensiblen-feldern",
        "alles-mit-sensiblen-feldern",
    ]) {
        let reply = file(&app, &alice, route, serde_json::from_str(body).unwrap()).await;
        assert_eq!(reply.headers[header::CACHE_CONTROL], "no-store", "{route}");
        let extension = match route {
            "all" => "json",
            "ammo-boxes" => "xlsx",
            _ => "csv",
        };
        assert_eq!(
            reply.headers[header::CONTENT_DISPOSITION],
            format!("attachment; filename=\"kalibri-{name}-{day}.{extension}\""),
            "{route}"
        );
    }
    let entries: Vec<(Option<uuid::Uuid>, String, Value)> = sqlx::query_as(
        "SELECT user_id, target, details FROM audit_log
         WHERE action = 'data_exported' ORDER BY at, id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let target = format!("inventory:{}", alice.inventory);
    assert_eq!(
        entries,
        [
            (
                Some(alice.id),
                target.clone(),
                json!({ "what": "items", "format": "csv", "sensitive": true })
            ),
            (
                Some(alice.id),
                target.clone(),
                json!({ "what": "ammo_boxes", "format": "xlsx", "sensitive": false })
            ),
            (
                Some(alice.id),
                target.clone(),
                json!({ "what": "movements", "format": "csv", "sensitive": false })
            ),
            (
                Some(alice.id),
                target.clone(),
                json!({ "what": "range_sessions", "format": "csv", "sensitive": true })
            ),
            (
                Some(alice.id),
                target,
                json!({ "what": "all", "format": "json", "sensitive": true })
            ),
        ]
    );
    let whole_log: String =
        sqlx::query_scalar("SELECT coalesce(string_agg(details::text || coalesce(target, ''), ' '), '') FROM audit_log")
            .fetch_one(&pool)
            .await
            .unwrap();
    for secret in SECRETS {
        assert!(!whole_log.contains(secret), "{secret} in the audit log");
    }
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn another_inventory_never_appears_in_an_export(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool).await;
    fill(&app, &alice).await;
    let his = Lists::of(&app, &bob).await;
    let his_weapon = create(
        &app,
        &bob,
        json!({ "category_id": his.firearm(), "model": "Bobs DEMO Model", "serial_number": "DEMO-BOB-1" }),
    )
    .await;
    // A session of his names his weapon (the sessions export, M2.7).
    request(Method::POST, "/api/v1/range-sessions")
        .token(&bob.token)
        .json(&json!({
            "date": "2026-02-01",
            "lines": [{ "item_id": id(&his_weapon), "foreign_ammo": "Demo", "shots": 5 }],
        }))
        .send(&app)
        .await
        .assert(StatusCode::CREATED);
    // Each has an event with a participant.
    for (user, name, who) in [
        (&alice, "Demo Anlass", "Demo Alex"),
        (&bob, "Bobs DEMO Anlass", "Bobs Bea"),
    ] {
        request(Method::POST, "/api/v1/events")
            .token(&user.token)
            .json(&json!({ "name": name, "participants": [{ "name": who }],
                "cost_lines": [{ "section": "other", "description": format!("{name} Kosten"),
                                 "quantity_milli": 1000, "unit_price_rappen": 100 }] }))
            .send(&app)
            .await
            .assert(StatusCode::CREATED);
    }
    for (route, body) in ROUTES.into_iter().chain([
        ("ammo-boxes", r#"{"format":"csv"}"#),
        ("items", r#"{"format":"xlsx","sensitive":true}"#),
    ]) {
        let body: Value = serde_json::from_str(body).unwrap();
        let hers = file(&app, &alice, route, body.clone()).await;
        assert!(!contains(&hers.body, "Bobs DEMO Model"), "{route}");
        assert!(!contains(&hers.body, "DEMO-BOB-1"), "{route}");
        assert!(!contains(&hers.body, "Bobs DEMO Anlass"), "{route}");
        assert!(!contains(&hers.body, "Bobs Bea"), "{route}");
        // Bob's own files hold nothing of Alice's.
        let his = file(&app, &bob, route, body).await;
        for text in ["Demo P1", "Demo FMJ", SERIAL, "Demo Anlass", "Demo Alex"] {
            assert!(!contains(&his.body, text), "{route}: {text}");
        }
    }
    let his = file(
        &app,
        &bob,
        "items",
        json!({ "format": "csv", "sensitive": true }),
    )
    .await;
    assert_eq!(column(&csv(&his), "Seriennummer"), ["DEMO-BOB-1"]);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_closed_data_key_refuses_only_the_sensitive_exports(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    fill(&app, &alice).await;
    let closed = auth_app_with(pool, &[("DATA_KEY", OTHER_DATA_KEY)]);
    let alice = SignedIn {
        token: login(&closed, "alice", PASSWORD).await,
        ..alice
    };
    for route in ["items", "range-sessions", "all"] {
        let body = if route == "all" {
            json!({ "sensitive": true })
        } else {
            json!({ "format": "csv", "sensitive": true })
        };
        let reply = export(&closed, &alice, route, body).await;
        reply.assert(StatusCode::CONFLICT);
        assert_eq!(reply.code(), "data_key_unavailable");
    }
    file(&closed, &alice, "items", json!({ "format": "csv" })).await;
    file(
        &closed,
        &alice,
        "range-sessions",
        json!({ "format": "csv" }),
    )
    .await;
    file(&closed, &alice, "all", json!({})).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_columns_speak_the_language_of_the_account(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    fill(&app, &alice).await;
    sqlx::query("UPDATE users SET language = 'en' WHERE id = $1")
        .bind(alice.id)
        .execute(&pool)
        .await
        .unwrap();
    let reply = file(
        &app,
        &alice,
        "items",
        json!({ "format": "xlsx", "sensitive": true }),
    )
    .await;
    assert!(
        reply.headers[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .contains("kalibri-items-with-sensitive-fields-")
    );
    let (sheet, cells, _) = xlsx(&reply);
    assert_eq!(sheet, "Items");
    assert_eq!(cells[0][5], Data::String("Serial number".to_owned()));
    let rows = csv(&file(&app, &alice, "movements", json!({ "format": "csv" })).await);
    assert_eq!(
        column(&rows, "Reason"),
        ["Lost", "Correction (stock count)"]
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_request_is_checked(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    for (route, body) in [
        ("items", json!({})),
        ("items", json!({ "format": "pdf" })),
        ("ammo-boxes", json!({ "format": "csv", "sensitive": true })),
        ("all", json!({ "format": "csv" })),
    ] {
        let reply = export(&app, &alice, route, body).await;
        reply.assert(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let audited: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'data_exported'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(audited, 0);
    // An empty inventory gives the header row alone.
    let rows = csv(&file(&app, &alice, "items", json!({ "format": "csv" })).await);
    assert_eq!(rows.len(), 1);
}
