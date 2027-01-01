//! T5 of the threat model (`concept/security-and-privacy.md` 2 and 4.2): a second user tries
//! every domain route of the `OpenAPI` document with the first user's IDs. Each route with an
//! ID in its path answers `404 not_found`, no list or overview shows an ID of hers, and
//! nothing of hers changes. A new domain route is covered without touching this file unless
//! its path names a new kind of ID: then [`fill`] refuses until it learns it.
//!
//! The per-resource tests (`another_inventory_answers_404_on_every_…_route`) also put her IDs
//! into his request bodies; this one walks every route.

use std::collections::BTreeMap;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    common::{TwoUsers, get_as, request, two_users},
    demo::seed,
    import::{ITEMS_HEADER, csv, digest, proposal, step, uploaded},
    items::{Lists, id, list_entry},
    range_sessions::{buy, product, weapon},
};

/// The routes that are not about an inventory (account, sign-in, administration, public).
const NOT_DOMAIN: &[&str] = &[
    "/api/v1/me",
    "/api/v1/auth/",
    "/api/v1/admin/",
    "/api/v1/invitations/",
    "/api/v1/health",
];

/// The path with the IDs of `hers` for every parameter; `None` for a path without one.
fn fill(template: &str, hers: &BTreeMap<&str, String>) -> Option<String> {
    if !template.contains('{') {
        return None;
    }
    let rest = template.strip_prefix("/api/v1").unwrap();
    // (prefix, kind of the `{id}`); the first that fits.
    let rules = [
        ("/ammo/boxes/", "box"),
        ("/ammo/purchases/", "purchase"),
        ("/ammo/types/", "ammo_type"),
        ("/events/", "event"),
        ("/import/batches/", "batch"),
        ("/import/uploads/", "upload"),
        ("/inventories/", "inventory"),
        ("/items/{id}/mount", "accessory"),
        ("/items/", "item"),
        ("/lists/calibres/", "calibre"),
        ("/lists/categories/", "category"),
        ("/lists/facilities/", "facility"),
        ("/lists/manufacturers/", "manufacturer"),
        ("/lists/places/", "place"),
        ("/lists/subcategories/", "subcategory"),
        ("/lists/vendors/", "vendor"),
        ("/lists/entries/", "manufacturer"),
        ("/range-sessions/", "session"),
        ("/trash/boxes/", "box"),
        ("/trash/events/", "event"),
        ("/trash/items/", "item"),
        ("/trash/sessions/", "session"),
    ];
    let kind = rules
        .iter()
        .find(|(prefix, _)| rest.starts_with(prefix))
        .map_or_else(
            || panic!("{template}: a new kind of ID; add it to fill()"),
            |(_, kind)| *kind,
        );
    let mut path = template.replace("{id}", &hers[kind]);
    path = path.replace("{participant_id}", &hers["participant"]);
    path = path.replace("{list}", "manufacturers");
    assert!(
        !path.contains('{'),
        "{template}: a new parameter; add it to fill()"
    );
    Some(path)
}

/// The first ID of a table in her inventory.
async fn first(pool: &PgPool, table: &str, column: &str, inventory: Uuid) -> String {
    let found: Uuid = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT {column} FROM {table} WHERE inventory_id = $1 ORDER BY {column} LIMIT 1"
    )))
    .bind(inventory)
    .fetch_one(pool)
    .await
    .unwrap_or_else(|_| panic!("a row in {table}"));
    found.to_string()
}

