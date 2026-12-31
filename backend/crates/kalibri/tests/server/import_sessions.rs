//! Import and export of sessions (M2.7, `concept/flows.md` 6 and 7, R-30, R-39, R-40): the
//! usage sheet of the fixture imports together with its items and boxes, its weapons found
//! among the items of the same file; on an inventory that has its items and products, weapons
//! that are not in the inventory are created, created as borrowed, mapped or kept as text, a
//! weapon two items fit is refused until mapped, a calibre spelled differently finds its
//! product, a product without stock is used, an unknown one stays text; **the stock is unchanged
//! by the import**; undo removes the sessions and is refused once one was edited, trashed or its
//! place used; an edited imported session still books nothing; the sessions export reads back
//! through the import; another inventory's weapons and products are never found or chosen.

use std::{collections::BTreeSet, io::Cursor};

use axum::{
    Router,
    http::{Method, StatusCode},
};
use calamine::{Data, Reader, Xlsx};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{
    common::{SignedIn, TwoUsers, request, two_users},
    export::{assert_same_table, column, csv as csv_rows, file, xlsx},
    import::{count, csv, digest, fixture, proposal, step, undo, uploaded},
    import_fixtures,
    items::{Lists, as_input, call, create, field_errors, get, id, list_entry},
    range_sessions::{assert_sessions, buy, edit, save},
};

/// The usage sheet of a test, as Excel in Switzerland saves it.
const HEADER: &str = "Datum;Hersteller;Modell;Seriennummer;Eigenes Kürzel;Grösse;Marke;Beschreibung;Verbrauch;Defekt;Ursache;Ort;Anlage;Bemerkung";

/// The tables of the stock: the import of usage rows never changes them.
const STOCK: [&str; 4] = ["ammo_boxes", "ammo_movements", "purchases", "ammo_types"];

async fn stock(pool: &PgPool) -> Vec<(String, String)> {
    let all = digest(pool, &[]).await;
    all.into_iter()
        .filter(|(table, _)| STOCK.contains(&table.as_str()))
        .collect()
}

fn entries<'a>(value: &'a Value, what: &str) -> &'a Vec<Value> {
    value[what].as_array().unwrap()
}

fn weapon<'a>(preview: &'a Value, title: &str) -> &'a Value {
    entries(preview, "weapons")
        .iter()
        .find(|w| w["title"] == title)
        .unwrap_or_else(|| panic!("weapon {title}"))
}

fn ammo<'a>(preview: &'a Value, description: &str) -> Vec<&'a Value> {
    entries(preview, "ammo")
        .iter()
        .filter(|a| a["description"] == description)
        .collect()
}

fn row_codes(preview: &Value, row: u32) -> Vec<String> {
    entries(preview, "sheets")
        .iter()
        .flat_map(|s| entries(s, "rows"))
        .find(|r| r["row"] == row)
        .map_or_default(|r| {
            entries(r, "problems")
                .iter()
                .map(|p| p["code"].as_str().unwrap().to_owned())
                .collect()
        })
}

/// A product of the brand and calibre (an ammunition category of the seeds).
async fn product(
    app: &Router,
    user: &SignedIn,
    lists: &Lists,
    brand: &str,
    calibre: &str,
    name: &str,
) -> String {
    let reply = request(Method::POST, "/api/v1/ammo/types")
        .token(&user.token)
        .json(&json!({
            "category_id": lists.id("categories", "Pistolenpatrone"),
            "calibre_id": lists.id("calibres", calibre),
            "manufacturer_id": brand,
            "name": name,
        }))
        .send(app)
        .await;
    reply.assert(StatusCode::CREATED);
    id(&reply.json)
}

/// The lines of the imported sessions as text, sorted: date, place, facility, weapon (model or
/// foreign text), product or foreign text, foreign calibre, shots, defective, cause,
/// approximate, books stock, note.
async fn imported_lines(pool: &PgPool, user: &SignedIn) -> Vec<String> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT concat_ws(' | ', s.date::text, coalesce(p.name, '-'), coalesce(f.name, '-'),
                coalesce(i.model, l.foreign_weapon, '-'), coalesce(t.name, l.foreign_ammo),
                coalesce(k.name, '-'), l.shots::text, l.defective::text,
                coalesce(l.defect_cause, '-'), l.approximate::text, l.books_stock::text,
                coalesce(l.note, '-'))
         FROM session_lines l JOIN range_sessions s ON s.id = l.session_id
         LEFT JOIN places p ON p.id = s.place_id LEFT JOIN facilities f ON f.id = s.facility_id
         LEFT JOIN items i ON i.id = l.item_id LEFT JOIN ammo_types t ON t.id = l.ammo_type_id
         LEFT JOIN calibres k ON k.id = l.foreign_calibre_id
         WHERE s.inventory_id = $1 AND s.import_batch_id IS NOT NULL
         ORDER BY s.date, l.sort",
    )
    .bind(user.inventory)
    .fetch_all(pool)
    .await
    .unwrap();
    rows.into_iter().map(|(text,)| text).collect()
}

