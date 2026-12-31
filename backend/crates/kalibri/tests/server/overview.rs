//! `GET /overview` (M1.14): counts, values, the stock per calibre, the open tasks and the trash
//! of the session's inventory, from the demo seed; the last sessions with their cost and the
//! unallocated rounds (M2.8); another inventory sees none of it.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{
    common::{TwoUsers, get_as, request, two_users},
    demo::seed,
    items::{Lists, id},
    range_sessions::{buy, product, save},
};

async fn overview(app: &axum::Router, token: &str) -> Value {
    let reply = get_as("/api/v1/overview", token).send(app).await;
    reply.assert(StatusCode::OK);
    reply.json
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_overview_counts_values_stock_and_open_tasks(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool.clone()).await;
    let empty = overview(&app, &alice.token).await;
    assert_eq!(
        empty,
        json!({
            "items": {
                "totals": { "count": 0, "paid_rappen": 0, "without_paid_price": 0, "borrowed": 0, "disposed": 0 },
                "kinds": [],
            },
            "ammo": { "rounds": 0, "boxes": 0, "value_rappen": 0, "calibres": [] },
            "value_rappen": 0,
            "recent_sessions": [],
            "tasks": {
                "unallocated_sessions": [],
                "unassigned_accessories": 0, "boxes_without_price": 0, "low_stock_calibres": 0,
                "items_to_complete": 0, "data_key_available": true,
            },
            "trash": { "items": 0, "boxes": 0, "sessions": 0, "events": 0 },
        })
    );

    seed(&pool, "alice").await;
    let full = overview(&app, &alice.token).await;
    // Own, active items only in the value; the borrowed and the sold one apart.
    assert_eq!(
        full["items"],
        json!({
            "totals": { "count": 8, "paid_rappen": 561_000, "without_paid_price": 1, "borrowed": 1, "disposed": 1 },
            "kinds": [
                { "kind": "shooting", "count": 3 },
                { "kind": "blade", "count": 1 },
                { "kind": "tool", "count": 1 },
                { "kind": "accessory", "count": 3 },
            ],
        })
    );
    // What the seed's sessions left. 9mm: 240 rounds; .308: 59; .22 LR: 1248 without a price;
    // 7.5x55: 117 (the
    // borrowed rifle shot club ammunition), below its threshold of 200.
    assert_eq!(full["ammo"]["rounds"], 1664);
    assert_eq!(full["ammo"]["boxes"], 13);
    assert_eq!(full["ammo"]["value_rappen"], 22_896);
    let calibres = full["ammo"]["calibres"].as_array().unwrap();
    let mut seen: Vec<(i64, i64, i64, bool)> = calibres
        .iter()
        .map(|c| {
            (
                c["rounds"].as_i64().unwrap(),
                c["value_rappen"].as_i64().unwrap(),
                c["boxes_without_price"].as_i64().unwrap(),
                c["low"].as_bool().unwrap(),
            )
        })
        .collect();
    seen.sort_unstable();
    assert_eq!(
        seen,
        [
            (59, 9_706, 0, false),
            (117, 5_850, 0, true),
            (240, 7_340, 0, false),
            (1248, 0, 3, false),
        ]
    );
    assert_eq!(full["value_rappen"], 583_896);
    assert_eq!(
        full["tasks"],
        json!({
            "unallocated_sessions": [],
            "unassigned_accessories": 1, "boxes_without_price": 3, "low_stock_calibres": 1,
            "items_to_complete": 0, "data_key_available": true,
        })
    );
    // Nothing of a class A value or a name: counts and sums.
    let text = full.to_string();
    for word in ["DEMO-", "MP9", "Muster", "Schützenverein"] {
        assert!(!text.contains(word), "{word}");
    }

    // The trash is counted, and what is in it is in no other number.
    let pistol: String = sqlx::query_scalar(
        "SELECT id::text FROM items WHERE model = 'MP9 Sport' AND inventory_id = $1",
    )
    .bind(alice.inventory)
    .fetch_one(&pool)
    .await
    .unwrap();
    request(Method::DELETE, &format!("/api/v1/items/{pistol}"))
        .token(&alice.token)
        .send(&app)
        .await
        .assert(StatusCode::NO_CONTENT);
    let after = overview(&app, &alice.token).await;
    assert_eq!(
        after["trash"],
        json!({ "items": 1, "boxes": 0, "sessions": 0, "events": 0 })
    );
    assert_eq!(after["items"]["totals"]["count"], 7);
    assert_eq!(after["items"]["totals"]["paid_rappen"], 463_000);
    // Its red dot counts as free while the pistol is in the trash.
    assert_eq!(after["tasks"]["unassigned_accessories"], 2);

    // Bob's inventory is empty, whatever Alice has.
    assert_eq!(overview(&app, &bob.token).await, empty);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_overview_shows_the_last_sessions_and_the_unallocated_rounds(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let category = "Pistolenpatrone";
    let priced = product(&app, &alice, &lists, category, "9mm Luger", "Demo FMJ").await;
    let unpriced = product(&app, &alice, &lists, category, "9mm Luger", "Demo Ohne").await;
    buy(&app, &alice, &priced, 1, 50, Some(1_000), "2026-01-01").await;
    buy(&app, &alice, &unpriced, 1, 50, None, "2026-01-01").await;
    let shot = |date: &str, product: &str, shots: i32| json!({ "date": date, "lines": [{ "ammo_type_id": product, "shots": shots }] });
    // Six sessions: the oldest is not among the last five.
    save(&app, &alice, shot("2026-02-01", &priced, 1)).await;
    let short = save(&app, &alice, shot("2026-02-02", &priced, 60)).await;
    let without = save(&app, &alice, shot("2026-02-03", &unpriced, 5)).await;
    let foreign = save(
        &app,
        &alice,
        json!({ "date": "2026-02-04", "lines": [{ "foreign_ammo": "Demo Leih", "shots": 7 }] }),
    )
    .await;
    let empty = save(&app, &alice, shot("2026-02-05", &priced, 2)).await;
    let free = save(&app, &alice, shot("2026-02-06", &unpriced, 1)).await;

    let seen = overview(&app, &alice.token).await;
    let recent: Vec<(&str, i64, Value, bool)> = seen["recent_sessions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["id"].as_str().unwrap(),
                s["shots"].as_i64().unwrap(),
                s["cost_rappen"].clone(),
                s["cost_incomplete"].as_bool().unwrap(),
            )
        })
        .collect();
    let ids = [&free, &empty, &foreign, &without, &short].map(id);
    assert_eq!(
        recent,
        [
            // A box without a price: not in the cost, and said so.
            (ids[0].as_str(), 1, json!(0), true),
            // Nothing left in the box: all unallocated.
            (ids[1].as_str(), 2, json!(null), true),
            // Foreign ammunition costs nothing here, and nothing is missing.
            (ids[2].as_str(), 7, json!(null), false),
            (ids[3].as_str(), 5, json!(0), true),
            // 49 of the 50 rounds that were left, at 20 Rappen; 11 unallocated.
            (ids[4].as_str(), 60, json!(980), true),
        ]
    );
    // The cost is the session page's.
    assert_eq!(short["cost_rappen"], 980);
    let tasks: Vec<(&str, i64)> = seen["tasks"]["unallocated_sessions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["id"].as_str().unwrap(),
                s["unallocated"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(tasks, [(ids[1].as_str(), 2), (ids[4].as_str(), 11)]);

    // A session in the trash is in neither list; Bob sees nothing of Alice's.
    request(
        Method::DELETE,
        &format!("/api/v1/range-sessions/{}", ids[4]),
    )
    .token(&alice.token)
    .send(&app)
    .await
    .assert(StatusCode::NO_CONTENT);
    let after = overview(&app, &alice.token).await;
    assert_eq!(after["recent_sessions"].as_array().unwrap().len(), 5);
    assert_eq!(
        after["tasks"]["unallocated_sessions"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let other = overview(&app, &bob.token).await;
    assert_eq!(other["recent_sessions"], json!([]));
    assert_eq!(other["tasks"]["unallocated_sessions"], json!([]));
}
