//! Items (M1.5): create, read and update with `version`, validation, optional fields, the class
//! A fields (sealed, never in lists, details or logs, revealed one item at a time and at most 30
//! times a minute), the duplicate hint through the keyed hash, a closed data key, disposal and
//! its undo, totals without borrowed and disposed items, the trash, list merges that move items,
//! and another inventory answering `404` on every route.

use std::time::Duration;

use axum::{
    Router,
    http::{Method, StatusCode, header},
};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::common::{
    CapturedLog, Hashing, PASSWORD, Reply, SignedIn, TwoUsers, audit_actions, auth_app_with,
    auth_state, create_user, get_as, login, request, two_users,
};

/// Another key file than the tests' `DATA_KEY` (base64 of `kalibri-TEST-another-key-file-1!`).
const OTHER_DATA_KEY: &str = "a2FsaWJyaS1URVNULWFub3RoZXIta2V5LWZpbGUtMSE=";

/// Made-up class A values; none may ever show up outside `/sensitive`.
const SERIAL: &str = "DEMO-SN-4711";
const NOTES: &str = "DEMO private note\nsecond line";
const LENDER: &str = "DEMO Lender Club";
const BUYER: &str = "DEMO Buyer";
const REMARK: &str = "DEMO disposal remark";

pub(crate) async fn call(
    app: &Router,
    user: &SignedIn,
    method: Method,
    path: &str,
    body: Value,
) -> Reply {
    let mut call = request(method.clone(), &format!("/api/v1/items{path}")).token(&user.token);
    if !body.is_null() {
        call = call.json(&body);
    }
    call.send(app).await
}

pub(crate) async fn get(app: &Router, user: &SignedIn, path: &str) -> Reply {
    call(app, user, Method::GET, path, Value::Null).await
}

pub(crate) async fn create(app: &Router, user: &SignedIn, body: Value) -> Value {
    let reply = call(app, user, Method::POST, "", body).await;
    reply.assert(StatusCode::CREATED);
    reply.json
}

pub(crate) fn id(entry: &Value) -> String {
    entry["id"].as_str().expect("an id").to_owned()
}

/// The IDs of the starting lists of a user, by name.
pub(crate) struct Lists(Value);

impl Lists {
    pub(crate) async fn of(app: &Router, user: &SignedIn) -> Self {
        let reply = get_as("/api/v1/lists", &user.token).send(app).await;
        reply.assert(StatusCode::OK);
        Self(reply.json)
    }

    pub(crate) fn id(&self, list: &str, name: &str) -> String {
        self.0[list]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["name"] == name)
            .map_or_else(|| panic!("{name} in {list}"), id)
    }

    pub(crate) fn firearm(&self) -> String {
        self.id("categories", "Schusswaffe")
    }
}

pub(crate) async fn list_entry(app: &Router, user: &SignedIn, list: &str, body: Value) -> String {
    let reply = request(Method::POST, &format!("/api/v1/lists/{list}"))
        .token(&user.token)
        .json(&body)
        .send(app)
        .await;
    reply.assert(StatusCode::CREATED);
    id(&reply.json)
}

pub(crate) fn ids(value: &Value) -> Vec<String> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            v.as_str()
                .unwrap_or_else(|| v["id"].as_str().unwrap())
                .to_owned()
        })
        .collect()
}

pub(crate) fn field_errors(reply: &Reply) -> Vec<String> {
    reply.assert(StatusCode::UNPROCESSABLE_ENTITY);
    reply.json["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            format!(
                "{}:{}",
                e["field"].as_str().unwrap(),
                e["code"].as_str().unwrap()
            )
        })
        .collect()
}

/// The whole item as an update sends it, from the item as read.
pub(crate) fn as_input(item: &Value) -> Value {
    let mut input = json!({});
    for key in [
        "category_id",
        "subcategory_id",
        "manufacturer_id",
        "model",
        "description",
        "label",
        "quantity",
        "calibre_ids",
        "ownership",
        "list_price_rappen",
        "paid_price_rappen",
        "purchase_date",
        "vendor_id",
        "purchase_url",
        "article_no",
        "condition",
        "round_count_start",
        "history_unknown",
        "prep_rate_rappen",
        "version",
    ] {
        input[key] = item[key].clone();
    }
    input
}

