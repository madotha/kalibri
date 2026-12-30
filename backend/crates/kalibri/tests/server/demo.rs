//! The demo seed (M1.14): `kalibri admin demo-seed <user>` fills an empty inventory with
//! invented data only (serial numbers `DEMO-`, placeholder brands, shops and persons), keeps the
//! ledger, leaves every other inventory alone, and refuses an inventory that holds anything.

use axum::http::StatusCode;
use kalibri::{
    admin_cli::{self, Error},
    demo::{self, Seeded},
};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    ammo::assert_ledger,
    common::{DATA_KEY_BYTES, TwoUsers, get_as, request, two_users},
};

/// Words every invented name of the seed carries.
const INVENTED: &[&str] = &["Muster", "Beispiel", "Demo"];

/// Seeds `user`'s inventory; the data key is made first, as the app does at its first start.
pub async fn seed(pool: &PgPool, user: &str) -> Seeded {
    kalibri::keys::open_or_create(pool, DATA_KEY_BYTES)
        .await
        .unwrap();
    admin_cli::demo_seed(pool, DATA_KEY_BYTES, user)
        .await
        .unwrap()
}

/// What an inventory holds, to see that a refusal changed nothing.
async fn rows(pool: &PgPool, inventory: Uuid) -> Vec<i64> {
    let mut counts = Vec::new();
    for table in [
        "items",
        "mounts",
        "ammo_types",
        "purchases",
        "ammo_boxes",
        "ammo_movements",
        "manufacturers",
        "vendors",
        "places",
        "facilities",
        "range_sessions",
        "session_lines",
    ] {
        counts.push(
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT count(*) FROM {table} WHERE inventory_id = $1"
            )))
            .bind(inventory)
            .fetch_one(pool)
            .await
            .unwrap(),
        );
    }
    counts
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_demo_seed_fills_an_empty_inventory_with_invented_data(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool.clone()).await;
    let before = rows(&pool, bob.inventory).await;

    let seeded = seed(&pool, "Alice").await;
    assert_eq!(
        seeded,
        Seeded {
            items: 10,
            products: 4,
            boxes: 20,
            movements: 7,
            sessions: 6,
        }
    );
    assert_ledger(&pool).await;
    // Bob's inventory is not touched.
    assert_eq!(rows(&pool, bob.inventory).await, before);

    // Every serial number is a demo one, sealed as the app seals it.
    let items = get_as("/api/v1/items?status=all", &alice.token)
        .send(&app)
        .await;
    items.assert(StatusCode::OK);
    let mut serials = 0;
    for item in items.json["items"].as_array().unwrap() {
        if item["has_serial_number"] != true {
            continue;
        }
        let reply = get_as(
            &format!("/api/v1/items/{}/sensitive", item["id"].as_str().unwrap()),
            &alice.token,
        )
        .send(&app)
        .await;
        reply.assert(StatusCode::OK);
        let serial = reply.json["serial_number"]["value"].as_str().unwrap();
        assert!(serial.starts_with(demo::SERIAL_PREFIX), "{serial}");
        serials += 1;
    }
    assert_eq!(serials, 5);
    // A full serial number is found through its hash, as one typed into the form.
    let found = request(axum::http::Method::POST, "/api/v1/items/serial-search")
        .token(&alice.token)
        .json(&serde_json::json!({ "serial_number": "demo 0001" }))
        .send(&app)
        .await;
    found.assert(StatusCode::OK);
    assert_eq!(found.json["item_ids"].as_array().unwrap().len(), 1);

    // Brands, shops and persons are placeholders.
    let lists = get_as("/api/v1/lists", &alice.token).send(&app).await;
    for list in ["manufacturers", "vendors", "places"] {
        let names: Vec<&str> = lists.json[list]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["name"].as_str().unwrap())
            .collect();
        assert_ne!(names, [] as [&str; 0]);
        for name in names {
            assert!(
                INVENTED.iter().any(|word| name.contains(word)),
                "{list}: {name}"
            );
        }
    }
    // The overview has something to show: values, a free accessory, boxes without a price,
    // a calibre below its threshold.
    let overview = get_as("/api/v1/overview", &alice.token).send(&app).await;
    overview.assert(StatusCode::OK);
    assert_eq!(overview.json["tasks"]["unassigned_accessories"], 1);
    assert_eq!(overview.json["tasks"]["boxes_without_price"], 3);
    assert_eq!(overview.json["tasks"]["low_stock_calibres"], 1);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_demo_seed_refuses_an_inventory_that_holds_anything(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool.clone()).await;
    seed(&pool, "alice").await;
    let filled = rows(&pool, alice.inventory).await;
    assert!(matches!(
        admin_cli::demo_seed(&pool, DATA_KEY_BYTES, "alice").await,
        Err(Error::Demo(demo::Error::NotEmpty(_)))
    ));
    assert_eq!(rows(&pool, alice.inventory).await, filled);

    // One item, even in the trash, is enough.
    let lists = get_as("/api/v1/lists", &bob.token).send(&app).await;
    let category = lists.json["categories"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "tool")
        .unwrap()["id"]
        .clone();
    let created = request(axum::http::Method::POST, "/api/v1/items")
        .token(&bob.token)
        .json(&serde_json::json!({ "model": "Demo Zange", "category_id": category }))
        .send(&app)
        .await;
    created.assert(StatusCode::CREATED);
    let id = created.json["id"].as_str().unwrap().to_owned();
    request(axum::http::Method::DELETE, &format!("/api/v1/items/{id}"))
        .token(&bob.token)
        .send(&app)
        .await
        .assert(StatusCode::NO_CONTENT);
    let held = rows(&pool, bob.inventory).await;
    assert!(matches!(
        admin_cli::demo_seed(&pool, DATA_KEY_BYTES, "bob").await,
        Err(Error::Demo(demo::Error::NotEmpty(_)))
    ));
    assert_eq!(rows(&pool, bob.inventory).await, held);

    let unknown = admin_cli::demo_seed(&pool, DATA_KEY_BYTES, "nobody").await;
    // (The data key is there: the first seed made it.)
    assert!(matches!(
        unknown,
        Err(Error::Demo(demo::Error::UnknownUser(_)))
    ));
    // Without the data key nothing is written.
    let other_key = b"kalibri-TEST-other-key-not-a-key";
    let carol = crate::common::create_user(&pool, "carol", crate::common::PASSWORD).await;
    assert!(matches!(
        admin_cli::demo_seed(&pool, other_key, "carol").await,
        Err(Error::KeyFileDoesNotOpen)
    ));
    let items: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM items i JOIN inventories v ON v.id = i.inventory_id
         WHERE v.owner_id = $1",
    )
    .bind(carol)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(items, 0);
}
