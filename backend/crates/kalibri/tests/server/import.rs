//! Import engine (M1.11): the generated fixtures are current and are read with their sheets and
//! proposals; the preview writes nothing; the commit writes one batch, all or nothing; undo
//! removes exactly the batch and refuses when a row of it was changed or used since; rows
//! imported before are skipped; the limits refuse a file with a clear code; text that starts
//! like a formula stays text; every step but discarding and the list needs the step-up; another
//! user's, or another session's, upload and batch answer `404`; the audit log names no value.

use axum::{
    Router,
    http::{Method, StatusCode, header},
};
use base64::Engine;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{
    common::{
        CapturedLog, PASSWORD, Reply, SignedIn, TwoUsers, auth_app_with, get_as, login, request,
        two_users,
    },
    import_fixtures,
    items::{Lists, call, create, field_errors, id, list_entry},
};

pub(crate) fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/../../../testdata/import/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap_or_else(|_| panic!("testdata/import/{name}: run scripts/make-import-fixtures"))
}

pub(crate) async fn upload(app: &Router, user: &SignedIn, name: &str, bytes: &[u8]) -> Reply {
    request(Method::POST, "/api/v1/import/uploads")
        .token(&user.token)
        .json(&json!({
            "file_name": name,
            "content": base64::engine::general_purpose::STANDARD.encode(bytes),
        }))
        .send(app)
        .await
}

pub(crate) async fn uploaded(app: &Router, user: &SignedIn, name: &str, bytes: &[u8]) -> Value {
    let reply = upload(app, user, name, bytes).await;
    reply.assert(StatusCode::CREATED);
    reply.json
}

pub(crate) async fn step(
    app: &Router,
    user: &SignedIn,
    upload: &Value,
    what: &str,
    plan: &Value,
) -> Reply {
    request(
        Method::POST,
        &format!("/api/v1/import/uploads/{}/{what}", id(upload)),
    )
    .token(&user.token)
    .json(plan)
    .send(app)
    .await
}

pub(crate) async fn undo(app: &Router, user: &SignedIn, batch: &str) -> Reply {
    request(
        Method::POST,
        &format!("/api/v1/import/batches/{batch}/undo"),
    )
    .token(&user.token)
    .send(app)
    .await
}

/// The plan the wizard proposes for one sheet of an upload: its header row and the fields of
/// its headers.
pub(crate) fn proposal(upload: &Value, sheet: usize) -> Value {
    let info = &upload["sheets"][sheet];
    let columns: Vec<Value> = info["headers"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|h| !h["field"].is_null())
        .map(|h| json!({ "column": h["column"], "field": h["field"] }))
        .collect();
    json!({
        "sheets": [{
            "sheet": sheet,
            "kind": info["kind"],
            "header_row": info["header_row"],
            "columns": columns,
        }]
    })
}

/// A fingerprint of every table but the sessions (a request moves `last_seen_at`) and those
/// named: equal digests are equal contents.
pub(crate) async fn digest(pool: &PgPool, except: &[&str]) -> Vec<(String, String)> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.tables
         WHERE table_schema = 'public' AND table_type = 'BASE TABLE'
           AND table_name NOT IN ('_sqlx_migrations', 'sessions')
         ORDER BY table_name",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let mut found = Vec::new();
    for table in tables {
        if except.contains(&table.as_str()) {
            continue;
        }
        // The names come from the catalogue.
        let hash: String = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT md5(coalesce(string_agg(t::text, '|' ORDER BY t::text), '')) FROM {table} t"
        )))
        .fetch_one(pool)
        .await
        .unwrap();
        found.push((table, hash));
    }
    found
}

