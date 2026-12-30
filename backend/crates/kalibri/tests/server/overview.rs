//! `GET /overview` (M1.14): counts, values, the stock per calibre, the open tasks and the trash
//! of the session's inventory, from the demo seed; another inventory sees none of it.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{
    common::{TwoUsers, get_as, request, two_users},
    demo::seed,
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
            "tasks": {
                "unassigned_accessories": 0, "boxes_without_price": 0, "low_stock_calibres": 0,
                "items_to_complete": 0, "data_key_available": true,
            },
            "trash": { "items": 0, "boxes": 0, "sessions": 0 },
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
    // 9mm: 430 rounds worth 128.55; .308: 90 worth 148.05; .22 LR: 1348 without a price;
    // 7.5x55: 117 worth 58.50, below its threshold of 200.
    assert_eq!(full["ammo"]["rounds"], 1985);
    assert_eq!(full["ammo"]["boxes"], 19);
    assert_eq!(full["ammo"]["value_rappen"], 33_410);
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
            (90, 14_805, 0, false),
            (117, 5_850, 0, true),
            (430, 12_755, 0, false),
            (1348, 0, 3, false),
        ]
    );
    assert_eq!(full["value_rappen"], 594_410);
    assert_eq!(
        full["tasks"],
        json!({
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
        json!({ "items": 1, "boxes": 0, "sessions": 0 })
    );
    assert_eq!(after["items"]["totals"]["count"], 7);
    assert_eq!(after["items"]["totals"]["paid_rappen"], 463_000);
    // Its red dot counts as free while the pistol is in the trash.
    assert_eq!(after["tasks"]["unassigned_accessories"], 2);

    // Bob's inventory is empty, whatever Alice has.
    assert_eq!(overview(&app, &bob.token).await, empty);
}