/// The usage sheet of the workbook fixture: per row its date, Ort, Anlage, Modell, shots and
/// remark, read like a spreadsheet program.
fn usage_rows() -> Vec<(String, String, String, String, i64, String)> {
    let mut book = Xlsx::new(Cursor::new(fixture(import_fixtures::WORKBOOK))).unwrap();
    let range = book.worksheet_range("Waffen Verbrauch").unwrap();
    let text = |cell: &Data| match cell {
        Data::Empty => String::new(),
        Data::String(text) => text.clone(),
        Data::Float(n) => format!("{n}"),
        Data::DateTime(date) => date.as_datetime().unwrap().date().to_string(),
        other => panic!("{other:?}"),
    };
    range
        .rows()
        .skip(1)
        .map(|row| {
            (
                text(&row[0]),
                text(&row[8]),
                text(&row[9]),
                text(&row[2]),
                text(&row[7]).parse::<i64>().unwrap(),
                row.get(10).map_or_default(text),
            )
        })
        .collect()
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_workbook_imports_with_its_usage_sheet_and_books_no_stock(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let info = uploaded(&app, &alice, "w.xlsx", &fixture(import_fixtures::WORKBOOK)).await;
    assert_eq!(info["sheets"][2]["kind"], "sessions");
    let fields: Vec<&Value> = entries(&info["sheets"][2], "headers")
        .iter()
        .map(|h| &h["field"])
        .collect();
    assert_eq!(
        fields,
        [
            "date",
            "manufacturer",
            "model",
            "serial_number",
            "calibre",
            "ammo_brand",
            "description",
            "shots",
            "place",
            "facility",
            "remark"
        ]
    );
    let mut plan = json!({
        "sheets": (0..3).map(|n| proposal(&info, n)["sheets"][0].clone()).collect::<Vec<_>>(),
    });
    let preview = step(&app, &alice, &info, "preview", &plan).await.json;
    // The number twice within a product: the later box gets the next number.
    let duplicate = entries(&preview, "products")
        .iter()
        .find_map(|p| entries(p, "duplicates").first())
        .unwrap();
    plan["boxes"] = json!([{ "sheet": 1, "row": duplicate["rows"][1]["row"], "renumber": true }]);
    let preview = step(&app, &alice, &info, "preview", &plan).await;
    preview.assert(StatusCode::OK);
    let preview = preview.json;
    assert_eq!(preview["counts"]["errors"], 0, "{:#}", preview["sheets"][2]);
    assert_eq!(preview["ready"], true);

    // The weapons: those of the items sheet are found (items of this import: no ID yet), the
    // three of the club and friends are not and stay text.
    for title in [
        "Demo Defense Leihpistole Verein",
        "Beispiel Werke Stgw Demo",
        "Muster Arms Flinte des Kollegen",
    ] {
        let found = weapon(&preview, title);
        assert_eq!(found["status"], "not_found", "{title}");
        assert_eq!(found["action"], "foreign", "{title}");
        assert_eq!(found["foreign_weapon"], title);
    }
    let found = weapon(&preview, "Muster Arms P 10");
    assert_eq!(found["status"], "found");
    assert_eq!(found["action"], "map");
    assert_eq!(found["item"]["id"], Value::Null);
    assert_eq!(found["has_serial"], true);
    // "MUSTER ARMS" and "Muster Arms" are one maker: one weapon.
    assert!(
        entries(&preview, "weapons")
            .iter()
            .all(|w| w["status"] != "ambiguous")
    );
    // The serial number is never in the preview.
    assert!(!preview.to_string().contains("DEMO-0001"));
    // The ammunition of the box sheet is found among the products of the same import.
    assert!(
        entries(&preview, "ammo")
            .iter()
            .filter(|a| a["description"] != "Fremdmunition")
            .all(|a| a["action"] == "use_existing" && a["product"]["id"].is_null())
    );
    let rows = usage_rows();
    let groups: BTreeSet<(&str, &str, &str)> = rows
        .iter()
        .map(|(date, place, facility, ..)| (date.as_str(), place.as_str(), facility.as_str()))
        .collect();
    assert_eq!(preview["sessions"], groups.len());

    let reply = step(&app, &alice, &info, "commit", &plan).await;
    reply.assert(StatusCode::CREATED);
    let batch = reply.json;
    let created = &batch["summary"]["created"];
    assert_eq!(created["range_sessions"], groups.len());
    assert_eq!(created["session_lines"], 120);
    assert_eq!(created["places"], 2);
    assert_eq!(created["facilities"], 4);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM range_sessions WHERE NOT history OR import_batch_id IS NULL"
        )
        .await,
        0
    );
    // No stock booked: every line `books_stock = false`, no movement but the boxes' openings.
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM session_lines WHERE books_stock"
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM ammo_movements WHERE reason <> 'opening'"
        )
        .await,
        0
    );
    let left: i64 = count(&pool, "SELECT sum(rounds_remaining) FROM ammo_boxes").await;
    let expected: i64 = import_fixtures::boxes(import_fixtures::Boxes::Workbook)
        .iter()
        .map(|b| i64::from(b.rounds - b.used))
        .sum();
    assert_eq!(left, expected);
    assert_sessions(&pool).await;
    // "ca." in the remark: approximate.
    let approximate = rows.iter().filter(|r| r.5.starts_with("ca.")).count();
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM session_lines WHERE approximate"
        )
        .await,
        i64::try_from(approximate).unwrap()
    );
    // The shots count for the weapon of the items sheet.
    let p10: i64 = rows.iter().filter(|r| r.3 == "P 10").map(|r| r.4).sum();
    assert!(p10 > 0);
    let item: String = sqlx::query_scalar("SELECT id::text FROM items WHERE model = 'P 10'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        get(&app, &alice, &format!("/{item}")).await.json["round_count"],
        p10
    );

    // Undo takes the sessions along with everything else.
    undo(&app, &alice, &id(&batch)).await.assert(StatusCode::OK);
    for table in [
        "range_sessions",
        "session_lines",
        "places",
        "facilities",
        "items",
        "ammo_boxes",
    ] {
        let n: i64 =
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(n, 0, "{table}");
    }
}