/// Raw bytes of a column of `items`, to look for a value in clear.
async fn raw(pool: &PgPool, item: &str, column: &str) -> Option<Vec<u8>> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT {column} FROM items WHERE id = $1::uuid"
    )))
    .bind(item)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn an_item_is_created_read_and_updated_with_its_version(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let maker = list_entry(
        &app,
        &alice,
        "manufacturers",
        json!({ "name": "Demo Arms" }),
    )
    .await;
    let shop = list_entry(
        &app,
        &alice,
        "vendors",
        json!({ "name": "Demo Shop", "kind": "shop" }),
    )
    .await;
    let luger = lists.id("calibres", "9mm Luger");
    let short = lists.id("calibres", ".380 ACP");

    // Only Art and model are required (R-18).
    let minimal = create(
        &app,
        &alice,
        json!({ "category_id": lists.id("categories", "Messer"), "model": "Demo Knife" }),
    )
    .await;
    for (key, expected) in [
        ("kind", json!("blade")),
        ("quantity", json!(1)),
        ("ownership", json!("own")),
        ("status", json!("active")),
        ("round_count_start", json!(0)),
        ("history_unknown", json!(false)),
        ("has_serial_number", json!(false)),
        ("has_notes", json!(false)),
        ("has_lender", json!(false)),
        ("calibre_ids", json!([])),
        ("serial_duplicates", json!([])),
        ("version", json!(1)),
    ] {
        assert_eq!(minimal[key], expected, "{key}");
    }
    for key in [
        "subcategory_id",
        "manufacturer_id",
        "description",
        "label",
        "paid_price_rappen",
        "purchase_date",
        "vendor_id",
        "purchase_url",
        "condition",
        "prep_rate_rappen",
        "disposal",
        "deleted_at",
    ] {
        assert!(minimal[key].is_null(), "{key}");
    }

    let full = json!({
        "category_id": lists.firearm(),
        "subcategory_id": lists.id("subcategories", "Pistole"),
        "manufacturer_id": maker,
        "model": "  Demo P1  ",
        "description": "Line one\r\nline two",
        "label": "W-001",
        "quantity": 2,
        "calibre_ids": [short, luger, short],
        "list_price_rappen": 129_000,
        "paid_price_rappen": 119_050,
        "purchase_date": "2026-03-01",
        "vendor_id": shop,
        "purchase_url": "https://shop.example.org/p1",
        "article_no": "A-1",
        "condition": "used",
        "round_count_start": 1500,
        "history_unknown": true,
        "prep_rate_rappen": 1500,
        "serial_number": SERIAL,
    });
    let item = create(&app, &alice, full).await;
    assert_eq!(item["model"], "Demo P1");
    assert_eq!(item["description"], "Line one\nline two");
    assert_eq!(
        item["calibre_ids"],
        json!([short, luger]),
        "the first is primary, twice is once"
    );
    assert_eq!(item["purchase_date"], "2026-03-01");
    assert_eq!(item["kind"], "shooting");
    assert_eq!(item["has_serial_number"], true);
    let path = format!("/{}", id(&item));
    let read = get(&app, &alice, &path).await;
    read.assert(StatusCode::OK);
    assert_eq!(read.json, item);

    let mut input = as_input(&item);
    input["model"] = json!("Demo P1 Compact");
    input["calibre_ids"] = json!([luger]);
    let updated = call(&app, &alice, Method::PUT, &path, input.clone()).await;
    updated.assert(StatusCode::OK);
    assert_eq!(updated.json["version"], 2);
    assert_eq!(updated.json["calibre_ids"], json!([luger]));
    // Class A left out of the update stays.
    assert_eq!(updated.json["has_serial_number"], true);
    // The version read before is stale: 409 with the item as it is.
    let stale = call(&app, &alice, Method::PUT, &path, input).await;
    stale.assert(StatusCode::CONFLICT);
    assert_eq!(stale.code(), "version_conflict");
    assert_eq!(stale.json["current"], updated.json);
    // Optional fields go back to empty.
    let cleared = call(
        &app,
        &alice,
        Method::PUT,
        &path,
        json!({
            "category_id": lists.firearm(), "model": "Demo P1", "version": 2, "serial_number": null,
        }),
    )
    .await;
    cleared.assert(StatusCode::OK);
    for key in [
        "subcategory_id",
        "manufacturer_id",
        "label",
        "paid_price_rappen",
        "purchase_date",
    ] {
        assert!(cleared.json[key].is_null(), "{key}");
    }
    assert_eq!(cleared.json["has_serial_number"], false);
    assert!(raw(&pool, &id(&item), "serial_number_enc").await.is_none());
    assert!(raw(&pool, &id(&item), "serial_bidx").await.is_none());
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn validation_names_every_rejected_field(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool).await;
    let lists = Lists::of(&app, &alice).await;
    let firearm = lists.firearm();
    let reply = call(
        &app,
        &alice,
        Method::POST,
        "",
        json!({
            "category_id": firearm,
            "model": " \u{202e} ",
            "description": "x".repeat(2001),
            "label": "x".repeat(31),
            "quantity": 0,
            "list_price_rappen": -1,
            "paid_price_rappen": 9_007_199_254_740_992_i64,
            "prep_rate_rappen": -5,
            "purchase_url": "ftp://example.org",
            "article_no": "tab\there",
            "round_count_start": -1,
            "serial_number": "- -\u{2013}",
            "notes": "x".repeat(2001),
            "lender": "DEMO Lender",
        }),
    )
    .await;
    let mut errors = field_errors(&reply);
    errors.sort();
    assert_eq!(
        errors,
        [
            "article_no:invalid",
            "description:too_long",
            "label:too_long",
            "lender:invalid",
            "list_price_rappen:invalid",
            "model:invalid",
            "notes:too_long",
            "paid_price_rappen:invalid",
            "prep_rate_rappen:invalid",
            "purchase_url:invalid",
            "quantity:invalid",
            "round_count_start:invalid",
            "serial_number:invalid",
        ]
    );
    assert!(
        !reply.json.to_string().contains("DEMO"),
        "no value in the answer"
    );
    let blank = call(
        &app,
        &alice,
        Method::POST,
        "",
        json!({ "category_id": firearm, "model": "  " }),
    )
    .await;
    assert_eq!(field_errors(&blank), ["model:required"]);

    // References that do not fit together.
    let cases = [
        (
            json!({ "category_id": lists.id("categories", "Pistolenpatrone"), "model": "M" }),
            "category_id:invalid",
        ),
        (
            json!({ "category_id": firearm, "subcategory_id": lists.id("subcategories", "Multitool"), "model": "M" }),
            "subcategory_id:invalid",
        ),
        (
            json!({ "category_id": lists.id("categories", "Messer"), "calibre_ids": [lists.id("calibres", ".22 LR")], "model": "M" }),
            "calibre_ids:invalid",
        ),
        (
            json!({ "category_id": firearm, "model": "M", "version": 1 }),
            "version:invalid",
        ),
    ];
    for (body, expected) in cases {
        assert_eq!(
            field_errors(&call(&app, &alice, Method::POST, "", body).await),
            [expected]
        );
    }
    // An accessory takes calibres (a suppressor), a tool none.
    create(&app, &alice, json!({ "category_id": lists.id("categories", "Zubehör"), "model": "Demo Can", "calibre_ids": [lists.id("calibres", ".22 LR")] })).await;
    // The label is unique per inventory, in any case.
    let first = create(
        &app,
        &alice,
        json!({ "category_id": firearm, "model": "M", "label": "W-012" }),
    )
    .await;
    let taken = call(
        &app,
        &alice,
        Method::POST,
        "",
        json!({ "category_id": firearm, "model": "M", "label": "w-012" }),
    )
    .await;
    assert_eq!(field_errors(&taken), ["label:taken"]);
    // Unknown fields and wrong types: the body, without the parser's message.
    let unknown = call(
        &app,
        &alice,
        Method::POST,
        "",
        json!({ "category_id": firearm, "model": "M", "storage": "x" }),
    )
    .await;
    assert_eq!(field_errors(&unknown), ["body:invalid"]);
    let date = call(
        &app,
        &alice,
        Method::POST,
        "",
        json!({ "category_id": firearm, "model": "M", "purchase_date": "1.3.2026" }),
    )
    .await;
    assert_eq!(field_errors(&date), ["body:invalid"]);
    // An update needs the version.
    let path = format!("/{}", id(&first));
    let mut input = as_input(&first);
    input["version"] = Value::Null;
    assert_eq!(
        field_errors(&call(&app, &alice, Method::PUT, &path, input).await),
        ["version:required"]
    );
    // A list query that does not parse.
    let bad = get(&app, &alice, "?status=gone").await;
    assert_eq!(field_errors(&bad), ["query:invalid"]);
    let long = get(&app, &alice, &format!("?q={}", "x".repeat(101))).await;
    assert_eq!(field_errors(&long), ["q:too_long"]);
}