pub(crate) async fn count(pool: &PgPool, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

pub(crate) fn csv(lines: &[&str]) -> Vec<u8> {
    let mut text = lines.join("\r\n");
    text.push_str("\r\n");
    text.into_bytes()
}

pub(crate) const ITEMS_HEADER: &str = "Art;Unterklasse;Hersteller;Modell;Kaliber;Seriennummer;Beschreibung;Kaufdatum;Preis;Kaufort;Link";

#[test]
fn the_committed_fixtures_are_current() {
    use kalibri::import::{LIMITS, read::read};
    for (name, made) in import_fixtures::all() {
        let committed = read(&fixture(name), &LIMITS).unwrap();
        let made = read(&made, &LIMITS).unwrap();
        assert_eq!(committed.file_type, made.file_type, "{name}");
        assert_eq!(committed.sheets.len(), made.sheets.len(), "{name}");
        for (old, new) in committed.sheets.iter().zip(&made.sheets) {
            assert_eq!(old.name, new.name, "{name}");
            assert!(
                old.rows == new.rows,
                "testdata/import/{name}, sheet {}: run scripts/make-import-fixtures",
                new.name
            );
        }
    }
    // The size of the real file.
    let book = read(&fixture(import_fixtures::WORKBOOK), &LIMITS).unwrap();
    let rows: Vec<(&str, usize)> = book
        .sheets
        .iter()
        .map(|sheet| (sheet.name.as_str(), sheet.rows.len()))
        .collect();
    assert_eq!(
        rows,
        [
            ("Weapons & Tools", 3 + 40),
            ("Amunation", 1 + 270),
            ("Waffen Verbrauch", 1 + 120),
            ("Abrechnung", 3)
        ]
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn an_upload_lists_its_sheets_with_the_proposals(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let reply = upload(
        &app,
        &alice,
        "C:\\Daten\\kalibri-beispiel.xlsx",
        &fixture(import_fixtures::WORKBOOK),
    )
    .await;
    reply.assert(StatusCode::CREATED);
    assert_eq!(reply.headers[header::CACHE_CONTROL], "no-store");
    let info = reply.json;
    assert_eq!(info["file_name"], "kalibri-beispiel.xlsx");
    assert_eq!(info["file_type"], "xlsx");
    assert_eq!(info["idle_seconds"], 1800);
    let sheets: Vec<(&str, &Value, &Value, &Value)> = info["sheets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["name"].as_str().unwrap(),
                &s["kind"],
                &s["header_row"],
                &s["rows"],
            )
        })
        .collect();
    assert_eq!(
        sheets,
        [
            ("Weapons & Tools", &json!("items"), &json!(3), &json!(43)),
            ("Amunation", &json!("ammo"), &json!(1), &json!(271)),
            // The usage sheet is recognised (M2.7); the settlement sheet is skipped.
            (
                "Waffen Verbrauch",
                &json!("sessions"),
                &json!(1),
                &json!(121)
            ),
            ("Abrechnung", &Value::Null, &json!(1), &json!(3)),
        ]
    );
    let fields: Vec<&Value> = info["sheets"][0]["headers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| &h["field"])
        .collect();
    assert_eq!(
        fields,
        [
            "category",
            "subcategory",
            "manufacturer",
            "model",
            "calibre",
            "serial_number",
            "description",
            "purchase_date",
            "paid_price",
            "vendor",
            "url"
        ]
    );
    // The upload is no write: only the audit entry, without the file name.
    assert_eq!(count(&pool, "SELECT count(*) FROM import_batches").await, 0);
    let details: Value =
        sqlx::query_scalar("SELECT details FROM audit_log WHERE action = 'import_uploaded'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(details, json!({ "file_type": "xlsx", "sheets": 4 }));
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_preview_writes_nothing(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let info = uploaded(&app, &alice, "b.xlsx", &fixture(import_fixtures::WORKBOOK)).await;
    let before = digest(&pool, &[]).await;
    let plan = proposal(&info, 0);
    let reply = step(&app, &alice, &info, "preview", &plan).await;
    reply.assert(StatusCode::OK);
    let preview = reply.json;
    assert_eq!(preview["ready"], true);
    assert_eq!(preview["counts"]["new"], 40);
    assert_eq!(preview["counts"]["errors"], 0);
    // What the commit would create, and nothing of it is there.
    let created: Vec<(&str, &str)> = preview["lists"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["action"] == "create")
        .map(|v| (v["list"].as_str().unwrap(), v["name"].as_str().unwrap()))
        .collect();
    assert!(created.contains(&("manufacturer", "Muster Arms")));
    assert!(!created.contains(&("manufacturer", "MUSTER ARMS")));
    // A suppressor under "Schusswaffe" is proposed for the accessory category (R-19).
    let suppressor = preview["lists"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["list"] == "subcategory" && v["key"] == "schalldämpfer")
        .unwrap();
    assert_eq!(suppressor["action"], "move");
    assert_eq!(suppressor["parent_key"], "schusswaffe");
    assert_eq!(suppressor["category"]["name"], "Zubehör");
    assert_eq!(suppressor["existing"]["name"], "Schalldämpfer");
    assert!(created.contains(&("calibre", "6.5x55 SE")));
    // "9mm Para" is an alias of the starting calibre "9mm Luger".
    let para = preview["lists"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["list"] == "calibre" && v["key"] == "9mmpara")
        .unwrap();
    assert_eq!(para["action"], "use_existing");
    assert_eq!(para["existing"]["name"], "9mm Luger");
    // No class A value in the preview: only that there is one.
    let text = preview.to_string();
    assert!(!text.contains("DEMO-0001"));
    let first = &preview["sheets"][0]["rows"][0];
    assert_eq!(first["row"], 4);
    assert_eq!(first["sensitive"], json!(["serial_number"]));
    assert_eq!(first["values"]["model"], "P 10");
    assert_eq!(first["values"]["purchase_date"], "2019-04-12");
    // Previews with errors, refused plans and other choices write nothing either.
    let mut wrong_header = plan.clone();
    wrong_header["sheets"][0]["header_row"] = json!(1);
    let reply = step(&app, &alice, &info, "preview", &wrong_header).await;
    reply.assert(StatusCode::OK);
    assert_eq!(reply.json["ready"], false);
    assert_eq!(reply.json["sheets"][0]["rows"][0]["status"], "error");
    let mut refused = plan.clone();
    refused["sheets"][0]["columns"] = json!([]);
    assert_eq!(
        field_errors(&step(&app, &alice, &info, "preview", &refused).await),
        ["sheets[0].columns:required"]
    );
    let mut excluded = plan.clone();
    excluded["sheets"][0]["exclude_rows"] = json!([4, 5, 6]);
    let reply = step(&app, &alice, &info, "preview", &excluded).await;
    assert_eq!(reply.json["counts"]["excluded"], 3);
    assert_eq!(digest(&pool, &[]).await, before);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_commit_writes_one_batch_and_undo_removes_exactly_it(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    // A row typed by hand before: it stays.
    let mine = create(
        &app,
        &alice,
        json!({ "category_id": lists.firearm(), "model": "Von Hand", "label": "H1" }),
    )
    .await;
    let info = uploaded(&app, &alice, "b.xlsx", &fixture(import_fixtures::WORKBOOK)).await;
    let before = digest(&pool, &["audit_log", "import_batches"]).await;
    let log = CapturedLog::start();
    let reply = step(&app, &alice, &info, "commit", &proposal(&info, 0)).await;
    reply.assert(StatusCode::CREATED);
    let batch = reply.json;
    assert_eq!(batch["file_name"], "b.xlsx");
    assert!(batch["undone_at"].is_null());
    assert_eq!(batch["summary"]["sheets"][0]["counts"]["new"], 40);
    assert_eq!(batch["summary"]["created"]["items"], 40);
    let rows = import_fixtures::items();
    let mut makers: Vec<String> = rows.iter().map(|r| r.hersteller.to_lowercase()).collect();
    makers.sort_unstable();
    makers.dedup();
    assert_eq!(batch["summary"]["created"]["manufacturers"], makers.len());
    assert_eq!(batch["summary"]["created"]["calibres"], 1);
    assert!(!log.text().contains("DEMO-"), "a value in the log");

    let scope = alice.inventory;
    let one = |sql: &'static str| {
        let pool = pool.clone();
        async move {
            let found: i64 = sqlx::query_scalar(sql)
                .bind(scope)
                .fetch_one(&pool)
                .await
                .unwrap();
            usize::try_from(found).unwrap()
        }
    };
    assert_eq!(
        one("SELECT count(*) FROM items WHERE inventory_id = $1 AND import_batch_id IS NOT NULL")
            .await,
        40
    );
    // Both spellings of a maker are one entry, spelled as in the first row.
    assert_eq!(
        one(
            "SELECT count(*) FROM manufacturers WHERE inventory_id = $1 AND name_key = 'musterarms'"
        )
        .await,
        1
    );
    assert_eq!(
        one(
            "SELECT count(*) FROM items i JOIN manufacturers m ON m.id = i.manufacturer_id
             WHERE i.inventory_id = $1 AND m.name = 'Muster Arms'"
        )
        .await,
        rows.iter()
            .filter(|r| r.hersteller.eq_ignore_ascii_case("Muster Arms"))
            .count()
    );
    // Text that starts like a formula is stored as it is.
    assert_eq!(
        one("SELECT count(*) FROM items WHERE inventory_id = $1
             AND description = '=Geschenk von Person 1'")
        .await,
        1
    );
    // Serial numbers are sealed, also the placeholder some rows have.
    assert_eq!(
        one("SELECT count(*) FROM items WHERE inventory_id = $1 AND serial_number_enc IS NOT NULL")
            .await,
        rows.iter().filter(|r| !r.serial.is_empty()).count()
    );
    let p10: String =
        sqlx::query_scalar("SELECT id::text FROM items WHERE inventory_id = $1 AND model = 'P 10'")
            .bind(scope)
            .fetch_one(&pool)
            .await
            .unwrap();
    let revealed = call(
        &app,
        &alice,
        Method::GET,
        &format!("/{p10}/sensitive"),
        Value::Null,
    )
    .await;
    assert_eq!(revealed.json["serial_number"]["value"], "DEMO-0001");
    let detail = call(&app, &alice, Method::GET, &format!("/{p10}"), Value::Null).await;
    assert_eq!(detail.json["paid_price_rappen"], 89_000);
    assert_eq!(detail.json["purchase_date"], "2019-04-12");
    assert_eq!(
        detail.json["calibre_ids"],
        json!([lists.id("calibres", "9mm Luger")])
    );
    // The upload went with the commit.
    step(&app, &alice, &info, "preview", &proposal(&info, 0))
        .await
        .assert(StatusCode::NOT_FOUND);

    // The list of batches, then undo.
    let list = get_as("/api/v1/import/batches", &alice.token)
        .send(&app)
        .await;
    assert_eq!(list.json.as_array().unwrap().len(), 1);
    let reply = undo(&app, &alice, &id(&batch)).await;
    reply.assert(StatusCode::OK);
    assert!(reply.json["undone_at"].is_string());
    assert_eq!(
        digest(&pool, &["audit_log", "import_batches"]).await,
        before
    );
    call(
        &app,
        &alice,
        Method::GET,
        &format!("/{}", id(&mine)),
        Value::Null,
    )
    .await
    .assert(StatusCode::OK);
    let again = undo(&app, &alice, &id(&batch)).await;
    again.assert(StatusCode::CONFLICT);
    assert_eq!(again.code(), "already_undone");

    let actions: Vec<(String, Value)> = sqlx::query_as(
        "SELECT action, details FROM audit_log
         WHERE action IN ('data_imported', 'import_undone') ORDER BY at, id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(actions.len(), 2);
    assert_eq!(actions[0].0, "data_imported");
    assert_eq!(actions[0].1["new"], 40);
    assert_eq!(actions[0].1["kinds"], json!(["items"]));
    assert_eq!(actions[1].0, "import_undone");
    let whole_log: String = sqlx::query_scalar(
        "SELECT string_agg(details::text || coalesce(target, ''), ' ') FROM audit_log",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!whole_log.contains("DEMO-"));
    assert!(!whole_log.contains("b.xlsx"));
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_commit_is_all_or_nothing(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let info = uploaded(&app, &alice, "b.xlsx", &fixture(import_fixtures::WORKBOOK)).await;
    // The 31st item of a batch fails, after its new list entries and 30 items were written.
    sqlx::raw_sql(
        "CREATE FUNCTION fail_import() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
           IF (SELECT count(*) FROM items WHERE import_batch_id = NEW.import_batch_id) >= 30 THEN
             RAISE EXCEPTION 'made to fail';
           END IF;
           RETURN NEW;
         END $$;
         CREATE TRIGGER fail_import BEFORE INSERT ON items FOR EACH ROW
           WHEN (NEW.import_batch_id IS NOT NULL) EXECUTE FUNCTION fail_import();",
    )
    .execute(&pool)
    .await
    .unwrap();
    let before = digest(&pool, &[]).await;
    let reply = step(&app, &alice, &info, "commit", &proposal(&info, 0)).await;
    reply.assert(StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        digest(&pool, &[]).await,
        before,
        "a failed commit wrote something"
    );
    // The upload is still there; without the failure the same commit runs.
    sqlx::raw_sql("DROP TRIGGER fail_import ON items")
        .execute(&pool)
        .await
        .unwrap();
    step(&app, &alice, &info, "commit", &proposal(&info, 0))
        .await
        .assert(StatusCode::CREATED);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM items WHERE import_batch_id IS NOT NULL"
        )
        .await,
        40
    );
    // A row with an error blocks the commit, and nothing is written.
    let info = uploaded(
        &app,
        &alice,
        "x.csv",
        &csv(&[ITEMS_HEADER, "Messer;;;;;;;;;;", "Messer;;;Neu;;;;;;;"]),
    )
    .await;
    let before = digest(&pool, &[]).await;
    let reply = step(&app, &alice, &info, "commit", &proposal(&info, 0)).await;
    assert_eq!(field_errors(&reply), ["rows:errors"]);
    assert_eq!(digest(&pool, &[]).await, before);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn undo_is_refused_when_a_row_was_changed_or_used_since(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let file = csv(&[
        ITEMS_HEADER,
        "Messer;Fixed Blade;Klinge Demo;Jagd 1;;;;;;Neuer Laden;",
        "Messer;Fixed Blade;Klinge Demo;Jagd 2;;;;;;;",
    ]);
    // An item of the batch changed since (moved to the trash).
    let info = uploaded(&app, &alice, "a.csv", &file).await;
    let reply = step(&app, &alice, &info, "commit", &proposal(&info, 0)).await;
    reply.assert(StatusCode::CREATED);
    let batch = id(&reply.json);
    let jagd: String = sqlx::query_scalar("SELECT id::text FROM items WHERE model = 'Jagd 1'")
        .fetch_one(&pool)
        .await
        .unwrap();
    call(
        &app,
        &alice,
        Method::DELETE,
        &format!("/{jagd}"),
        Value::Null,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    let before = digest(&pool, &["audit_log"]).await;
    let refused = undo(&app, &alice, &batch).await;
    refused.assert(StatusCode::CONFLICT);
    assert_eq!(refused.code(), "batch_changed");
    assert_eq!(digest(&pool, &["audit_log"]).await, before);
    // Restored, the item is still changed (its version): undo stays refused.
    call(
        &app,
        &alice,
        Method::POST,
        &format!("/{jagd}/restore"),
        Value::Null,
    )
    .await
    .assert(StatusCode::OK);
    assert_eq!(undo(&app, &alice, &batch).await.code(), "batch_changed");

    // A list entry of the batch used by an item typed by hand.
    let info = uploaded(
        &app,
        &alice,
        "b.csv",
        &csv(&[
            ITEMS_HEADER,
            "Messer;Fixed Blade;Klinge Zwei;Jagd 3;;;;;;Laden Zwei;",
        ]),
    )
    .await;
    let reply = step(&app, &alice, &info, "commit", &proposal(&info, 0)).await;
    reply.assert(StatusCode::CREATED);
    let batch = id(&reply.json);
    let maker: String = sqlx::query_scalar(
        "SELECT id::text FROM manufacturers WHERE name = 'Klinge Zwei' AND import_batch_id = $1::uuid",
    )
    .bind(&batch)
    .fetch_one(&pool)
    .await
    .unwrap();
    let by_hand = create(
        &app,
        &alice,
        json!({ "category_id": lists.id("categories", "Messer"), "model": "Eigenes",
                "manufacturer_id": maker }),
    )
    .await;
    let before = digest(&pool, &["audit_log"]).await;
    assert_eq!(undo(&app, &alice, &batch).await.code(), "batch_changed");
    assert_eq!(digest(&pool, &["audit_log"]).await, before);
    // Without that item the batch goes, exactly.
    sqlx::query("DELETE FROM items WHERE id = $1::uuid")
        .bind(id(&by_hand))
        .execute(&pool)
        .await
        .unwrap();
    let before_b = count(&pool, "SELECT count(*) FROM items").await;
    undo(&app, &alice, &batch).await.assert(StatusCode::OK);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM items").await,
        before_b - 1
    );
    for gone in [
        "SELECT count(*) FROM vendors WHERE name = 'Laden Zwei'",
        "SELECT count(*) FROM manufacturers WHERE name = 'Klinge Zwei'",
        "SELECT count(*) FROM items WHERE model = 'Jagd 3'",
    ] {
        assert_eq!(count(&pool, gone).await, 0, "{gone}");
    }
    let rows_left: i64 =
        sqlx::query_scalar("SELECT count(*) FROM import_rows WHERE batch_id = $1::uuid")
            .bind(&batch)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(rows_left, 0);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn rows_imported_before_are_skipped(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let file = fixture(import_fixtures::ITEMS_CSV);
    let info = uploaded(&app, &alice, "inventar.csv", &file).await;
    assert_eq!(info["file_type"], "csv");
    assert_eq!(info["sheets"][0]["header_row"], 1);
    let first = step(&app, &alice, &info, "commit", &proposal(&info, 0)).await;
    first.assert(StatusCode::CREATED);
    assert_eq!(first.json["summary"]["created"]["items"], 40);

    // The same file again: every row was imported before; nothing to import.
    let info = uploaded(&app, &alice, "inventar.csv", &file).await;
    let preview = step(&app, &alice, &info, "preview", &proposal(&info, 0)).await;
    assert_eq!(preview.json["counts"]["imported_before"], 40);
    assert_eq!(preview.json["counts"]["new"], 0);
    assert_eq!(preview.json["ready"], false);
    assert_eq!(preview.json["lists"], json!([]));
    let reply = step(&app, &alice, &info, "commit", &proposal(&info, 0)).await;
    assert_eq!(field_errors(&reply), ["rows:nothing_to_import"]);

    // One row changed, one added, the columns in another order: two new rows.
    let text = encoding_rs::WINDOWS_1252.decode(&file).0.into_owned();
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    lines[1] = lines[1].replace("mit 3x Magazin", "mit 4x Magazin");
    lines.push("Werkzeug;Multitool;Demo Tools;Zange 999;;;;;;;".to_owned());
    let reordered: Vec<String> = lines
        .iter()
        .map(|line| {
            let mut cells: Vec<&str> = line.split(';').collect();
            cells.rotate_left(3);
            cells.join(";")
        })
        .collect();
    let changed = reordered.join("\r\n").into_bytes();
    let info = uploaded(&app, &alice, "inventar-2.csv", &changed).await;
    let preview = step(&app, &alice, &info, "preview", &proposal(&info, 0)).await;
    assert_eq!(
        preview.json["counts"]["new"], 2,
        "{}",
        preview.json["counts"]
    );
    assert_eq!(preview.json["counts"]["imported_before"], 39);
    let second = step(&app, &alice, &info, "commit", &proposal(&info, 0)).await;
    second.assert(StatusCode::CREATED);
    assert_eq!(second.json["summary"]["created"]["items"], 2);
    assert_eq!(count(&pool, "SELECT count(*) FROM items").await, 42);

    // The second batch uses entries of the first: the first goes only after the second.
    assert_eq!(
        undo(&app, &alice, &id(&first.json)).await.code(),
        "batch_changed"
    );
    undo(&app, &alice, &id(&second.json))
        .await
        .assert(StatusCode::OK);
    undo(&app, &alice, &id(&first.json))
        .await
        .assert(StatusCode::OK);
    // Undone, its rows are new again.
    let info = uploaded(&app, &alice, "inventar.csv", &file).await;
    let preview = step(&app, &alice, &info, "preview", &proposal(&info, 0)).await;
    assert_eq!(preview.json["counts"]["new"], 40);
    assert_eq!(preview.json["counts"]["imported_before"], 0);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_file_beyond_a_limit_is_refused_with_its_code(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let refused = |bytes: Vec<u8>| {
        let (app, alice) = (app.clone(), &alice);
        async move { field_errors(&upload(&app, alice, "x.csv", &bytes).await) }
    };
    let mut rows = vec!["Modell".to_owned()];
    rows.extend((0..20_000).map(|n| format!("M {n}")));
    assert_eq!(
        refused(rows.join("\n").into_bytes()).await,
        ["file:too_many_rows"]
    );
    rows.pop();
    upload(&app, &alice, "x.csv", rows.join("\n").as_bytes())
        .await
        .assert(StatusCode::CREATED);
    let wide = (0..101)
        .map(|n| format!("c{n}"))
        .collect::<Vec<_>>()
        .join(";");
    assert_eq!(refused(wide.into_bytes()).await, ["file:too_many_columns"]);
    assert_eq!(
        refused(format!("Modell\n{}\n", "x".repeat(5001)).into_bytes()).await,
        ["file:cell_too_long"]
    );
    assert_eq!(
        refused(vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0, 0]).await,
        ["file:unsupported_type"]
    );
    assert_eq!(refused(Vec::new()).await, ["file:empty"]);
    // Above 10 MiB, but within the body: the file is too large.
    let mut big = b"Modell\n".to_vec();
    big.resize(10 * 1024 * 1024 + 1, b'x');
    assert_eq!(refused(big).await, ["file:too_large"]);
    // A body above its limit does not reach the route.
    let huge = upload(&app, &alice, "x.csv", &vec![b'x'; 11 * 1024 * 1024]).await;
    huge.assert(StatusCode::PAYLOAD_TOO_LARGE);
    let reply = request(Method::POST, "/api/v1/import/uploads")
        .token(&alice.token)
        .json(&json!({ "file_name": "x.csv", "content": "not base64!" }))
        .send(&app)
        .await;
    assert_eq!(field_errors(&reply), ["content:invalid"]);
    // Other routes keep the small body limit.
    let big_plan = json!({ "sheets": [], "lists": [], "x": "y".repeat(70 * 1024) });
    let reply = request(
        Method::POST,
        "/api/v1/import/uploads/00000000-0000-0000-0000-000000000000/preview",
    )
    .token(&alice.token)
    .json(&big_plan)
    .send(&app)
    .await;
    reply.assert(StatusCode::PAYLOAD_TOO_LARGE);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn text_that_starts_like_a_formula_stays_text(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let file = csv(&[
        ITEMS_HEADER,
        "Messer;;;=1+1;;;@SUM(A1);;;;",
        "Messer;;;\"=HYPERLINK(\"\"http://x\"\")\";;;+41 00;;;;",
        "Messer;;;-2;;;;;;;",
    ]);
    let info = uploaded(&app, &alice, "f.csv", &file).await;
    step(&app, &alice, &info, "commit", &proposal(&info, 0))
        .await
        .assert(StatusCode::CREATED);
    let rows: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT model, description FROM items ORDER BY model")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        rows,
        [
            ("-2".to_owned(), None),
            ("=1+1".to_owned(), Some("@SUM(A1)".to_owned())),
            (
                "=HYPERLINK(\"http://x\")".to_owned(),
                Some("+41 00".to_owned())
            ),
        ]
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn every_step_but_discarding_and_the_list_needs_the_step_up(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let file = csv(&[ITEMS_HEADER, "Messer;;;Jagd;;;;;;;"]);
    let info = uploaded(&app, &alice, "a.csv", &file).await;
    let batch = step(&app, &alice, &info, "commit", &proposal(&info, 0)).await;
    let batch = id(&batch.json);
    let info = uploaded(&app, &alice, "a.csv", &file).await;
    sqlx::query("UPDATE sessions SET authenticated_at = now() - interval '11 minutes'")
        .execute(&pool)
        .await
        .unwrap();
    let plan = proposal(&info, 0);
    for reply in [
        upload(&app, &alice, "a.csv", &file).await,
        step(&app, &alice, &info, "preview", &plan).await,
        step(&app, &alice, &info, "commit", &plan).await,
        undo(&app, &alice, &batch).await,
    ] {
        reply.assert(StatusCode::FORBIDDEN);
        assert_eq!(reply.code(), "step_up_required");
    }
    get_as("/api/v1/import/batches", &alice.token)
        .send(&app)
        .await
        .assert(StatusCode::OK);
    request(
        Method::DELETE,
        &format!("/api/v1/import/uploads/{}", id(&info)),
    )
    .token(&alice.token)
    .send(&app)
    .await
    .assert(StatusCode::NO_CONTENT);
    assert_eq!(count(&pool, "SELECT count(*) FROM items").await, 1);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn another_users_or_sessions_upload_and_batch_answer_404(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool.clone()).await;
    let file = csv(&[ITEMS_HEADER, "Messer;;Klinge Demo;Jagd;;;;;;;"]);
    let info = uploaded(&app, &alice, "a.csv", &file).await;
    let plan = proposal(&info, 0);
    let unknown = step(
        &app,
        &bob,
        &json!({ "id": uuid::Uuid::now_v7() }),
        "preview",
        &plan,
    )
    .await;
    unknown.assert(StatusCode::NOT_FOUND);
    for what in ["preview", "commit"] {
        let reply = step(&app, &bob, &info, what, &plan).await;
        reply.assert(StatusCode::NOT_FOUND);
        assert_eq!(reply.json["title"], unknown.json["title"]);
    }
    let discard = |user: &SignedIn| {
        request(
            Method::DELETE,
            &format!("/api/v1/import/uploads/{}", id(&info)),
        )
        .token(&user.token)
    };
    discard(&bob).send(&app).await.assert(StatusCode::NOT_FOUND);
    // Alice in another session (another device) does not see the upload either.
    let other_session = SignedIn {
        token: login(&app, "alice", PASSWORD).await,
        ..alice
    };
    step(&app, &other_session, &info, "preview", &plan)
        .await
        .assert(StatusCode::NOT_FOUND);
    discard(&other_session)
        .send(&app)
        .await
        .assert(StatusCode::NOT_FOUND);

    let batch = step(&app, &alice, &info, "commit", &plan).await;
    batch.assert(StatusCode::CREATED);
    let batch = id(&batch.json);
    undo(&app, &bob, &batch).await.assert(StatusCode::NOT_FOUND);
    let his = get_as("/api/v1/import/batches", &bob.token)
        .send(&app)
        .await;
    assert_eq!(his.json, json!([]));
    // Her list entry named in his choices.
    let her_maker: String = sqlx::query_scalar(
        "SELECT id::text FROM manufacturers WHERE inventory_id = $1 AND name = 'Klinge Demo'",
    )
    .bind(alice.inventory)
    .fetch_one(&pool)
    .await
    .unwrap();
    let info = uploaded(&app, &bob, "b.csv", &file).await;
    let mut choice = proposal(&info, 0);
    choice["lists"] = json!([{ "list": "manufacturer", "key": "klingedemo", "use_id": her_maker }]);
    for what in ["preview", "commit"] {
        step(&app, &bob, &info, what, &choice)
            .await
            .assert(StatusCode::NOT_FOUND);
    }
    // His own entry chosen instead is used.
    let his_maker = list_entry(
        &app,
        &bob,
        "manufacturers",
        json!({ "name": "Andere Klinge" }),
    )
    .await;
    choice["lists"][0]["use_id"] = json!(his_maker);
    let preview = step(&app, &bob, &info, "preview", &choice).await;
    assert_eq!(
        preview.json["lists"][1]["existing"]["name"],
        "Andere Klinge"
    );
    step(&app, &bob, &info, "commit", &choice)
        .await
        .assert(StatusCode::CREATED);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM manufacturers WHERE name = 'Klinge Demo'"
        )
        .await,
        1
    );
    undo(&app, &alice, &batch).await.assert(StatusCode::OK);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_closed_data_key_refuses_the_import(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    // The data key is made with the first class A value.
    let lists = Lists::of(&app, &alice).await;
    create(
        &app,
        &alice,
        json!({ "category_id": lists.firearm(), "model": "M", "serial_number": "DEMO-9" }),
    )
    .await;
    let closed = auth_app_with(
        pool,
        &[("DATA_KEY", "a2FsaWJyaS1URVNULWFub3RoZXIta2V5LWZpbGUtMSE=")],
    );
    let alice = SignedIn {
        token: login(&closed, "alice", PASSWORD).await,
        ..alice
    };
    let reply = upload(&closed, &alice, "a.csv", &csv(&[ITEMS_HEADER])).await;
    reply.assert(StatusCode::CONFLICT);
    assert_eq!(reply.code(), "data_key_unavailable");
}

/// Undo deletes from every table a batch writes to: a table that gets `import_batch_id` must
/// be added to `db::import::BATCH_TABLES` and to `db::import::undo`. Every reference to a batch
/// is of the same inventory.
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn every_table_with_an_import_batch_is_undone(pool: PgPool) {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.columns
         WHERE table_schema = 'public' AND column_name = 'import_batch_id' ORDER BY 1",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let mut known: Vec<&str> = kalibri::db::import::BATCH_TABLES.to_vec();
    known.sort_unstable();
    assert_eq!(tables, known);
    let references: Vec<(String, i32)> = sqlx::query_as(
        "SELECT conrelid::regclass::text, cardinality(conkey)
         FROM pg_constraint WHERE contype = 'f' AND confrelid = 'import_batches'::regclass
         ORDER BY 1",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(references.len(), known.len() + 1);
    for (table, columns) in references {
        assert_eq!(columns, 2, "{table}: (…, inventory_id)");
    }
}
