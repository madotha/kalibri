//! Import of items and ammunition (M1.12, `concept/flows.md` 6, R-08, R-18, R-19, R-22, R-24,
//! R-39), with the generated fixtures: every oddity of the box sheet gives its documented
//! result (products from brand, calibre and description, numbers kept, rows without a number
//! numbered after the highest, Verschleiss as an `opening` movement, price "-" unknown, a price
//! per piece times Stück, a calibre alias proposed, a description spelled twice as one
//! product); numbers counted per brand and calibre import unchanged; a duplicate number within
//! a product blocks the commit until it is resolved; the ledger holds after the commit and
//! after undo; undo removes exactly the batch, and the numbers a product that was there before
//! has given stay given; rows imported before are skipped; the items sheet gets its warnings
//! and the accessory proposal; another inventory is never affected.

use std::collections::BTreeMap;

use axum::{
    Router,
    http::{Method, StatusCode},
};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{
    ammo::assert_ledger,
    common::{SignedIn, TwoUsers, get_as, request, two_users},
    import::{ITEMS_HEADER, count, csv, digest, fixture, proposal, step, undo, uploaded},
    import_fixtures::{self, BoxRow, Boxes},
    items::{Lists, create, field_errors, id},
};

/// The calibre a spelling of the fixtures is in the starting lists (or the new one).
fn calibre_of(spelling: &str) -> &str {
    match spelling {
        "9mm Para/Luger" => "9mm Luger",
        "7.5x55" => "7.5x55 Swiss",
        ".308 Win" => ".308 Winchester",
        other => other,
    }
}

fn key(text: &str) -> String {
    kalibri::lists::name_key(text)
}

/// A box as the database holds it: brand, calibre, product, number, Stück, rounds left, price,
/// purchase date.
type Stored = (String, String, String, i32, i32, i32, Option<i64>, String);

/// The boxes of an inventory, sorted.
async fn stored(pool: &PgPool, user: &SignedIn) -> Vec<Stored> {
    let mut rows: Vec<Stored> = sqlx::query_as(
        "SELECT m.name, c.name, t.name, b.box_no, b.rounds_initial, b.rounds_remaining,
                b.price_rappen, p.date::text
         FROM ammo_boxes b JOIN ammo_types t ON t.id = b.ammo_type_id
         JOIN manufacturers m ON m.id = t.manufacturer_id JOIN calibres c ON c.id = t.calibre_id
         JOIN purchases p ON p.id = b.purchase_id
         WHERE b.inventory_id = $1",
    )
    .bind(user.inventory)
    .fetch_all(pool)
    .await
    .unwrap();
    rows.sort();
    rows
}

/// The boxes the database should hold after importing `rows` (from row 2 on), with the rows
/// in `renumbered` given new numbers: kept numbers as in the file, the others after the
/// product's highest number, by purchase date, then row. Products are named as their first
/// row spells them.
fn expected(rows: &[BoxRow], renumbered: &[usize]) -> Vec<Stored> {
    type Product = (String, String, String);
    let mut names: BTreeMap<Product, String> = BTreeMap::new();
    let mut highest: BTreeMap<Product, u32> = BTreeMap::new();
    let product = |row: &BoxRow| {
        (
            row.marke.to_owned(),
            calibre_of(row.kaliber).to_owned(),
            key(row.beschreibung),
        )
    };
    for (n, row) in rows.iter().enumerate() {
        names
            .entry(product(row))
            .or_insert_with(|| row.beschreibung.to_owned());
        if let Some(number) = row.number.filter(|_| !renumbered.contains(&n)) {
            let top = highest.entry(product(row)).or_default();
            *top = (*top).max(number);
        }
    }
    let mut to_number: Vec<usize> = (0..rows.len())
        .filter(|n| rows[*n].number.is_none() || renumbered.contains(n))
        .collect();
    to_number.sort_by_key(|n| (rows[*n].date, *n));
    let mut numbers: Vec<u32> = rows.iter().map(|r| r.number.unwrap_or(0)).collect();
    for n in to_number {
        let top = highest.entry(product(&rows[n])).or_default();
        *top += 1;
        numbers[n] = *top;
    }
    let mut boxes: Vec<Stored> = rows
        .iter()
        .zip(numbers)
        .map(|(row, number)| {
            let price = if row.total_dash {
                None
            } else if let Some(per_piece) = row.per_piece_only {
                let thousandths = kalibri::import::value::per_round(per_piece)
                    .unwrap()
                    .unwrap();
                Some(kalibri_calc::box_price(thousandths, i64::from(row.rounds)).unwrap())
            } else {
                row.total
            };
            let (y, m, d) = row.date;
            (
                row.marke.to_owned(),
                calibre_of(row.kaliber).to_owned(),
                names[&product(row)].clone(),
                i32::try_from(number).unwrap(),
                i32::try_from(row.rounds).unwrap(),
                i32::try_from(row.rounds - row.used).unwrap(),
                price,
                format!("{y:04}-{m:02}-{d:02}"),
            )
        })
        .collect();
    boxes.sort();
    boxes
}