/// Everything an item can hold of class A, then every way it is shown: the values appear only
/// in `/sensitive`, never in the database in clear, a list, a detail, the trash or the log.
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn class_a_is_never_in_lists_details_or_logs(pool: PgPool) {
    let log = CapturedLog::start();
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let item = create(
        &app,
        &alice,
        json!({
            "category_id": lists.firearm(), "model": "Demo Service Rifle", "ownership": "borrowed",
            "serial_number": SERIAL, "notes": NOTES, "lender": LENDER,
        }),
    )
    .await;
    let path = format!("/{}", id(&item));
    assert_eq!(
        (
            item["has_serial_number"].clone(),
            item["has_notes"].clone(),
            item["has_lender"].clone()
        ),
        (json!(true), json!(true), json!(true))
    );
    let disposed = call(
        &app,
        &alice,
        Method::PUT,
        &format!("{path}/disposal"),
        json!({
            "kind": "returned", "date": "2026-12-01", "buyer": BUYER, "note": REMARK, "version": 1,
        }),
    )
    .await;
    disposed.assert(StatusCode::OK);
    assert_eq!(
        disposed.json["disposal"],
        json!({ "kind": "returned", "date": "2026-12-01", "price_rappen": null, "has_buyer": true, "has_note": true })
    );
    // A second item with the same serial number, in the trash afterwards.
    let twin = create(
        &app,
        &alice,
        json!({ "category_id": lists.firearm(), "model": "Demo Twin", "serial_number": SERIAL }),
    )
    .await;
    let search = call(
        &app,
        &alice,
        Method::POST,
        "/serial-search",
        json!({ "serial_number": SERIAL }),
    )
    .await;
    search.assert(StatusCode::OK);
    call(
        &app,
        &alice,
        Method::DELETE,
        &format!("/{}", id(&twin)),
        Value::Null,
    )
    .await
    .assert(StatusCode::NO_CONTENT);

    let mut shown = vec![
        disposed,
        search,
        get(&app, &alice, "?status=all").await,
        get(&app, &alice, &path).await,
        get(&app, &alice, "/trash").await,
        call(&app, &alice, Method::POST, "", json!({ "category_id": lists.firearm(), "model": "M", "serial_number": format!("{SERIAL}{}", "x".repeat(100)) })).await,
    ];
    let restored = call(
        &app,
        &alice,
        Method::POST,
        &format!("/{}/restore", id(&twin)),
        Value::Null,
    )
    .await;
    restored.assert(StatusCode::OK);
    shown.push(restored);
    let undone = call(
        &app,
        &alice,
        Method::DELETE,
        &format!("{path}/disposal"),
        Value::Null,
    )
    .await;
    undone.assert(StatusCode::OK);
    shown.push(undone);
    let secrets = [
        SERIAL,
        "DEMO-SN",
        NOTES,
        "private note",
        LENDER,
        BUYER,
        REMARK,
    ];
    for reply in &shown {
        let body = String::from_utf8_lossy(&reply.body);
        for secret in secrets {
            assert!(!body.contains(secret), "{secret} in {body}");
        }
    }

    // In the database only sealed, bound to the row: never in clear.
    for column in [
        "serial_number_enc",
        "notes_enc",
        "lender_enc",
        "serial_bidx",
    ] {
        let stored = raw(&pool, &id(&item), column).await.unwrap();
        for secret in secrets {
            assert!(!contains(&stored, secret), "{column}");
        }
    }
    let audit: Vec<String> = sqlx::query_scalar("SELECT details::text FROM audit_log")
        .fetch_all(&pool)
        .await
        .unwrap();
    for secret in secrets {
        assert!(
            !audit.iter().any(|d| d.contains(secret)),
            "{secret} in the audit log"
        );
    }

    // The one route that shows them: no-store, like every API answer.
    let revealed = get(&app, &alice, &format!("/{}/sensitive", id(&twin))).await;
    revealed.assert(StatusCode::OK);
    assert_eq!(revealed.headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(
        revealed.json["serial_number"],
        json!({ "state": "readable", "value": SERIAL })
    );
    let revealed = get(&app, &alice, &format!("{path}/sensitive")).await;
    assert_eq!(
        revealed.json,
        json!({
            "serial_number": { "state": "readable", "value": SERIAL },
            "notes": { "state": "readable", "value": NOTES },
            "lender": { "state": "readable", "value": LENDER },
            // Undone: the disposal took its buyer and remark along.
            "disposal_buyer": null,
            "disposal_note": null,
        })
    );
    let text = log.text();
    assert!(
        text.contains("/api/v1/items/{id}/sensitive"),
        "the requests are logged"
    );
    for secret in secrets {
        assert!(!text.contains(secret), "{secret} in the log");
    }
}

/// Serial numbers one at a time (T4): 30 a minute per user, refusals audited once a minute.
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_sensitive_values_are_limited_to_30_a_minute_per_user(pool: PgPool) {
    let (state, clock) = auth_state(pool.clone(), &[], Hashing::Cheap);
    let app = kalibri::web::router(state);
    let mut users = Vec::new();
    for name in ["alice", "bob"] {
        let user = create_user(&pool, name, PASSWORD).await;
        users.push(SignedIn {
            id: user,
            username: "",
            token: login(&app, name, PASSWORD).await,
            inventory: user,
        });
    }
    let (alice, bob) = (&users[0], &users[1]);
    let lists = Lists::of(&app, alice).await;
    let item = create(
        &app,
        alice,
        json!({ "category_id": lists.firearm(), "model": "M", "serial_number": SERIAL }),
    )
    .await;
    let path = format!("/{}/sensitive", id(&item));
    // A second session of the same user shares the budget.
    let other_session = SignedIn {
        token: login(&app, "alice", PASSWORD).await,
        ..SignedIn {
            id: alice.id,
            username: "",
            token: String::new(),
            inventory: alice.inventory,
        }
    };
    for n in 0..30 {
        let user = if n % 2 == 0 { alice } else { &other_session };
        get(&app, user, &path).await.assert(StatusCode::OK);
    }
    for _ in 0..3 {
        let refused = get(&app, alice, &path).await;
        refused.assert(StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(refused.code(), "too_many_requests");
        assert!(refused.retry_after() >= 1);
        assert!(!String::from_utf8_lossy(&refused.body).contains(SERIAL));
    }
    get(&app, &other_session, &path)
        .await
        .assert(StatusCode::TOO_MANY_REQUESTS);
    // Another user has a budget of their own (and gets 404 for her item).
    get(&app, bob, &path).await.assert(StatusCode::NOT_FOUND);
    let audited: Vec<String> =
        sqlx::query_scalar("SELECT action FROM audit_log WHERE action = 'sensitive_rate_limited'")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(audited.len(), 1, "once a minute");
    // The budget refills: one every two seconds.
    clock.advance(Duration::from_secs(2));
    get(&app, alice, &path).await.assert(StatusCode::OK);
    get(&app, alice, &path)
        .await
        .assert(StatusCode::TOO_MANY_REQUESTS);
    // The rest of the API is not limited by it.
    get(&app, alice, &format!("/{}", id(&item)))
        .await
        .assert(StatusCode::OK);
}

/// A restore without the key file: class B and C work, class A shows as unreadable, and
/// writing it is refused, never dropped.
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_closed_data_key_shows_unreadable_and_refuses_class_a_writes(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let item = create(&app, &alice, json!({ "category_id": lists.firearm(), "model": "Demo P1", "serial_number": SERIAL, "notes": NOTES })).await;
    let path = format!("/{}", id(&item));

    let closed = auth_app_with(pool.clone(), &[("DATA_KEY", OTHER_DATA_KEY)]);
    let alice = SignedIn {
        token: login(&closed, "alice", PASSWORD).await,
        ..alice
    };
    let read = get(&closed, &alice, &path).await;
    read.assert(StatusCode::OK);
    assert_eq!(read.json, item, "class B and C as before");
    let revealed = get(&closed, &alice, &format!("{path}/sensitive")).await;
    revealed.assert(StatusCode::OK);
    assert_eq!(
        revealed.json,
        json!({
            "serial_number": { "state": "unreadable" }, "notes": { "state": "unreadable" },
            "lender": null, "disposal_buyer": null, "disposal_note": null,
        })
    );

    let refused = call(
        &closed,
        &alice,
        Method::POST,
        "",
        json!({ "category_id": lists.firearm(), "model": "M", "serial_number": "DEMO-2" }),
    )
    .await;
    refused.assert(StatusCode::CONFLICT);
    assert_eq!(refused.code(), "data_key_unavailable");
    let mut input = as_input(&item);
    input["notes"] = json!("DEMO new note");
    let refused = call(&closed, &alice, Method::PUT, &path, input.clone()).await;
    assert_eq!(refused.code(), "data_key_unavailable");
    let refused = call(
        &closed,
        &alice,
        Method::PUT,
        &format!("{path}/disposal"),
        json!({ "kind": "sold", "date": "2026-12-01", "buyer": BUYER, "version": 1 }),
    )
    .await;
    assert_eq!(refused.code(), "data_key_unavailable");
    let refused = call(
        &closed,
        &alice,
        Method::POST,
        "/serial-search",
        json!({ "serial_number": SERIAL }),
    )
    .await;
    assert_eq!(refused.code(), "data_key_unavailable");
    assert_eq!(
        get(&closed, &alice, &path).await.json["version"],
        1,
        "nothing changed"
    );

    // Without a class A value, writing works; the stored values stay as they are.
    create(
        &closed,
        &alice,
        json!({ "category_id": lists.firearm(), "model": "Demo P2" }),
    )
    .await;
    let before = raw(&pool, &id(&item), "serial_number_enc").await;
    input.as_object_mut().unwrap().remove("notes");
    input["model"] = json!("Demo P1 renamed");
    let kept = call(&closed, &alice, Method::PUT, &path, input).await;
    kept.assert(StatusCode::OK);
    assert_eq!(
        (
            kept.json["has_serial_number"].clone(),
            kept.json["has_notes"].clone()
        ),
        (json!(true), json!(true))
    );
    assert_eq!(raw(&pool, &id(&item), "serial_number_enc").await, before);
    // The values open again with the right key file.
    let revealed = get(&app, &alice, &format!("{path}/sensitive")).await;
    assert_eq!(
        revealed.json["notes"],
        json!({ "state": "readable", "value": NOTES })
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn duplicate_serial_numbers_are_a_hint_through_the_keyed_hash(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let item = |serial: &str| json!({ "category_id": lists.firearm(), "model": "M", "serial_number": serial });
    let first = create(&app, &alice, item("DEMO-1234-x")).await;
    // The same number written otherwise: a hint, not an error (R-18).
    let second = create(&app, &alice, item(" demo 1234\u{2013}X ")).await;
    let other = create(&app, &alice, item("DEMO-9999")).await;
    assert_eq!(ids(&second["serial_duplicates"]), [id(&first)]);
    assert_eq!(
        ids(&get(&app, &alice, &format!("/{}", id(&first))).await.json["serial_duplicates"]),
        [id(&second)]
    );
    assert_eq!(other["serial_duplicates"], json!([]));
    assert_eq!(
        raw(&pool, &id(&first), "serial_bidx").await,
        raw(&pool, &id(&second), "serial_bidx").await
    );
    assert_ne!(
        raw(&pool, &id(&first), "serial_bidx").await,
        raw(&pool, &id(&other), "serial_bidx").await
    );
    // Found by the full number, written in any way; never by a part of it.
    let found = call(
        &app,
        &alice,
        Method::POST,
        "/serial-search",
        json!({ "serial_number": "demo1234x" }),
    )
    .await;
    assert_eq!(ids(&found.json["item_ids"]), [id(&first), id(&second)]);
    let part = call(
        &app,
        &alice,
        Method::POST,
        "/serial-search",
        json!({ "serial_number": "DEMO-1234" }),
    )
    .await;
    assert_eq!(part.json["item_ids"], json!([]));
    assert_eq!(
        get(&app, &alice, "?q=1234").await.json["items"],
        json!([]),
        "search never looks into class A"
    );
    assert_eq!(
        field_errors(
            &call(
                &app,
                &alice,
                Method::POST,
                "/serial-search",
                json!({ "serial_number": " " })
            )
            .await
        ),
        ["serial_number:required"]
    );
    // Only live items of the own inventory.
    call(
        &app,
        &alice,
        Method::DELETE,
        &format!("/{}", id(&second)),
        Value::Null,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    assert_eq!(
        get(&app, &alice, &format!("/{}", id(&first))).await.json["serial_duplicates"],
        json!([])
    );
    create(&app, &bob, json!({ "category_id": Lists::of(&app, &bob).await.firearm(), "model": "M", "serial_number": "DEMO-1234-X" })).await;
    let found = call(
        &app,
        &alice,
        Method::POST,
        "/serial-search",
        json!({ "serial_number": "DEMO-1234-X" }),
    )
    .await;
    assert_eq!(ids(&found.json["item_ids"]), [id(&first)]);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn disposal_hides_an_item_from_pickers_and_undo_brings_it_back(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let pistol = create(
        &app,
        &alice,
        json!({ "category_id": lists.firearm(), "model": "Demo P1", "paid_price_rappen": 80_000 }),
    )
    .await;
    let knife = create(
        &app,
        &alice,
        json!({ "category_id": lists.id("categories", "Messer"), "model": "Demo Knife" }),
    )
    .await;
    let path = format!("/{}", id(&pistol));
    let picker = || async { ids(&get(&app, &alice, "?kind=shooting").await.json["items"]) };
    assert_eq!(picker().await, [id(&pistol)]);

    let refused = call(
        &app,
        &alice,
        Method::PUT,
        &format!("{path}/disposal"),
        json!({ "kind": "returned", "date": "2026-12-01", "version": 1 }),
    )
    .await;
    assert_eq!(
        field_errors(&refused),
        ["kind:invalid"],
        "only a borrowed item goes back"
    );
    let refused = call(
        &app,
        &alice,
        Method::PUT,
        &format!("{path}/disposal"),
        json!({ "kind": "sold", "date": "2026-12-01", "price_rappen": -1, "version": 1 }),
    )
    .await;
    assert_eq!(field_errors(&refused), ["price_rappen:invalid"]);
    let sold = call(&app, &alice, Method::PUT, &format!("{path}/disposal"), json!({ "kind": "sold", "date": "2026-12-01", "price_rappen": 60_000, "buyer": BUYER, "version": 1 })).await;
    sold.assert(StatusCode::OK);
    assert_eq!(sold.json["status"], "disposed");
    assert_eq!(
        sold.json["disposal"],
        json!({ "kind": "sold", "date": "2026-12-01", "price_rappen": 60_000, "has_buyer": true, "has_note": false })
    );
    // Out of every picker; still readable with its page, and in the list of the archive.
    assert_eq!(picker().await, Vec::<String>::new());
    assert_eq!(
        ids(&get(&app, &alice, "").await.json["items"]),
        [id(&knife)]
    );
    assert_eq!(
        ids(&get(&app, &alice, "?status=disposed").await.json["items"]),
        [id(&pistol)]
    );
    assert_eq!(
        get(&app, &alice, "?status=all").await.json["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    get(&app, &alice, &path).await.assert(StatusCode::OK);

    // A change keeps the buyer that is left out; the version is checked.
    let stale = call(
        &app,
        &alice,
        Method::PUT,
        &format!("{path}/disposal"),
        json!({ "kind": "given", "date": "2026-12-02", "version": 1 }),
    )
    .await;
    assert_eq!(stale.code(), "version_conflict");
    let changed = call(
        &app,
        &alice,
        Method::PUT,
        &format!("{path}/disposal"),
        json!({ "kind": "given", "date": "2026-12-02", "note": REMARK, "version": 2 }),
    )
    .await;
    changed.assert(StatusCode::OK);
    assert_eq!(
        changed.json["disposal"],
        json!({ "kind": "given", "date": "2026-12-02", "price_rappen": null, "has_buyer": true, "has_note": true })
    );

    let undone = call(
        &app,
        &alice,
        Method::DELETE,
        &format!("{path}/disposal"),
        Value::Null,
    )
    .await;
    undone.assert(StatusCode::OK);
    assert_eq!(
        (
            undone.json["status"].clone(),
            undone.json["disposal"].clone()
        ),
        (json!("active"), Value::Null)
    );
    assert_eq!(picker().await, [id(&pistol)]);
    assert!(
        raw(&pool, &id(&pistol), "disposal_buyer_enc")
            .await
            .is_none()
    );
    // Undoing again changes nothing.
    let again = call(
        &app,
        &alice,
        Method::DELETE,
        &format!("{path}/disposal"),
        Value::Null,
    )
    .await;
    assert_eq!(again.json, undone.json);
    let details: Vec<(String, Value)> =
        sqlx::query_as("SELECT action, details FROM audit_log WHERE target = $1 ORDER BY at, id")
            .bind(format!("item:{}", id(&pistol)))
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        details,
        [
            (
                "item_disposed".to_owned(),
                json!({ "kind": "sold", "changed": false })
            ),
            (
                "item_disposed".to_owned(),
                json!({ "kind": "given", "changed": true })
            ),
            ("item_disposal_undone".to_owned(), json!({})),
        ]
    );
}

/// Values add up the own, active items only: a borrowed or disposed item is in no value total
/// (R-52, R-41), whatever the filter.
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_borrowed_or_disposed_item_is_in_no_value_total(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool).await;
    let lists = Lists::of(&app, &alice).await;
    let maker = list_entry(
        &app,
        &alice,
        "manufacturers",
        json!({ "name": "Demo Arms" }),
    )
    .await;
    let firearm = lists.firearm();
    let luger = lists.id("calibres", "9mm Luger");
    let own = create(&app, &alice, json!({ "category_id": firearm, "manufacturer_id": maker, "model": "Demo P1", "paid_price_rappen": 100_000, "calibre_ids": [luger] })).await;
    let no_price = create(&app, &alice, json!({ "category_id": lists.id("categories", "Messer"), "model": "Demo Knife", "label": "K-7", "description": "with leather sheath" })).await;
    let borrowed = create(&app, &alice, json!({ "category_id": firearm, "model": "Demo Service Rifle", "ownership": "borrowed", "paid_price_rappen": 70_000, "lender": LENDER })).await;
    let sold = create(
        &app,
        &alice,
        json!({ "category_id": firearm, "model": "Demo Old", "paid_price_rappen": 50_000 }),
    )
    .await;
    call(
        &app,
        &alice,
        Method::PUT,
        &format!("/{}/disposal", id(&sold)),
        json!({ "kind": "sold", "date": "2026-12-01", "version": 1 }),
    )
    .await
    .assert(StatusCode::OK);

    let all = get(&app, &alice, "?status=all").await;
    assert_eq!(
        all.json["totals"],
        json!({ "count": 2, "paid_rappen": 100_000, "without_paid_price": 1, "borrowed": 1, "disposed": 1 })
    );
    // Sorted by manufacturer and model: without a manufacturer first.
    assert_eq!(
        ids(&all.json["items"]),
        [id(&no_price), id(&sold), id(&borrowed), id(&own)]
    );
    let active = get(&app, &alice, "").await;
    assert_eq!(
        active.json["totals"],
        json!({ "count": 2, "paid_rappen": 100_000, "without_paid_price": 1, "borrowed": 1, "disposed": 0 })
    );
    let only_borrowed = get(&app, &alice, "?ownership=borrowed").await;
    assert_eq!(ids(&only_borrowed.json["items"]), [id(&borrowed)]);
    assert_eq!(
        only_borrowed.json["totals"],
        json!({ "count": 0, "paid_rappen": 0, "without_paid_price": 0, "borrowed": 1, "disposed": 0 })
    );

    // Search over manufacturer, model, description and label; the filters.
    for (query, expected) in [
        ("?q=demo%20arms", vec![id(&own)]),
        ("?q=SERVICE", vec![id(&borrowed)]),
        ("?q=k-7", vec![id(&no_price)]),
        ("?q=leather", vec![id(&no_price)]),
        ("?q=%25", vec![]),
        (&format!("?calibre_id={luger}"), vec![id(&own)]),
        (
            &format!("?category_id={firearm}&status=all"),
            vec![id(&sold), id(&borrowed), id(&own)],
        ),
        ("?kind=blade", vec![id(&no_price)]),
    ] {
        assert_eq!(
            ids(&get(&app, &alice, query).await.json["items"]),
            expected,
            "{query}"
        );
    }
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn an_item_goes_to_the_trash_and_comes_back_within_30_days(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let maker = list_entry(
        &app,
        &alice,
        "manufacturers",
        json!({ "name": "Demo Arms" }),
    )
    .await;
    let item = create(&app, &alice, json!({ "category_id": lists.firearm(), "manufacturer_id": maker, "model": "Demo P1", "serial_number": SERIAL })).await;
    let path = format!("/{}", id(&item));
    call(&app, &alice, Method::DELETE, &path, Value::Null)
        .await
        .assert(StatusCode::NO_CONTENT);
    // Hidden everywhere but in the trash.
    for (method, route) in [
        (Method::GET, path.clone()),
        (Method::GET, format!("{path}/sensitive")),
        (Method::DELETE, path.clone()),
    ] {
        call(&app, &alice, method, &route, Value::Null)
            .await
            .assert(StatusCode::NOT_FOUND);
    }
    call(&app, &alice, Method::PUT, &path, as_input(&item))
        .await
        .assert(StatusCode::NOT_FOUND);
    assert_eq!(
        get(&app, &alice, "?status=all").await.json["items"],
        json!([])
    );
    let trash = get(&app, &alice, "/trash").await;
    assert_eq!(ids(&trash.json), [id(&item)]);
    assert!(trash.json[0]["deleted_at"].is_string());
    // What it refers to stays in use.
    let in_use = request(
        Method::DELETE,
        &format!("/api/v1/lists/entries/manufacturers/{maker}"),
    )
    .token(&alice.token)
    .send(&app)
    .await;
    assert_eq!(in_use.code(), "in_use");

    let restored = call(
        &app,
        &alice,
        Method::POST,
        &format!("{path}/restore"),
        Value::Null,
    )
    .await;
    restored.assert(StatusCode::OK);
    assert!(restored.json["deleted_at"].is_null());
    assert_eq!(restored.json["version"], 3);
    call(
        &app,
        &alice,
        Method::POST,
        &format!("{path}/restore"),
        Value::Null,
    )
    .await
    .assert(StatusCode::NOT_FOUND);
    assert_eq!(get(&app, &alice, "/trash").await.json, json!([]));
    assert_eq!(
        get(&app, &alice, &format!("{path}/sensitive")).await.json["serial_number"]["value"],
        SERIAL
    );

    // After 30 days it is gone: not in the trash, not restorable, and deleted at the next
    // move to the trash.
    call(&app, &alice, Method::DELETE, &path, Value::Null)
        .await
        .assert(StatusCode::NO_CONTENT);
    sqlx::query(
        "UPDATE items SET deleted_at = now() - interval '30 days 1 minute' WHERE id = $1::uuid",
    )
    .bind(id(&item))
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(get(&app, &alice, "/trash").await.json, json!([]));
    call(
        &app,
        &alice,
        Method::POST,
        &format!("{path}/restore"),
        Value::Null,
    )
    .await
    .assert(StatusCode::NOT_FOUND);
    let other = create(
        &app,
        &alice,
        json!({ "category_id": lists.firearm(), "model": "M" }),
    )
    .await;
    call(
        &app,
        &alice,
        Method::DELETE,
        &format!("/{}", id(&other)),
        Value::Null,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM items WHERE id = $1::uuid")
        .bind(id(&item))
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
    request(
        Method::DELETE,
        &format!("/api/v1/lists/entries/manufacturers/{maker}"),
    )
    .token(&alice.token)
    .send(&app)
    .await
    .assert(StatusCode::NO_CONTENT);
}

/// Every item route with the other user's IDs: `404`, as for an unknown ID, and nothing of hers
/// changes (security-and-privacy 4.2).
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn another_inventory_answers_404_on_every_item_route(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool.clone()).await;
    let hers = Lists::of(&app, &alice).await;
    let his = Lists::of(&app, &bob).await;
    let item = create(
        &app,
        &alice,
        json!({ "category_id": hers.firearm(), "model": "Demo P1", "serial_number": SERIAL }),
    )
    .await;
    let trashed = create(
        &app,
        &alice,
        json!({ "category_id": hers.firearm(), "model": "Demo P2" }),
    )
    .await;
    call(
        &app,
        &alice,
        Method::DELETE,
        &format!("/{}", id(&trashed)),
        Value::Null,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    let path = format!("/{}", id(&item));
    let input = json!({ "category_id": his.firearm(), "model": "Mine now", "version": 1 });
    for (method, route, body) in [
        (Method::GET, path.clone(), Value::Null),
        (Method::PUT, path.clone(), input),
        (Method::DELETE, path.clone(), Value::Null),
        (Method::GET, format!("{path}/sensitive"), Value::Null),
        (
            Method::PUT,
            format!("{path}/disposal"),
            json!({ "kind": "sold", "date": "2026-12-01", "version": 1 }),
        ),
        (Method::DELETE, format!("{path}/disposal"), Value::Null),
        (
            Method::POST,
            format!("/{}/restore", id(&trashed)),
            Value::Null,
        ),
    ] {
        let reply = call(&app, &bob, method.clone(), &route, body).await;
        reply.assert(StatusCode::NOT_FOUND);
        assert_eq!(reply.code(), "not_found", "{method} {route}");
    }
    assert_eq!(
        get(&app, &bob, "?status=all").await.json["items"],
        json!([])
    );
    assert_eq!(get(&app, &bob, "/trash").await.json, json!([]));
    let search = call(
        &app,
        &bob,
        Method::POST,
        "/serial-search",
        json!({ "serial_number": SERIAL }),
    )
    .await;
    assert_eq!(search.json["item_ids"], json!([]));
    // Her list entries in his body.
    let maker = list_entry(
        &app,
        &alice,
        "manufacturers",
        json!({ "name": "Demo Arms" }),
    )
    .await;
    let shop = list_entry(
        &app,
        &alice,
        "vendors",
        json!({ "name": "Demo Shop", "kind": "shop" }),
    )
    .await;
    for body in [
        json!({ "category_id": hers.firearm(), "model": "M" }),
        json!({ "category_id": his.firearm(), "subcategory_id": hers.id("subcategories", "Pistole"), "model": "M" }),
        json!({ "category_id": his.firearm(), "manufacturer_id": maker, "model": "M" }),
        json!({ "category_id": his.firearm(), "vendor_id": shop, "model": "M" }),
        json!({ "category_id": his.firearm(), "calibre_ids": [hers.id("calibres", "9mm Luger")], "model": "M" }),
    ] {
        call(&app, &bob, Method::POST, "", body)
            .await
            .assert(StatusCode::NOT_FOUND);
    }
    assert_eq!(
        get(&app, &bob, "?status=all").await.json["items"],
        json!([])
    );
    let unchanged = get(&app, &alice, &path).await;
    assert_eq!(unchanged.json, item);
    assert_eq!(ids(&get(&app, &alice, "/trash").await.json), [id(&trashed)]);
    assert!(
        !audit_actions(&pool)
            .await
            .iter()
            .any(|a| a.starts_with("item_"))
    );
}

/// A merge of list entries moves the items that refer to them (`api/lists.rs`), and gives them a
/// new version.
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn list_merges_move_the_items_along(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool).await;
    let lists = Lists::of(&app, &alice).await;
    let merge = |list: &'static str, from: String, into: String| {
        let app = app.clone();
        let token = alice.token.clone();
        async move {
            request(
                Method::POST,
                &format!("/api/v1/lists/entries/{list}/{from}/merge"),
            )
            .token(&token)
            .json(&json!({ "into_id": into }))
            .send(&app)
            .await
            .assert(StatusCode::NO_CONTENT);
        }
    };
    let maker = list_entry(
        &app,
        &alice,
        "manufacturers",
        json!({ "name": "Demo Arms" }),
    )
    .await;
    let maker2 = list_entry(
        &app,
        &alice,
        "manufacturers",
        json!({ "name": "Demo Arms Inc" }),
    )
    .await;
    let shop = list_entry(
        &app,
        &alice,
        "vendors",
        json!({ "name": "Demo Shop", "kind": "shop" }),
    )
    .await;
    let shop2 = list_entry(
        &app,
        &alice,
        "vendors",
        json!({ "name": "Demo Shop 2", "kind": "shop" }),
    )
    .await;
    let (luger, short, lr) = (
        lists.id("calibres", "9mm Luger"),
        lists.id("calibres", ".380 ACP"),
        lists.id("calibres", ".22 LR"),
    );
    let firearm = lists.firearm();
    let pistol = lists.id("subcategories", "Pistole");
    let revolver = lists.id("subcategories", "Revolver");
    let both = create(&app, &alice, json!({ "category_id": firearm, "subcategory_id": pistol, "manufacturer_id": maker, "vendor_id": shop, "model": "Demo P1", "calibre_ids": [short, luger] })).await;
    let one = create(&app, &alice, json!({ "category_id": firearm, "subcategory_id": revolver, "model": "Demo R1", "calibre_ids": [lr, short] })).await;
    let read = |item: &Value| {
        let app = app.clone();
        let path = format!("/{}", id(item));
        let user = SignedIn {
            token: alice.token.clone(),
            username: "",
            id: alice.id,
            inventory: alice.inventory,
        };
        async move { get(&app, &user, &path).await.json }
    };

    merge("manufacturers", maker, maker2.clone()).await;
    merge("vendors", shop, shop2.clone()).await;
    let after = read(&both).await;
    assert_eq!(
        (after["manufacturer_id"].clone(), after["vendor_id"].clone()),
        (json!(maker2), json!(shop2))
    );
    assert_eq!(after["version"], 3);
    // An item that has both calibres keeps one, primary as the source was.
    merge("calibres", short.clone(), luger.clone()).await;
    assert_eq!(read(&both).await["calibre_ids"], json!([luger]));
    assert_eq!(read(&one).await["calibre_ids"], json!([lr, luger]));
    merge("subcategories", revolver, pistol.clone()).await;
    assert_eq!(read(&one).await["subcategory_id"], json!(pistol));
    // Categories: a subcategory with a twin in the target is merged into it, another moves
    // along with its items, items without a subcategory follow the category.
    let guns = list_entry(
        &app,
        &alice,
        "categories",
        json!({ "scope": "item", "name": "Demo Guns", "kind": "shooting" }),
    )
    .await;
    let twin = list_entry(
        &app,
        &alice,
        "subcategories",
        json!({ "category_id": guns, "name": "Pistole" }),
    )
    .await;
    let own_sub = list_entry(
        &app,
        &alice,
        "subcategories",
        json!({ "category_id": guns, "name": "Demo Sub" }),
    )
    .await;
    let with_twin = create(
        &app,
        &alice,
        json!({ "category_id": guns, "subcategory_id": twin, "model": "A" }),
    )
    .await;
    let with_own = create(
        &app,
        &alice,
        json!({ "category_id": guns, "subcategory_id": own_sub, "model": "B" }),
    )
    .await;
    let without = create(&app, &alice, json!({ "category_id": guns, "model": "C" })).await;
    merge("categories", guns, firearm.clone()).await;
    let a = read(&with_twin).await;
    assert_eq!(
        (
            a["category_id"].clone(),
            a["subcategory_id"].clone(),
            a["version"].clone()
        ),
        (json!(firearm), json!(pistol), json!(2))
    );
    let b = read(&with_own).await;
    assert_eq!(
        (
            b["category_id"].clone(),
            b["subcategory_id"].clone(),
            b["version"].clone()
        ),
        (json!(firearm), json!(own_sub), json!(2))
    );
    let c = read(&without).await;
    assert_eq!(
        (c["category_id"].clone(), c["subcategory_id"].clone()),
        (json!(firearm), Value::Null)
    );
    // Still in use: refused.
    let refused = request(
        Method::DELETE,
        &format!("/api/v1/lists/entries/calibres/{luger}"),
    )
    .token(&alice.token)
    .send(&app)
    .await;
    assert_eq!(refused.code(), "in_use");
}

/// `kalibri admin rotate-data-key` encrypts exactly these columns again; a new class A column
/// must be added to `sensitive::DATA_KEY_COLUMNS`, or this fails.
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn every_sealed_column_is_known_to_the_data_key_rotation(pool: PgPool) {
    let columns: Vec<(String, String)> = sqlx::query_as(
        "SELECT table_name::text, column_name::text FROM information_schema.columns
         WHERE table_schema = 'public' AND column_name LIKE '%\\_enc' ORDER BY 1, 2",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let mut known: Vec<(String, String)> = kalibri::sensitive::DATA_KEY_COLUMNS
        .iter()
        .map(|c| (c.table.to_owned(), c.column.to_owned()))
        // Keyed from SECRET_KEY, not the data key (security-and-privacy 3.2).
        .chain([("totp_credentials".to_owned(), "secret_enc".to_owned())])
        .collect();
    known.sort();
    assert_eq!(columns, known);
}