/// Alice's inventory for the usage rows: a weapon with label and serial number, two weapons of
/// one maker and model, a product with two boxes, a product without stock, a place with a
/// facility. Bob has a weapon and a product of the same names.
struct Setup {
    w1: String,
    twin_a: String,
    twin_b: String,
    in_stock: String,
    bobs_item: String,
    bobs_product: String,
}

async fn setup(app: &Router, alice: &SignedIn, bob: &SignedIn) -> Setup {
    let lists = Lists::of(app, alice).await;
    let maker = list_entry(app, alice, "manufacturers", json!({ "name": "Demo Arms" })).await;
    let w1 = create(
        app,
        alice,
        json!({
            "category_id": lists.firearm(), "manufacturer_id": maker, "model": "Demo P1",
            "label": "W-001", "serial_number": "DEMO-SES-1",
            "calibre_ids": [lists.id("calibres", "9mm Luger")],
        }),
    )
    .await;
    let twin = |serial: &str| {
        json!({
            "category_id": lists.firearm(), "manufacturer_id": maker, "model": "Demo Twin",
            "serial_number": serial,
        })
    };
    let twin_a = id(&create(app, alice, twin("DEMO-SES-2")).await);
    let twin_b = id(&create(app, alice, twin("DEMO-SES-3")).await);
    let brand = list_entry(
        app,
        alice,
        "manufacturers",
        json!({ "name": "Demo Munition" }),
    )
    .await;
    let in_stock = product(app, alice, &lists, &brand, "9mm Luger", "Demo FMJ 124 gr").await;
    buy(app, alice, &in_stock, 2, 50, Some(2500), "2024-01-10").await;
    product(
        app,
        alice,
        &lists,
        &brand,
        ".308 Winchester",
        "Demo Match 168 gr",
    )
    .await;
    let place = list_entry(app, alice, "places", json!({ "name": "Demo Stand" })).await;
    list_entry(
        app,
        alice,
        "facilities",
        json!({ "place_id": place, "name": "50m" }),
    )
    .await;
    // Bob's of the same names are never found nor taken.
    let his = Lists::of(app, bob).await;
    let bobs_item = id(&create(
        app,
        bob,
        json!({ "category_id": his.firearm(), "model": "Demo Neu" }),
    )
    .await);
    let his_brand = list_entry(app, bob, "manufacturers", json!({ "name": "Demo Fremd" })).await;
    let bobs_product = product(app, bob, &his, &his_brand, "9mm Luger", "Demo Reload").await;
    Setup {
        w1: id(&w1),
        twin_a,
        twin_b,
        in_stock,
        bobs_item,
        bobs_product,
    }
}