/// Every ID of every row in her inventory (the tables with an `inventory_id`).
async fn all_ids(pool: &PgPool, inventory: Uuid) -> Vec<String> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT c.table_name::text FROM information_schema.columns c
         JOIN information_schema.columns i ON i.table_name = c.table_name AND i.table_schema = 'public'
           AND i.column_name = 'inventory_id'
         WHERE c.table_schema = 'public' AND c.column_name = 'id' ORDER BY 1",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    assert!(tables.len() > 10, "{tables:?}");
    let mut ids = vec![inventory.to_string()];
    for table in tables {
        // The names come from the catalogue.
        let found: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT id FROM {table} WHERE inventory_id = $1"
        )))
        .bind(inventory)
        .fetch_all(pool)
        .await
        .unwrap();
        ids.extend(found.iter().map(Uuid::to_string));
    }
    ids
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_second_user_gets_nothing_of_the_first_on_any_domain_route(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool.clone()).await;
    // Her inventory: the demo seed (items, an accessory on a weapon, ammunition, purchases,
    // boxes, sessions, places), an event with a participant, an import batch and an upload.
    seed(&pool, "Alice").await;
    let event = request(Method::POST, "/api/v1/events")
        .token(&alice.token)
        .json(&json!({ "name": "Demo Anlass", "participants": [{ "name": "Alex" }] }))
        .send(&app)
        .await;
    event.assert(StatusCode::CREATED);
    let file = csv(&[ITEMS_HEADER, "Messer;;Klinge Demo;Jagd;;;;;;;"]);
    let info = uploaded(&app, &alice, "a.csv", &file).await;
    let plan = proposal(&info, 0);
    step(&app, &alice, &info, "commit", &plan)
        .await
        .assert(StatusCode::CREATED);
    let upload = uploaded(&app, &alice, "b.csv", &file).await;

    let inventory = alice.inventory;
    let mut hers: BTreeMap<&str, String> = BTreeMap::new();
    hers.insert("inventory", inventory.to_string());
    hers.insert("upload", id(&upload));
    hers.insert("participant", id(&event.json["participants"][0]));
    for (kind, table, column) in [
        ("item", "items", "id"),
        ("accessory", "mounts", "accessory_item_id"),
        ("ammo_type", "ammo_types", "id"),
        ("purchase", "purchases", "id"),
        ("box", "ammo_boxes", "id"),
        ("session", "range_sessions", "id"),
        ("event", "events", "id"),
        ("batch", "import_batches", "id"),
        ("calibre", "calibres", "id"),
        ("category", "categories", "id"),
        ("subcategory", "subcategories", "id"),
        ("manufacturer", "manufacturers", "id"),
        ("vendor", "vendors", "id"),
        ("place", "places", "id"),
        ("facility", "facilities", "id"),
    ] {
        hers.insert(kind, first(&pool, table, column, inventory).await);
    }

    // His own references, so that a body is valid for him and only the path is hers.
    let his = Lists::of(&app, &bob).await;
    let his_product = product(&app, &bob, &his, "Pistolenpatrone", "9mm Luger", "Demo B").await;
    let his_box = buy(&app, &bob, &his_product, 1, 50, None, "2026-01-01").await;
    let his_weapon = weapon(&app, &bob, &his, "own").await;
    let his_maker = list_entry(&app, &bob, "manufacturers", json!({ "name": "Demo Seins" })).await;
    let update = json!({ "name": "Taken over", "hidden": true, "version": 1 });
    let body = |method: &str, template: &str| -> Value {
        let rest = template.strip_prefix("/api/v1").unwrap();
        match (method, rest) {
            ("PUT", "/items/{id}") => {
                json!({ "category_id": his.firearm(), "model": "Mine now", "version": 1 })
            }
            ("PUT", "/items/{id}/disposal") => {
                json!({ "kind": "sold", "date": "2026-12-01", "version": 1 })
            }
            ("PUT", "/items/{id}/mount") => {
                json!({ "host_id": his_weapon, "from_host_id": null, "on": "2026-04-01" })
            }
            ("PUT", "/ammo/types/{id}") => json!({
                "category_id": his.id("categories", "Pistolenpatrone"),
                "calibre_id": his.id("calibres", "9mm Luger"),
                "manufacturer_id": his_maker, "name": "Mine now", "version": 1,
            }),
            ("POST", "/ammo/types/{id}/merge") => json!({ "into_id": his_product }),
            ("POST", "/ammo/types/{id}/stock-count") => json!({
                "boxes": [{ "box_id": his_box[0], "rounds_before": 50, "counted": 0 }]
            }),
            ("PUT", "/ammo/boxes/{id}") => {
                json!({ "box_no": 99, "rounds_initial": 50, "version": 1 })
            }
            ("POST", "/ammo/boxes/{id}/movements") => json!({ "reason": "lost", "rounds": -1 }),
            ("PUT", "/events/{id}") => json!({ "name": "Demo", "version": 1 }),
            ("POST", "/events/{id}/finalise" | "/events/{id}/reopen") => json!({ "version": 1 }),
            ("PUT", "/events/{id}/participants/{participant_id}/paid") => {
                json!({ "paid": true, "version": 1 })
            }
            ("PUT", "/range-sessions/{id}") => json!({
                "lines": [{ "ammo_type_id": his_product, "shots": 1 }], "version": 1
            }),
            ("PUT", "/lists/vendors/{id}") => {
                json!({ "name": "Taken over", "kind": "shop", "hidden": true, "version": 1 })
            }
            ("PUT", "/lists/calibres/{id}") => json!({
                "name": "Taken over", "aliases": [], "accepts": [], "hidden": true, "version": 1
            }),
            ("PUT", _) if rest.starts_with("/lists/") => update.clone(),
            ("POST", "/lists/entries/{list}/{id}/merge") => json!({ "into_id": his_maker }),
            ("POST", "/import/uploads/{id}/preview" | "/import/uploads/{id}/commit") => {
                plan.clone()
            }
            _ => Value::Null,
        }
    };

    let doc = serde_json::to_value(kalibri::api::openapi()).unwrap();
    let before = digest(&pool, &["audit_log", "users"]).await;
    let her_ids = all_ids(&pool, inventory).await;
    let mut with_id = 0;
    let mut lists = 0;
    for (template, item) in doc["paths"].as_object().unwrap() {
        if NOT_DOMAIN.iter().any(|prefix| template.starts_with(prefix)) {
            continue;
        }
        for method in item.as_object().unwrap().keys() {
            let method = method.to_ascii_uppercase();
            let Some(mut path) = fill(template, &hers) else {
                // Without an ID in the path: what he reads shows nothing of hers.
                if method == "GET" {
                    let reply = get_as(template, &bob.token).send(&app).await;
                    reply.assert(StatusCode::OK);
                    let text = String::from_utf8_lossy(&reply.body);
                    for her_id in &her_ids {
                        assert!(
                            !text.contains(her_id.as_str()),
                            "GET {template} shows {her_id}"
                        );
                    }
                    assert!(!text.contains("DEMO-"), "GET {template}");
                    lists += 1;
                }
                continue;
            };
            if method == "DELETE" && template.ends_with("/mount") {
                path = format!("{path}?host_id={}&on=2026-04-01", hers["item"]);
            }
            let mut call =
                request(Method::from_bytes(method.as_bytes()).unwrap(), &path).token(&bob.token);
            let body = body(&method, template);
            if !body.is_null() {
                call = call.json(&body);
            }
            let reply = call.send(&app).await;
            assert_eq!(
                (reply.status, reply.code()),
                (StatusCode::NOT_FOUND, "not_found"),
                "{method} {template}: {}",
                reply.json
            );
            with_id += 1;
        }
    }
    assert!(with_id >= 45, "routes with an ID: {with_id}");
    assert!(lists >= 12, "lists: {lists}");
    assert_eq!(
        digest(&pool, &["audit_log", "users"]).await,
        before,
        "her data changed"
    );
}