fn entries<'a>(preview: &'a Value, what: &str) -> &'a Vec<Value> {
    preview[what].as_array().unwrap()
}

fn list_value<'a>(preview: &'a Value, list: &str, key: &str) -> &'a Value {
    entries(preview, "lists")
        .iter()
        .find(|v| v["list"] == list && v["key"] == key)
        .unwrap_or_else(|| panic!("{list} {key}"))
}

/// Problem codes of a row of the first sheet of a preview.
fn codes(preview: &Value, row: usize) -> Vec<String> {
    let found = entries(&preview["sheets"][0], "rows")
        .iter()
        .find(|r| r["row"] == row)
        .unwrap();
    found["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["code"].as_str().unwrap().to_owned())
        .collect()
}

/// The plan for the box sheet of the workbook (sheet 1) or a box CSV (sheet 0).
fn ammo_plan(info: &Value, sheet: usize) -> Value {
    let plan = proposal(info, sheet);
    assert_eq!(plan["sheets"][0]["kind"], "ammo");
    plan
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_box_sheet_imports_with_every_oddity_and_undo_removes_exactly_it(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let info = uploaded(&app, &alice, "b.xlsx", &fixture(import_fixtures::WORKBOOK)).await;
    let fields: Vec<&Value> = entries(&info["sheets"][1], "headers")
        .iter()
        .map(|h| &h["field"])
        .collect();
    assert_eq!(
        fields,
        [
            "category",
            "calibre",
            "manufacturer",
            "description",
            "box_no",
            "rounds",
            "rounds_used",
            "rounds_remaining",
            "paid_price",
            "price_per_round",
            "purchase_date",
            "vendor",
            "article_no",
            "url",
            "remark"
        ]
    );
    let plan = ammo_plan(&info, 1);
    let rows = import_fixtures::boxes(Boxes::Workbook);
    let twin = rows
        .iter()
        .position(|r| r.remark == "Nummer doppelt vergeben")
        .unwrap();
    let first = (0..twin)
        .find(|n| {
            rows[*n].marke == rows[twin].marke
                && rows[*n].beschreibung == rows[twin].beschreibung
                && rows[*n].number == rows[twin].number
        })
        .unwrap();
    // Row numbers of the sheet: the header is row 1.
    let row_of = |n: usize| u32::try_from(n + 2).unwrap();

    let before = digest(&pool, &[]).await;
    let preview = step(&app, &alice, &info, "preview", &plan).await;
    preview.assert(StatusCode::OK);
    let preview = preview.json;
    assert_eq!(preview["counts"]["new"], 270 - 2);
    assert_eq!(preview["counts"]["errors"], 2);
    assert_eq!(preview["ready"], false);
    // The duplicate within one product is listed with its product and its two rows.
    let with_duplicates: Vec<&Value> = entries(&preview, "products")
        .iter()
        .filter(|p| !p["duplicates"].as_array().unwrap().is_empty())
        .collect();
    assert_eq!(with_duplicates.len(), 1);
    assert_eq!(
        with_duplicates[0]["duplicates"],
        json!([{
            "box_no": rows[twin].number,
            "rows": [{ "sheet": 1, "row": row_of(first) }, { "sheet": 1, "row": row_of(twin) }],
            "given_before": false,
        }])
    );
    assert_eq!(codes_of(&preview, row_of(twin)), ["duplicate_number"]);
    // Lists: "7.5x55" is proposed as an alias of "7.5x55 Swiss", "9mm Para/Luger" is one
    // already, "20 Zoll" is new, the Art is an ammunition category.
    let alias = list_value(&preview, "calibre", "75x55");
    assert_eq!(alias["action"], "alias");
    assert_eq!(alias["existing"]["name"], "7.5x55 Swiss");
    assert_eq!(
        list_value(&preview, "calibre", "9mmparaluger")["existing"]["name"],
        "9mm Luger"
    );
    assert_eq!(
        list_value(&preview, "calibre", "20zoll")["action"],
        "create"
    );
    let bolts = list_value(&preview, "ammo_category", "armbrustbolzen");
    assert_eq!(bolts["action"], "use_existing");
    // One product for both spellings of a description.
    let fmj = entries(&preview, "products")
        .iter()
        .find(|p| p["name"] == "FMJ 124gr")
        .unwrap();
    assert_eq!(fmj["spellings"], json!(["FMJ 124 GR"]));
    assert_eq!(fmj["action"], "create");

    // Unresolved, the commit is refused and writes nothing.
    let refused = step(&app, &alice, &info, "commit", &plan).await;
    assert_eq!(field_errors(&refused), ["products:duplicate_numbers"]);
    assert_eq!(digest(&pool, &[]).await, before);

    // Renumbered, it goes.
    let mut resolved = plan.clone();
    resolved["boxes"] = json!([{ "sheet": 1, "row": row_of(twin), "renumber": true }]);
    let preview = step(&app, &alice, &info, "preview", &resolved).await.json;
    assert_eq!(preview["ready"], true);
    assert!(
        entries(&preview, "products")
            .iter()
            .all(|p| p["duplicates"] == json!([]))
    );
    let before = digest(&pool, &["audit_log", "import_batches"]).await;
    let reply = step(&app, &alice, &info, "commit", &resolved).await;
    reply.assert(StatusCode::CREATED);
    let batch = reply.json;
    let created = &batch["summary"]["created"];
    assert_eq!(created["ammo_boxes"], 270);
    assert_eq!(created["calibre_aliases"], 1);
    assert_eq!(created["calibres"], 2, "6.5x55 SE and 20 Zoll");
    assert_eq!(
        created["ammo_movements"],
        rows.iter().filter(|r| r.used > 0).count()
    );
    let mut purchases: Vec<((u16, u8, u8), &str)> =
        rows.iter().map(|r| (r.date, r.kaufort)).collect();
    purchases.sort_unstable();
    purchases.dedup();
    assert_eq!(created["purchases"], purchases.len());

    // Every box with its number, rounds left (Verschleiss), price ("-": unknown; a price per
    // piece times Stück) and date.
    assert_eq!(stored(&pool, &alice).await, expected(&rows, &[twin]));
    assert_ledger(&pool).await;
    let scope = alice.inventory;
    let one = |sql: &'static str| {
        let pool = pool.clone();
        async move {
            let found: i64 = sqlx::query_scalar(sql)
                .bind(scope)
                .fetch_one(&pool)
                .await
                .unwrap();
            found
        }
    };
    // Each product continues after its own highest number.
    assert_eq!(
        one("SELECT count(*) FROM ammo_types t WHERE t.inventory_id = $1
             AND t.next_box_no <> 1 + (SELECT max(box_no) FROM ammo_boxes b
                                        WHERE b.ammo_type_id = t.id)")
        .await,
        0
    );
    // One `opening` movement per used box, on its purchase date.
    assert_eq!(
        one(
            "SELECT count(*) FROM ammo_movements m JOIN ammo_boxes b ON b.id = m.box_id
             JOIN purchases p ON p.id = b.purchase_id
             WHERE m.inventory_id = $1 AND m.reason = 'opening' AND m.date = p.date
               AND m.rounds = b.rounds_remaining - b.rounds_initial"
        )
        .await,
        i64::try_from(rows.iter().filter(|r| r.used > 0).count()).unwrap()
    );
    // The bolts are reusable like their category; the remark is the box's note.
    assert_eq!(
        one("SELECT count(*) FROM ammo_types WHERE inventory_id = $1
             AND name = 'Carbon Bolzen' AND reusable")
        .await,
        1
    );
    assert_eq!(
        one("SELECT count(*) FROM ammo_boxes WHERE inventory_id = $1
             AND note = 'Bemerkung: Preis aus Abrechnung'")
        .await,
        1
    );
    // The alias is found next time.
    let lists = get_as("/api/v1/lists", &alice.token).send(&app).await.json;
    let swiss = lists["calibres"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "7.5x55 Swiss")
        .unwrap();
    assert!(
        swiss["aliases"]
            .as_array()
            .unwrap()
            .contains(&json!("7.5x55"))
    );

    // Undo removes exactly the batch: products with their numbers, purchases, boxes,
    // movements, the alias, the new calibres.
    undo(&app, &alice, &id(&batch)).await.assert(StatusCode::OK);
    assert_eq!(
        digest(&pool, &["audit_log", "import_batches"]).await,
        before
    );
    assert_ledger(&pool).await;
}

/// Problem codes of a row of the box sheet of the workbook (the second sheet of the preview).
fn codes_of(preview: &Value, row: u32) -> Vec<String> {
    let sheet = entries(preview, "sheets")
        .iter()
        .find(|s| s["kind"] == "ammo")
        .unwrap();
    let found = entries(sheet, "rows")
        .iter()
        .find(|r| r["row"] == row)
        .unwrap();
    found["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["code"].as_str().unwrap().to_owned())
        .collect()
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn numbers_counted_per_brand_and_calibre_import_unchanged(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool.clone()).await;
    let file = fixture(import_fixtures::BOXES_CSV);
    let info = uploaded(&app, &alice, "munition.csv", &file).await;
    let plan = ammo_plan(&info, 0);
    let preview = step(&app, &alice, &info, "preview", &plan).await.json;
    assert_eq!(preview["ready"], true);
    assert_eq!(preview["counts"]["new"], 270);
    assert_eq!(preview["counts"]["errors"], 0);
    let products = entries(&preview, "products");
    assert!(products.iter().all(|p| p["new_numbers"] == 0));
    let reply = step(&app, &alice, &info, "commit", &plan).await;
    reply.assert(StatusCode::CREATED);
    let rows = import_fixtures::boxes(Boxes::PerBrand);
    assert!(rows.iter().all(|r| r.number.is_some()));
    assert_eq!(stored(&pool, &alice).await, expected(&rows, &[]));
    assert_ledger(&pool).await;

    // The same file again: every row was imported before.
    let info = uploaded(&app, &alice, "munition.csv", &file).await;
    let preview = step(&app, &alice, &info, "preview", &plan).await.json;
    assert_eq!(preview["counts"]["imported_before"], 270);
    assert_eq!(preview["counts"]["new"], 0);
    assert_eq!(preview["products"], json!([]));
    assert_eq!(
        field_errors(&step(&app, &alice, &info, "commit", &plan).await),
        ["rows:nothing_to_import"]
    );

    // One row changed (more used): a new row, whose number the product has given.
    let text = encoding_rs::WINDOWS_1252.decode(&file).0.into_owned();
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let mut cells: Vec<String> = lines[1].split(';').map(str::to_owned).collect();
    let used: i32 = cells[6].parse().unwrap();
    let rounds: i32 = cells[5].parse().unwrap();
    assert!(used < rounds, "{}", lines[1]);
    cells[6] = (used + 1).to_string();
    cells[7] = String::new();
    lines[1] = cells.join(";");
    let number: i32 = cells[4].parse().unwrap();
    let changed = lines.join("\r\n").into_bytes();
    let info = uploaded(&app, &alice, "munition-2.csv", &changed).await;
    let preview = step(&app, &alice, &info, "preview", &plan).await.json;
    assert_eq!(preview["counts"]["errors"], 1);
    assert_eq!(preview["counts"]["imported_before"], 269);
    assert_eq!(codes(&preview, 2), ["number_given"]);
    let product = &entries(&preview, "products")[0];
    assert_eq!(product["action"], "use_existing");
    assert_eq!(
        product["duplicates"],
        json!([{ "box_no": number, "rows": [{ "sheet": 0, "row": 2 }], "given_before": true }])
    );
    // Renumbered, it gets the product's next number.
    let next: i32 = sqlx::query_scalar(
        "SELECT t.next_box_no FROM ammo_types t JOIN ammo_boxes b ON b.ammo_type_id = t.id
         WHERE b.inventory_id = $1 AND b.box_no = $2 AND b.rounds_initial = $3
         AND t.name = $4",
    )
    .bind(alice.inventory)
    .bind(number)
    .bind(rounds)
    .bind(&cells[3])
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(product["next_box_no"], next);
    let mut renumbered = plan.clone();
    renumbered["boxes"] = json!([{ "sheet": 0, "row": 2, "renumber": true }]);
    let preview = step(&app, &alice, &info, "preview", &renumbered).await.json;
    assert_eq!(preview["counts"]["new"], 1);
    assert_eq!(preview["sheets"][0]["rows"][0]["box_no"], next);
    assert_eq!(entries(&preview, "products")[0]["next_box_no"], next + 1);
    step(&app, &alice, &info, "commit", &renumbered)
        .await
        .assert(StatusCode::CREATED);
    assert_ledger(&pool).await;

    // Another inventory: nothing of it, and its own import knows nothing of Alice's.
    assert_eq!(
        count(&pool, "SELECT count(*) FROM ammo_boxes").await,
        271,
        "Alice's boxes only"
    );
    let info = uploaded(&app, &bob, "munition.csv", &file).await;
    let preview = step(&app, &bob, &info, "preview", &ammo_plan(&info, 0))
        .await
        .json;
    assert_eq!(preview["counts"]["new"], 270);
    assert_eq!(preview["counts"]["imported_before"], 0);
    assert!(
        entries(&preview, "products")
            .iter()
            .all(|p| p["action"] == "create" && p["duplicates"] == json!([]))
    );
    step(&app, &bob, &info, "commit", &ammo_plan(&info, 0))
        .await
        .assert(StatusCode::CREATED);
    assert_eq!(stored(&pool, &bob).await, expected(&rows, &[]));
    let batches = get_as("/api/v1/import/batches", &bob.token)
        .send(&app)
        .await
        .json;
    assert_eq!(batches.as_array().unwrap().len(), 1);
    assert_ledger(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_duplicate_within_a_product_blocks_the_commit_until_resolved(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let info = uploaded(
        &app,
        &alice,
        "doppelt.csv",
        &fixture(import_fixtures::DUPLICATE_CSV),
    )
    .await;
    let plan = ammo_plan(&info, 0);
    let before = digest(&pool, &[]).await;
    let preview = step(&app, &alice, &info, "preview", &plan).await.json;
    assert_eq!(preview["ready"], false);
    assert_eq!(codes(&preview, 3), ["duplicate_number"]);
    assert_eq!(codes(&preview, 5), ["duplicate_number"]);
    assert_eq!(
        codes(&preview, 4),
        Vec::<String>::new(),
        "#3 in another product"
    );
    let products = entries(&preview, "products");
    assert_eq!(products.len(), 2);
    assert_eq!(
        products[0]["duplicates"],
        json!([{ "box_no": 2, "rows": [{ "sheet": 0, "row": 3 }, { "sheet": 0, "row": 5 }],
                 "given_before": false }])
    );
    assert_eq!(products[1]["duplicates"], json!([]));
    assert_eq!(
        field_errors(&step(&app, &alice, &info, "commit", &plan).await),
        ["products:duplicate_numbers"]
    );

    // The choices are checked.
    for (choice, expected) in [
        (
            json!({ "sheet": 0, "row": 1, "renumber": true }),
            "boxes[0]:invalid",
        ),
        (
            json!({ "sheet": 0, "row": 7, "renumber": true }),
            "boxes[0]:invalid",
        ),
        (
            json!({ "sheet": 1, "row": 3, "renumber": true }),
            "boxes[0]:invalid",
        ),
        (
            json!({ "sheet": 0, "row": 5, "description": " " }),
            "boxes[0].description:required",
        ),
    ] {
        let mut bad = plan.clone();
        bad["boxes"] = json!([choice]);
        assert_eq!(
            field_errors(&step(&app, &alice, &info, "preview", &bad).await),
            [expected]
        );
    }
    // Each resolution: leave the row out, another product, renumber.
    let mut left_out = plan.clone();
    left_out["sheets"][0]["exclude_rows"] = json!([5]);
    assert_eq!(
        step(&app, &alice, &info, "preview", &left_out).await.json["ready"],
        true
    );
    let mut other = plan.clone();
    other["boxes"] = json!([{ "sheet": 0, "row": 5, "description": "FMJ 124gr alt" }]);
    let preview = step(&app, &alice, &info, "preview", &other).await.json;
    assert_eq!(preview["ready"], true);
    assert_eq!(entries(&preview, "products").len(), 3);
    let mut renumbered = plan.clone();
    renumbered["boxes"] = json!([{ "sheet": 0, "row": 5, "renumber": true }]);
    let preview = step(&app, &alice, &info, "preview", &renumbered).await.json;
    assert_eq!(preview["ready"], true);
    let numbers: Vec<&Value> = entries(&preview["sheets"][0], "rows")
        .iter()
        .map(|r| &r["box_no"])
        .collect();
    assert_eq!(numbers, [1, 2, 3, 3, 4]);
    assert_eq!(digest(&pool, &[]).await, before, "previews write nothing");

    let reply = step(&app, &alice, &info, "commit", &renumbered).await;
    reply.assert(StatusCode::CREATED);
    let rows = import_fixtures::duplicate_boxes();
    assert_eq!(stored(&pool, &alice).await, expected(&rows, &[3]));
    assert_ledger(&pool).await;
    let next: Vec<(String, i32)> = sqlx::query_as(
        "SELECT name, next_box_no FROM ammo_types WHERE inventory_id = $1 ORDER BY name",
    )
    .bind(alice.inventory)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        next,
        [("FMJ 124gr".to_owned(), 5), ("JHP 115gr".to_owned(), 4)]
    );
    // The empty box (Verschleiss 50 of 50) is empty since its purchase date.
    let emptied: Option<String> = sqlx::query_scalar(
        "SELECT emptied_on::text FROM ammo_boxes WHERE inventory_id = $1 AND box_no = 1",
    )
    .bind(alice.inventory)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(emptied.as_deref(), Some("2020-03-12"));
}

async fn ammo(app: &Router, user: &SignedIn, method: Method, path: &str, body: Value) -> Value {
    let reply = request(method, &format!("/api/v1/ammo{path}"))
        .token(&user.token)
        .json(&body)
        .send(app)
        .await;
    assert!(reply.status.is_success(), "{path}: {}", reply.json);
    reply.json
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn undo_keeps_the_numbers_a_product_that_was_there_has_given(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    // The product is there, with box #1.
    let brand = crate::items::list_entry(
        &app,
        &alice,
        "manufacturers",
        json!({ "name": "Muster Munition" }),
    )
    .await;
    let fmj = id(&ammo(
        &app,
        &alice,
        Method::POST,
        "/types",
        json!({
            "category_id": lists.id("categories", "Pistolenpatrone"),
            "calibre_id": lists.id("calibres", "9mm Luger"),
            "manufacturer_id": brand,
            "name": "FMJ 124 gr",
        }),
    )
    .await);
    let line = json!([{ "ammo_type_id": fmj, "boxes": 1, "rounds_per_box": 50 }]);
    ammo(
        &app,
        &alice,
        Method::POST,
        "/purchases",
        json!({ "date": "2019-01-01", "lines": line }),
    )
    .await;

    let info = uploaded(
        &app,
        &alice,
        "doppelt.csv",
        &fixture(import_fixtures::DUPLICATE_CSV),
    )
    .await;
    let plan = ammo_plan(&info, 0);
    let preview = step(&app, &alice, &info, "preview", &plan).await.json;
    // #1 was given by the product, #2 is twice in the file.
    assert_eq!(codes(&preview, 2), ["number_given"]);
    assert_eq!(codes(&preview, 3), ["duplicate_number"]);
    let product = &entries(&preview, "products")[0];
    assert_eq!(product["action"], "use_existing");
    assert_eq!(product["existing"]["id"], fmj.as_str());
    let mut resolved = plan.clone();
    resolved["boxes"] = json!([
        { "sheet": 0, "row": 2, "renumber": true },
        { "sheet": 0, "row": 5, "renumber": true },
    ]);
    let preview = step(&app, &alice, &info, "preview", &resolved).await.json;
    assert_eq!(preview["ready"], true);
    let numbers: Vec<&Value> = entries(&preview["sheets"][0], "rows")
        .iter()
        .map(|r| &r["box_no"])
        .collect();
    assert_eq!(numbers, [3, 2, 3, 4, 5]);
    let before = digest(&pool, &["audit_log", "import_batches"]).await;
    let batch = step(&app, &alice, &info, "commit", &resolved).await;
    batch.assert(StatusCode::CREATED);
    let batch = id(&batch.json);
    assert_ledger(&pool).await;

    // A box of the batch used since: undo is refused, nothing changes.
    let imported: String = sqlx::query_scalar(
        "SELECT b.id::text FROM ammo_boxes b WHERE b.ammo_type_id = $1::uuid AND b.box_no = 4",
    )
    .bind(&fmj)
    .fetch_one(&pool)
    .await
    .unwrap();
    let booked = ammo(
        &app,
        &alice,
        Method::POST,
        &format!("/boxes/{imported}/movements"),
        json!({ "reason": "given", "rounds": -5 }),
    )
    .await;
    let movement: String = booked["movements"].as_array().unwrap()[1]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let unchanged = digest(&pool, &["audit_log"]).await;
    let refused = undo(&app, &alice, &batch).await;
    refused.assert(StatusCode::CONFLICT);
    assert_eq!(refused.code(), "batch_changed");
    assert_eq!(digest(&pool, &["audit_log"]).await, unchanged);
    // Bob cannot undo it at all.
    undo(&app, &bob, &batch).await.assert(StatusCode::NOT_FOUND);
    sqlx::query("DELETE FROM ammo_movements WHERE id = $1::uuid")
        .bind(&movement)
        .execute(&pool)
        .await
        .unwrap();

    // Undone: the boxes, purchases, movements and the new product go; the numbers the
    // product that was there has given stay given, its next_box_no stays.
    undo(&app, &alice, &batch).await.assert(StatusCode::OK);
    assert_ledger(&pool).await;
    let after = digest(&pool, &["audit_log", "import_batches"]).await;
    let changed: Vec<&str> = after
        .iter()
        .zip(&before)
        .filter(|(a, b)| a != b)
        .map(|(a, _)| a.0.as_str())
        .collect();
    assert_eq!(changed, ["ammo_box_numbers", "ammo_types"]);
    let given: Vec<i32> = sqlx::query_scalar(
        "SELECT box_no FROM ammo_box_numbers WHERE ammo_type_id = $1::uuid ORDER BY box_no",
    )
    .bind(&fmj)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(given, [1, 2, 3, 4, 5]);
    // The next purchase continues after them: a number given is never given again.
    let purchase = ammo(
        &app,
        &alice,
        Method::POST,
        "/purchases",
        json!({ "date": "2026-01-01", "lines": line }),
    )
    .await;
    assert_eq!(purchase["boxes"][0]["box_no"], 6);
    assert_ledger(&pool).await;
    // The same file again: its rows are new, and the numbers the product gave are reported.
    let info = uploaded(
        &app,
        &alice,
        "doppelt.csv",
        &fixture(import_fixtures::DUPLICATE_CSV),
    )
    .await;
    let preview = step(&app, &alice, &info, "preview", &plan).await.json;
    assert_eq!(preview["counts"]["imported_before"], 0);
    assert_eq!(codes(&preview, 3), ["number_given"]);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_items_sheet_warns_and_proposes_the_accessory_category(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    // An item typed by hand with a serial number the file has too.
    let lists = Lists::of(&app, &alice).await;
    create(
        &app,
        &alice,
        json!({ "category_id": lists.firearm(), "model": "Von Hand", "serial_number": "DEMO-0001" }),
    )
    .await;
    let info = uploaded(
        &app,
        &alice,
        "inventar.csv",
        &fixture(import_fixtures::ITEMS_CSV),
    )
    .await;
    let plan = proposal(&info, 0);
    let preview = step(&app, &alice, &info, "preview", &plan).await.json;
    assert_eq!(preview["ready"], true);
    let items = import_fixtures::items();
    let row_of = |model: &str| items.iter().position(|i| i.modell == model).unwrap() + 2;
    // A date in the future: a warning, imported all the same.
    assert_eq!(codes(&preview, row_of("R 6")), ["future_date"]);
    // A serial number of the inventory, and the placeholder on several rows: hints.
    assert_eq!(codes(&preview, row_of("P 10")), ["serial_exists"]);
    for model in ["Recurve 175", "Mini 80", "P 12"] {
        assert_eq!(codes(&preview, row_of(model)), ["serial_twice"], "{model}");
    }
    assert_eq!(preview["counts"]["warnings"], 5);
    // The suppressor goes to the accessory category.
    let reply = step(&app, &alice, &info, "commit", &plan).await;
    reply.assert(StatusCode::CREATED);
    let found: (String, String, String) = sqlx::query_as(
        "SELECT c.name, s.name, k.name FROM items i
         JOIN categories c ON c.id = i.category_id JOIN subcategories s ON s.id = i.subcategory_id
         JOIN item_calibres ic ON ic.item_id = i.id JOIN calibres k ON k.id = ic.calibre_id
         WHERE i.inventory_id = $1 AND i.model = 'SD 30'",
    )
    .bind(alice.inventory)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        found,
        (
            "Zubehör".to_owned(),
            "Schalldämpfer".to_owned(),
            ".308 Winchester".to_owned()
        )
    );
    // Not assigned to a weapon: the open task "Zubehör zuordnen".
    let list = get_as("/api/v1/items", &alice.token).send(&app).await.json;
    assert_eq!(list["unassigned_accessories"], 1);
    let price: Option<i64> = sqlx::query_scalar(
        "SELECT paid_price_rappen FROM items WHERE inventory_id = $1 AND model = 'P 12'",
    )
    .bind(alice.inventory)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(price, None, "an empty price stays empty");
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn proposals_can_be_declined_and_a_dash_is_an_unknown_price(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let file = csv(&[
        ITEMS_HEADER,
        "Schusswaffe;Schalldämpfer;Muster Arms;SD 9;9mm Luger;;;;-;;",
        "Schusswaffe;Gewehr;Muster Arms;K 31;7.5x55;;;;1'200.-;;",
        "Schusswaffe;Gewehr;Muster Arms;K 32;7.5x55 GP11;;;;;;",
    ]);
    let info = uploaded(&app, &alice, "a.csv", &file).await;
    let plan = proposal(&info, 0);
    let preview = step(&app, &alice, &info, "preview", &plan).await.json;
    assert_eq!(list_value(&preview, "calibre", "75x55")["action"], "alias");
    assert_eq!(
        list_value(&preview, "subcategory", "schalldämpfer")["action"],
        "move"
    );
    // Not similar enough: created.
    assert_eq!(
        list_value(&preview, "calibre", "75x55gp11")["action"],
        "create"
    );
    let mut declined = plan.clone();
    declined["lists"] = json!([
        { "list": "subcategory", "key": "schalldämpfer", "parent_key": "schusswaffe",
          "take_proposal": false },
        { "list": "calibre", "key": "75x55", "alias": false },
    ]);
    let preview = step(&app, &alice, &info, "preview", &declined).await.json;
    assert_eq!(
        list_value(&preview, "subcategory", "schalldämpfer")["action"],
        "create"
    );
    let calibre = list_value(&preview, "calibre", "75x55");
    assert_eq!(calibre["action"], "use_existing");
    assert_eq!(calibre["existing"]["name"], "7.5x55 Swiss");
    let reply = step(&app, &alice, &info, "commit", &declined).await;
    reply.assert(StatusCode::CREATED);
    assert_eq!(reply.json["summary"]["created"]["calibre_aliases"], 0);
    assert_eq!(reply.json["summary"]["created"]["subcategories"], 1);
    let rows: Vec<(String, String, Option<i64>)> = sqlx::query_as(
        "SELECT i.model, c.name, i.paid_price_rappen FROM items i
         JOIN categories c ON c.id = i.category_id
         WHERE i.inventory_id = $1 ORDER BY i.model",
    )
    .bind(alice.inventory)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        [
            ("K 31".to_owned(), "Schusswaffe".to_owned(), Some(120_000)),
            ("K 32".to_owned(), "Schusswaffe".to_owned(), None),
            ("SD 9".to_owned(), "Schusswaffe".to_owned(), None),
        ]
    );
}