/// The usage rows of the test (rows 2 to 8).
fn usage_csv() -> Vec<u8> {
    csv(&[
        HEADER,
        // By the label; "9mm Luger/Para" is the calibre of the product.
        "04.05.2024;;;;w-001;9mm Luger/Para;Demo Munition;Demo FMJ 124gr;50;2;Zündversager;Demo Stand;50m;",
        // By the serial number; without a calibre the brand and description find the product.
        "04.05.2024;Demo Arms;Demo P1;DEMO-SES-1;;;Demo Munition;Demo FMJ 124 gr;30;;;Demo Stand;50m;ca. 30",
        // Two items fit; ".308 Win" is the calibre of a product without stock.
        "04.05.2024;Demo Arms;Demo Twin;;;.308 Win;Demo Munition;Demo Match 168 gr;20;;;Demo Stand;50m;",
        "05.05.2024;Demo Werke;Demo Neu;DEMO-SES-NEW;;.308 Win;Demo Munition;Demo Match 168 gr;10;;;Demo Feld;300m;",
        // An unknown brand: foreign ammunition with its calibre.
        "05.05.2024;Demo Werke;Demo Leih;;;9mm Luger;Demo Fremd;Demo Reload;15;;;Demo Feld;300m;",
        "05.05.2024;Verein;Demo Vereinswaffe;;;9mm Luger;;Fremdmunition;12;;;Demo Feld;300m;",
        "06.05.2024;Demo Arms;Demo Alt;;;9mm Luger;Demo Munition;Demo FMJ 124 gr;40;;;;;",
    ])
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn unknown_weapons_are_created_mapped_or_kept_and_the_stock_is_unchanged(pool: PgPool) {
    let TwoUsers {
        app, alice, bob, ..
    } = two_users(pool.clone()).await;
    let setup = setup(&app, &alice, &bob).await;
    let info = uploaded(&app, &alice, "verbrauch.csv", &usage_csv()).await;
    assert_eq!(info["sheets"][0]["kind"], "sessions");
    let mut plan = proposal(&info, 0);
    let preview = step(&app, &alice, &info, "preview", &plan).await.json;

    // Weapons: found by label and by serial number (one weapon each: the rows differ), two
    // items fit "Demo Twin", the others are not in the inventory.
    let by_label = weapon(&preview, "w-001");
    assert_eq!(by_label["status"], "found");
    assert_eq!(by_label["item"]["id"], setup.w1.as_str());
    assert_eq!(by_label["item"]["name"], "Demo Arms Demo P1 (W-001)");
    assert_eq!(
        weapon(&preview, "Demo Arms Demo P1")["item"]["id"],
        setup.w1.as_str()
    );
    let twin = weapon(&preview, "Demo Arms Demo Twin");
    assert_eq!(twin["status"], "ambiguous");
    assert_eq!(twin["action"], Value::Null);
    let candidates: BTreeSet<&str> = entries(twin, "candidates")
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        candidates,
        BTreeSet::from([setup.twin_a.as_str(), setup.twin_b.as_str()])
    );
    assert_eq!(row_codes(&preview, 4), ["weapon_ambiguous"]);
    assert_eq!(preview["ready"], false);
    for title in [
        "Demo Werke Demo Neu",
        "Demo Werke Demo Leih",
        "Verein Demo Vereinswaffe",
        "Demo Arms Demo Alt",
    ] {
        assert_eq!(weapon(&preview, title)["status"], "not_found", "{title}");
        assert_eq!(weapon(&preview, title)["action"], "foreign", "{title}");
    }
    // Ammunition: the calibre spelled differently finds the product, also the one without
    // stock; an unknown brand stays text.
    assert!(
        ammo(&preview, "Demo FMJ 124gr")
            .iter()
            .chain(&ammo(&preview, "Demo FMJ 124 gr"))
            .all(|a| a["product"]["id"] == setup.in_stock.as_str())
    );
    let match_168 = ammo(&preview, "Demo Match 168 gr");
    assert_eq!(match_168.len(), 1);
    assert_eq!(match_168[0]["action"], "use_existing");
    assert_eq!(match_168[0]["rows"], 2);
    let reload = ammo(&preview, "Demo Reload");
    assert_eq!(reload[0]["action"], "foreign");
    assert_eq!(reload[0]["foreign_ammo"], "Demo Fremd Demo Reload");
    let alias = entries(&preview, "lists")
        .iter()
        .find(|v| v["list"] == "calibre" && v["key"] == "9mmlugerpara")
        .unwrap();
    assert_eq!(alias["action"], "alias");
    assert_eq!(alias["existing"]["name"], "9mm Luger");
    let places: Vec<(&Value, &Value, &Value)> = entries(&preview, "lists")
        .iter()
        .filter(|v| v["list"] == "place" || v["list"] == "facility")
        .map(|v| (&v["list"], &v["name"], &v["action"]))
        .collect();
    assert_eq!(
        places,
        [
            (
                &json!("place"),
                &json!("Demo Stand"),
                &json!("use_existing")
            ),
            (&json!("place"), &json!("Demo Feld"), &json!("create")),
            (&json!("facility"), &json!("50m"), &json!("use_existing")),
            (&json!("facility"), &json!("300m"), &json!("create")),
        ]
    );
    // "Demo Werke" is not created while its weapons stay text.
    assert!(
        !entries(&preview, "lists")
            .iter()
            .any(|v| v["name"] == "Demo Werke")
    );

    // Bob's item and product cannot be chosen.
    let key = |title: &str| weapon(&preview, title)["key"].clone();
    let mut theirs = plan.clone();
    theirs["weapons"] =
        json!([{ "key": key("Demo Arms Demo Twin"), "action": "map", "item_id": setup.bobs_item }]);
    step(&app, &alice, &info, "preview", &theirs)
        .await
        .assert(StatusCode::NOT_FOUND);
    let mut theirs = plan.clone();
    theirs["ammo"] = json!([{ "key": reload[0]["key"], "ammo_type_id": setup.bobs_product }]);
    step(&app, &alice, &info, "preview", &theirs)
        .await
        .assert(StatusCode::NOT_FOUND);

    plan["weapons"] = json!([
        { "key": key("Demo Arms Demo Twin"), "action": "map", "item_id": setup.twin_a },
        { "key": key("Demo Werke Demo Neu"), "action": "create" },
        { "key": key("Demo Werke Demo Leih"), "action": "create_borrowed" },
        { "key": key("Demo Arms Demo Alt"), "action": "map", "item_id": setup.twin_b },
    ]);
    let preview = step(&app, &alice, &info, "preview", &plan).await.json;
    assert_eq!(preview["ready"], true, "{:#}", preview["sheets"]);
    assert_eq!(preview["sessions"], 3);
    // Now the maker of the new weapons is created.
    assert!(
        entries(&preview, "lists")
            .iter()
            .any(|v| v["name"] == "Demo Werke" && v["action"] == "create")
    );

    let before = stock(&pool).await;
    let reply = step(&app, &alice, &info, "commit", &plan).await;
    reply.assert(StatusCode::CREATED);
    assert_eq!(reply.json["summary"]["created"]["items"], 2);
    // The stock is unchanged by the import: boxes, movements, purchases and products.
    assert_eq!(stock(&pool).await, before);
    assert_sessions(&pool).await;
    assert_eq!(
        imported_lines(&pool, &alice).await,
        [
            "2024-05-04 | Demo Stand | 50m | Demo P1 | Demo FMJ 124 gr | - | 50 | 2 | Zündversager | false | false | -",
            "2024-05-04 | Demo Stand | 50m | Demo P1 | Demo FMJ 124 gr | - | 30 | 0 | - | true | false | ca. 30",
            "2024-05-04 | Demo Stand | 50m | Demo Twin | Demo Match 168 gr | - | 20 | 0 | - | false | false | -",
            "2024-05-05 | Demo Feld | 300m | Demo Neu | Demo Match 168 gr | - | 10 | 0 | - | false | false | -",
            "2024-05-05 | Demo Feld | 300m | Demo Leih | Demo Fremd Demo Reload | 9mm Luger | 15 | 0 | - | false | false | -",
            "2024-05-05 | Demo Feld | 300m | Verein Demo Vereinswaffe | Fremdmunition | 9mm Luger | 12 | 0 | - | false | false | -",
            "2024-05-06 | - | - | Demo Twin | Demo FMJ 124 gr | - | 40 | 0 | - | false | false | -",
        ]
    );
    // The new weapons: own and borrowed, "zu ergänzen", the serial number sealed, the calibre
    // of their rows.
    let new: Vec<(String, String, bool, bool, Option<String>)> = sqlx::query_as(
        "SELECT i.model, i.ownership, i.to_complete, i.serial_bidx IS NOT NULL, k.name
         FROM items i LEFT JOIN item_calibres c ON c.item_id = i.id AND c.is_primary
         LEFT JOIN calibres k ON k.id = c.calibre_id
         WHERE i.import_batch_id IS NOT NULL ORDER BY i.model",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        new,
        [
            (
                "Demo Leih".to_owned(),
                "borrowed".to_owned(),
                true,
                false,
                Some("9mm Luger".to_owned())
            ),
            (
                "Demo Neu".to_owned(),
                "own".to_owned(),
                true,
                true,
                Some(".308 Winchester".to_owned())
            ),
        ]
    );
    let raw: Vec<u8> = sqlx::query_scalar(
        "SELECT serial_number_enc FROM items WHERE model = 'Demo Neu' AND import_batch_id IS NOT NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!raw.windows(12).any(|w| w == b"DEMO-SES-NEW"));
    // The shots count for the weapons; "zu ergänzen" is a task until the item is saved.
    let w1 = get(&app, &alice, &format!("/{}", setup.w1)).await.json;
    assert_eq!(w1["round_count"], 80);
    let overview = request(Method::GET, "/api/v1/overview")
        .token(&alice.token)
        .send(&app)
        .await
        .json;
    assert_eq!(overview["tasks"]["items_to_complete"], 2);
    // The task leads to them: the list narrowed to "zu ergänzen", of this inventory only.
    let narrowed = |token: String| {
        let app = app.clone();
        async move {
            request(Method::GET, "/api/v1/items?status=all&to_complete=true")
                .token(&token)
                .send(&app)
                .await
                .json["items"]
                .as_array()
                .unwrap()
                .len()
        }
    };
    assert_eq!(narrowed(alice.token.clone()).await, 2);
    assert_eq!(narrowed(bob.token.clone()).await, 0);
    let neu: String = sqlx::query_scalar(
        "SELECT id::text FROM items WHERE model = 'Demo Neu' AND inventory_id = $1",
    )
    .bind(alice.inventory)
    .fetch_one(&pool)
    .await
    .unwrap();
    let item = get(&app, &alice, &format!("/{neu}")).await.json;
    assert_eq!(item["to_complete"], true);
    call(
        &app,
        &alice,
        Method::PUT,
        &format!("/{neu}"),
        as_input(&item),
    )
    .await
    .assert(StatusCode::OK);
    assert_eq!(
        get(&app, &alice, &format!("/{neu}")).await.json["to_complete"],
        false
    );
    // Bob's inventory is untouched.
    let his: i64 =
        sqlx::query_scalar("SELECT count(*) FROM range_sessions WHERE inventory_id = $1")
            .bind(bob.inventory)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(his, 0);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn undo_removes_the_sessions_and_is_refused_once_one_was_edited_or_used(pool: PgPool) {
    let TwoUsers {
        app, alice, bob, ..
    } = two_users(pool.clone()).await;
    let setup = setup(&app, &alice, &bob).await;
    let import = async |date: &str, place: &str| {
        let bytes = csv(&[
            HEADER,
            &format!("{date};;;;W-001;9mm Luger;Demo Munition;Demo FMJ 124 gr;25;;;{place};;"),
        ]);
        let info = uploaded(&app, &alice, "u.csv", &bytes).await;
        let reply = step(&app, &alice, &info, "commit", &proposal(&info, 0)).await;
        reply.assert(StatusCode::CREATED);
        id(&reply.json)
    };
    let session_of = async |batch: &str| -> String {
        sqlx::query_scalar("SELECT id::text FROM range_sessions WHERE import_batch_id = $1::uuid")
            .bind(batch)
            .fetch_one(&pool)
            .await
            .unwrap()
    };

    // Edited: the lines still book nothing, boxes cannot be chosen, undo is refused.
    let edited = import("01.03.2024", "Demo Stand").await;
    let session = session_of(&edited).await;
    let current = request(Method::GET, &format!("/api/v1/range-sessions/{session}"))
        .token(&alice.token)
        .send(&app)
        .await
        .json;
    assert_eq!(current["history"], true);
    let line = json!({
        "id": current["lines"][0]["id"], "item_id": setup.w1,
        "ammo_type_id": setup.in_stock, "shots": 30,
    });
    let mut chosen = line.clone();
    chosen["boxes"] = json!([{ "box_id": Value::Null, "rounds": 30 }]);
    let boxes: Vec<String> = sqlx::query_scalar(
        "SELECT id::text FROM ammo_boxes WHERE ammo_type_id = $1::uuid ORDER BY box_no",
    )
    .bind(&setup.in_stock)
    .fetch_all(&pool)
    .await
    .unwrap();
    chosen["boxes"][0]["box_id"] = json!(boxes[0]);
    let refused = edit(
        &app,
        &alice,
        &current,
        json!({ "date": "2024-03-01", "lines": [chosen] }),
    )
    .await;
    assert_eq!(field_errors(&refused), ["lines[0].boxes:invalid"]);
    let before = stock(&pool).await;
    let saved = edit(
        &app,
        &alice,
        &current,
        json!({ "date": "2024-03-01", "note": "Demo geändert", "lines": [line] }),
    )
    .await;
    saved.assert(StatusCode::OK);
    assert_eq!(saved.json["lines"][0]["books_stock"], false);
    assert_eq!(saved.json["lines"][0]["boxes"], json!([]));
    assert_eq!(stock(&pool).await, before);
    let refused = undo(&app, &alice, &edited).await;
    refused.assert(StatusCode::CONFLICT);
    assert_eq!(refused.code(), "batch_changed");

    // In the trash (and back): refused.
    let trashed = import("02.03.2024", "Demo Stand").await;
    let session = session_of(&trashed).await;
    request(Method::DELETE, &format!("/api/v1/range-sessions/{session}"))
        .token(&alice.token)
        .send(&app)
        .await
        .assert(StatusCode::NO_CONTENT);
    assert_eq!(undo(&app, &alice, &trashed).await.code(), "batch_changed");

    // Its new place used by a session typed by hand: refused.
    let used = import("03.03.2024", "Demo Neuplatz").await;
    let place: String =
        sqlx::query_scalar("SELECT id::text FROM places WHERE import_batch_id = $1::uuid")
            .bind(&used)
            .fetch_one(&pool)
            .await
            .unwrap();
    let by_hand = save(
        &app,
        &alice,
        json!({ "date": "2024-03-04", "place_id": place,
                "lines": [{ "foreign_ammo": "Demo", "shots": 1 }] }),
    )
    .await;
    assert_eq!(undo(&app, &alice, &used).await.code(), "batch_changed");
    request(
        Method::DELETE,
        &format!("/api/v1/range-sessions/{}", id(&by_hand)),
    )
    .token(&alice.token)
    .send(&app)
    .await
    .assert(StatusCode::NO_CONTENT);

    // Untouched: undo removes exactly the batch's session, its line and its place.
    let clean = import("05.03.2024", "Demo Anderswo").await;
    let sessions_before = count(
        &pool,
        "SELECT count(*) FROM range_sessions WHERE deleted_at IS NULL",
    )
    .await;
    undo(&app, &alice, &clean).await.assert(StatusCode::OK);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM range_sessions WHERE deleted_at IS NULL"
        )
        .await,
        sessions_before - 1
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM places WHERE name = 'Demo Anderswo'"
        )
        .await,
        0
    );
    assert_sessions(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_sessions_export_reads_back_through_the_import(pool: PgPool) {
    let TwoUsers {
        app, alice, bob, ..
    } = two_users(pool.clone()).await;
    let setup = setup(&app, &alice, &bob).await;
    let lists = Lists::of(&app, &alice).await;
    let place = list_entry(&app, &alice, "places", json!({ "name": "Demo Halle" })).await;
    let hall = list_entry(
        &app,
        &alice,
        "facilities",
        json!({ "place_id": place, "name": "25m" }),
    )
    .await;
    // A session that books from the stock, with defective rounds, a foreign weapon and foreign
    // ammunition.
    save(
        &app,
        &alice,
        json!({
            "date": "2026-02-01", "facility_id": hall, "note": "Demo Training",
            "lines": [
                { "item_id": setup.w1, "ammo_type_id": setup.in_stock, "shots": 30,
                  "defective": 2, "defect_cause": "Zündversager", "approximate": true,
                  "note": "=Demo Bemerkung" },
                { "foreign_weapon": "Demo Leihwaffe", "foreign_ammo": "Demo Fremd",
                  "foreign_calibre_id": lists.id("calibres", "9mm Luger"), "shots": 10 },
            ],
        }),
    )
    .await;
    let table = file(
        &app,
        &alice,
        "range-sessions",
        json!({ "format": "csv", "sensitive": true }),
    )
    .await;
    let rows = csv_rows(&table);
    assert_eq!(
        rows[0],
        [
            "Datum",
            "Hersteller",
            "Modell",
            "Seriennummer",
            "Grösse",
            "Marke",
            "Beschreibung",
            "Verbrauch",
            "Ort",
            "Anlage",
            "Bemerkung",
            "Eigenes Kürzel",
            "Defekt",
            "Ursache",
            "Ungefähr",
            "Bemerkung zum Schiessen",
            "Schachteln",
            "Anlass",
            "Teilnehmer"
        ]
    );
    assert_eq!(column(&rows, "Modell"), ["Demo P1", "Demo Leihwaffe"]);
    assert_eq!(column(&rows, "Seriennummer"), ["DEMO-SES-1", ""]);
    assert_eq!(
        column(&rows, "Beschreibung"),
        ["Demo FMJ 124 gr", "Demo Fremd"]
    );
    assert_eq!(column(&rows, "Grösse"), ["9mm Luger", "9mm Luger"]);
    assert_eq!(column(&rows, "Bemerkung"), ["'=Demo Bemerkung", ""]);
    // The boxes used: 32 rounds (30 shots, 2 defective) from the oldest box.
    assert_eq!(column(&rows, "Schachteln"), ["#1: 32", ""]);
    assert_eq!(column(&rows, "Ungefähr"), ["ja", "nein"]);
    assert_eq!(column(&rows, "Anlass"), ["", ""]);
    let workbook = file(
        &app,
        &alice,
        "range-sessions",
        json!({ "format": "xlsx", "sensitive": true }),
    )
    .await;
    let (name, cells, formulas) = xlsx(&workbook);
    assert_eq!(name, "Schiessdaten");
    assert_eq!(formulas, 0);
    assert_same_table(&rows, &cells);
    // Without the sensitive fields: no serial number.
    let plain = file(&app, &alice, "range-sessions", json!({ "format": "csv" })).await;
    assert!(!csv_rows(&plain)[0].contains(&"Seriennummer".to_owned()));
    assert!(!crate::export::contains(&plain.body, "DEMO-SES-1"));

    // The file reads back: the weapon by its label and serial number, the product, the place,
    // the counts, the remarks (the XLSX keeps a text that starts like a formula as it is).
    let info = uploaded(&app, &alice, "kalibri-schiessdaten.xlsx", &workbook.body).await;
    assert_eq!(info["sheets"][0]["kind"], "sessions");
    let plan = proposal(&info, 0);
    let preview = step(&app, &alice, &info, "preview", &plan).await.json;
    assert_eq!(preview["ready"], true, "{:#}", preview["sheets"]);
    let before = stock(&pool).await;
    step(&app, &alice, &info, "commit", &plan)
        .await
        .assert(StatusCode::CREATED);
    assert_eq!(stock(&pool).await, before);
    assert_eq!(
        imported_lines(&pool, &alice).await,
        [
            "2026-02-01 | Demo Halle | 25m | Demo P1 | Demo FMJ 124 gr | - | 30 | 2 | Zündversager | true | false | =Demo Bemerkung",
            "2026-02-01 | Demo Halle | 25m | Demo Leihwaffe | Demo Fremd | 9mm Luger | 10 | 0 | - | false | false | -",
        ]
    );
    let notes: Vec<Option<String>> = sqlx::query_scalar(
        "SELECT note FROM range_sessions WHERE inventory_id = $1 ORDER BY import_batch_id NULLS FIRST",
    )
    .bind(alice.inventory)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(notes, vec![Some("Demo Training".to_owned()); 2]);
    assert_sessions(&pool).await;
}
