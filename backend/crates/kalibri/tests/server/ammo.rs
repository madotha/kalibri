//! Ammunition (M1.8): products, purchases of N boxes with consecutive numbers (also under
//! concurrent purchases), numbers never given twice within a product, renumbering, merging
//! products (refused on a number collision) and list merges that make two products one, the
//! ledger and its bounds on every booking path, the stock per calibre, product and box, the
//! trash, and another inventory answering `404`. Every test ends with [`assert_ledger`].

use std::collections::BTreeSet;

use axum::{
    Router,
    http::{Method, StatusCode},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    common::{Reply, SignedIn, TwoUsers, burst, request, two_users},
    items::{Lists, field_errors, id, list_entry},
};

async fn ammo(app: &Router, user: &SignedIn, method: Method, path: &str, body: Value) -> Reply {
    let mut call = request(method, &format!("/api/v1/ammo{path}")).token(&user.token);
    if !body.is_null() {
        call = call.json(&body);
    }
    call.send(app).await
}

async fn get(app: &Router, user: &SignedIn, path: &str) -> Value {
    let reply = ammo(app, user, Method::GET, path, Value::Null).await;
    reply.assert(StatusCode::OK);
    reply.json
}

/// A made-up product of `calibre` by a made-up brand.
async fn product(
    app: &Router,
    user: &SignedIn,
    lists: &Lists,
    calibre: &str,
    name: &str,
) -> String {
    let brand = brand(app, user).await;
    product_of(app, user, lists, calibre, &brand, name).await
}

async fn brand(app: &Router, user: &SignedIn) -> String {
    let existing = get_lists(app, user).await;
    if let Some(found) = existing["manufacturers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["name"] == "Demo Munition")
    {
        return id(found);
    }
    list_entry(
        app,
        user,
        "manufacturers",
        json!({ "name": "Demo Munition" }),
    )
    .await
}

async fn get_lists(app: &Router, user: &SignedIn) -> Value {
    let reply = request(Method::GET, "/api/v1/lists")
        .token(&user.token)
        .send(app)
        .await;
    reply.assert(StatusCode::OK);
    reply.json
}

async fn product_of(
    app: &Router,
    user: &SignedIn,
    lists: &Lists,
    calibre: &str,
    brand: &str,
    name: &str,
) -> String {
    let reply = ammo(
        app,
        user,
        Method::POST,
        "/types",
        json!({
            "category_id": lists.id("categories", "Pistolenpatrone"),
            "calibre_id": lists.id("calibres", calibre),
            "manufacturer_id": brand,
            "name": name,
        }),
    )
    .await;
    reply.assert(StatusCode::CREATED);
    id(&reply.json)
}

/// Buys `n` boxes of 50 rounds of each product, in that order, and answers the result screen.
async fn buy(app: &Router, user: &SignedIn, lines: &[(&str, i32)], date: &str) -> Value {
    let lines: Vec<Value> = lines
        .iter()
        .map(|(product, n)| json!({ "ammo_type_id": product, "boxes": n, "rounds_per_box": 50 }))
        .collect();
    let reply = ammo(
        app,
        user,
        Method::POST,
        "/purchases",
        json!({ "date": date, "lines": lines }),
    )
    .await;
    reply.assert(StatusCode::CREATED);
    reply.json
}

/// (product, number) of the boxes of a purchase, in the order answered.
fn numbers(purchase: &Value) -> Vec<(String, i64)> {
    purchase["boxes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            (
                b["ammo_type_id"].as_str().unwrap().to_owned(),
                b["box_no"].as_i64().unwrap(),
            )
        })
        .collect()
}

fn box_of(purchase: &Value, product: &str, no: i64) -> Value {
    purchase["boxes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["ammo_type_id"] == product && b["box_no"] == no)
        .cloned()
        .unwrap_or_else(|| panic!("#{no}"))
}

async fn book(app: &Router, user: &SignedIn, box_id: &str, body: Value) -> Reply {
    ammo(
        app,
        user,
        Method::POST,
        &format!("/boxes/{box_id}/movements"),
        body,
    )
    .await
}

/// The whole box as `PUT` takes it, from the box as read.
fn box_input(b: &Value) -> Value {
    let mut input = json!({});
    for key in [
        "box_no",
        "rounds_initial",
        "price_rappen",
        "lot_no",
        "article_no",
        "url",
        "note",
        "version",
    ] {
        input[key] = b[key].clone();
    }
    input
}

async fn renumber(app: &Router, user: &SignedIn, box_id: &str, no: i64) -> Reply {
    let current = get(app, user, &format!("/boxes/{box_id}")).await;
    let mut input = box_input(&current["box"]);
    input["box_no"] = json!(no);
    ammo(app, user, Method::PUT, &format!("/boxes/{box_id}"), input).await
}

fn taken(reply: &Reply) -> Vec<(i64, Option<String>)> {
    reply.assert(StatusCode::CONFLICT);
    assert_eq!(reply.code(), "box_number_taken");
    reply.json["taken"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            (
                t["box_no"].as_i64().unwrap(),
                t["box_id"].as_str().map(str::to_owned),
            )
        })
        .collect()
}

/// The invariants of the whole database: every box holds its size plus the sum of its
/// movements, never below 0 or above its size; every number of a box is recorded for its
/// product; every number given is below the product's next one.
pub(crate) async fn assert_ledger(pool: &PgPool) {
    let drifted: Vec<Uuid> = sqlx::query_scalar(
        "SELECT b.id FROM ammo_boxes b
         LEFT JOIN (SELECT box_id, sum(rounds) AS moved FROM ammo_movements GROUP BY box_id) m
                ON m.box_id = b.id
         WHERE b.rounds_remaining <> b.rounds_initial + coalesce(m.moved, 0)
            OR b.rounds_remaining NOT BETWEEN 0 AND b.rounds_initial
            OR (b.opened_on IS NULL) <> (b.rounds_remaining = b.rounds_initial)
            OR (b.emptied_on IS NULL) <> (b.rounds_remaining > 0)",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    assert!(drifted.is_empty(), "boxes off their ledger: {drifted:?}");
    let unrecorded: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ammo_boxes b
         WHERE NOT EXISTS (SELECT 1 FROM ammo_box_numbers n
                           WHERE n.ammo_type_id = b.ammo_type_id AND n.box_no = b.box_no)",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(unrecorded, 0, "box numbers not recorded");
    let ahead: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ammo_box_numbers n JOIN ammo_types t ON t.id = n.ammo_type_id
         WHERE n.box_no >= t.next_box_no OR n.inventory_id <> t.inventory_id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(ahead, 0, "numbers at or past next_box_no");
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_purchase_gives_each_line_the_next_numbers_of_its_product(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let a = product(&app, &alice, &lists, "9mm Luger", "Demo FMJ 124 gr").await;
    let b = product(&app, &alice, &lists, ".45 ACP", "Demo FMJ 230 gr").await;
    let shop = list_entry(
        &app,
        &alice,
        "vendors",
        json!({ "name": "Demo Laden", "kind": "shop" }),
    )
    .await;
    let reply = ammo(
        &app,
        &alice,
        Method::POST,
        "/purchases",
        json!({
            "date": "2026-03-01", "vendor_id": shop, "shipping_rappen": 900, "note": "Demo",
            "lines": [
                { "ammo_type_id": a, "boxes": 3, "rounds_per_box": 50, "price": { "per_box": 1250 },
                  "lot_no": "DEMO-LOT-1", "article_no": "DEMO-ART-9" },
                { "ammo_type_id": b, "boxes": 2, "rounds_per_box": 25 },
            ],
        }),
    )
    .await;
    reply.assert(StatusCode::CREATED);
    let first = reply.json;
    assert_eq!(
        numbers(&first),
        [
            (b.clone(), 1),
            (b.clone(), 2),
            (a.clone(), 1),
            (a.clone(), 2),
            (a.clone(), 3)
        ]
    );
    assert_eq!(first["purchase"]["shipping_rappen"], 900);
    assert_eq!(first["boxes_rappen"], 3750);
    assert_eq!(first["boxes_without_price"], 2);
    let one = box_of(&first, &a, 1);
    assert_eq!(one["state"], "sealed");
    assert_eq!(one["rounds_remaining"], 50);
    assert_eq!(one["price_per_round"], 250);
    assert_eq!(one["purchase_date"], "2026-03-01");
    assert_eq!(one["vendor_id"], shop.as_str());
    assert_eq!(one["lot_no"], "DEMO-LOT-1");
    // The product's values pre-fill the next purchase, and its number continues.
    let product_a = get(&app, &alice, &format!("/types/{a}")).await;
    assert_eq!(product_a["next_box_no"], 4);
    assert_eq!(product_a["default_rounds"], 50);
    assert_eq!(product_a["default_price_rappen"], 1250);
    assert_eq!(product_a["default_vendor_id"], shop.as_str());
    assert_eq!(product_a["article_no"], "DEMO-ART-9");
    assert_eq!(
        (product_a["rounds"].as_i64(), product_a["boxes"].as_i64()),
        (Some(150), Some(3))
    );
    // The article number of the product is the default of the next box.
    let second = buy(&app, &alice, &[(&a, 2)], "2026-04-01").await;
    assert_eq!(numbers(&second), [(a.clone(), 4), (a.clone(), 5)]);
    assert_eq!(box_of(&second, &a, 4)["article_no"], "DEMO-ART-9");
    let reread = get(
        &app,
        &alice,
        &format!("/purchases/{}", first["purchase"]["id"].as_str().unwrap()),
    )
    .await;
    assert_eq!(reread, first);
    // Refused as a whole: nothing is numbered.
    for (body, errors) in [
        (json!({ "lines": [] }), vec!["lines:required"]),
        (
            json!({ "lines": [{ "ammo_type_id": a, "boxes": 0, "rounds_per_box": 0 }] }),
            vec!["lines[0].boxes:invalid", "lines[0].rounds_per_box:invalid"],
        ),
        (
            json!({ "lines": [{ "ammo_type_id": a, "boxes": 600, "rounds_per_box": 5 },
                              { "ammo_type_id": a, "boxes": 600, "rounds_per_box": 5 }] }),
            vec!["lines:too_many_boxes"],
        ),
    ] {
        let reply = ammo(&app, &alice, Method::POST, "/purchases", body).await;
        assert_eq!(field_errors(&reply), errors);
    }
    let unknown = json!({ "lines": [{ "ammo_type_id": a, "boxes": 1, "rounds_per_box": 5 },
                                     { "ammo_type_id": Uuid::now_v7(), "boxes": 1, "rounds_per_box": 5 }] });
    ammo(&app, &alice, Method::POST, "/purchases", unknown)
        .await
        .assert(StatusCode::NOT_FOUND);
    assert_eq!(
        get(&app, &alice, &format!("/types/{a}")).await["next_box_no"],
        6
    );
    assert_ledger(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_price_is_per_box_per_round_for_all_boxes_or_unknown(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let a = product(&app, &alice, &lists, "9mm Luger", "Demo FMJ").await;
    let line = |n: i32, size: i32, price: Value| json!({ "lines": [{ "ammo_type_id": a, "boxes": n, "rounds_per_box": size, "price": price }] });
    let prices = |reply: &Reply| -> Vec<Value> {
        reply.assert(StatusCode::CREATED);
        reply.json["boxes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["price_rappen"].clone())
            .collect()
    };
    // 0.345 a round, 50 rounds: 17.25 a box; the price per round shown is the typed one.
    let reply = ammo(
        &app,
        &alice,
        Method::POST,
        "/purchases",
        line(2, 50, json!({ "per_round": 345 })),
    )
    .await;
    assert_eq!(prices(&reply), [json!(1725), json!(1725)]);
    assert_eq!(reply.json["boxes"][0]["price_per_round"], 345);
    // 10.00 for three boxes: the earlier number gets the Rappen left over.
    let reply = ammo(
        &app,
        &alice,
        Method::POST,
        "/purchases",
        line(3, 20, json!({ "total": 1000 })),
    )
    .await;
    assert_eq!(prices(&reply), [json!(334), json!(333), json!(333)]);
    assert_eq!(reply.json["boxes_rappen"], 1000);
    assert_eq!(
        numbers(&reply.json).iter().map(|n| n.1).collect::<Vec<_>>(),
        [3, 4, 5]
    );
    // Unknown: empty, counted apart, and the product keeps its last known price.
    let reply = ammo(
        &app,
        &alice,
        Method::POST,
        "/purchases",
        line(1, 20, Value::Null),
    )
    .await;
    assert_eq!(prices(&reply), [Value::Null]);
    assert_eq!(reply.json["boxes"][0]["price_per_round"], Value::Null);
    assert_eq!(
        (
            reply.json["boxes_rappen"].as_i64(),
            reply.json["boxes_without_price"].as_i64()
        ),
        (Some(0), Some(1))
    );
    assert_eq!(
        get(&app, &alice, &format!("/types/{a}")).await["default_price_rappen"],
        334
    );
    // Outside the bounds of the calculation: refused, never cut off.
    for price in [
        json!({ "per_box": -1 }),
        json!({ "total": 9_007_199_254_740_992_i64 }),
        json!({ "per_round": -5 }),
        json!({ "per_hour": 5 }),
    ] {
        let reply = ammo(
            &app,
            &alice,
            Method::POST,
            "/purchases",
            line(2, 20, price.clone()),
        )
        .await;
        if price.get("per_hour").is_some() {
            assert_eq!(field_errors(&reply), ["body:invalid"]);
        } else {
            assert_eq!(field_errors(&reply), ["lines[0].price:invalid"], "{price}");
        }
    }
    assert_ledger(&pool).await;
}

/// Parallel purchases in the concurrency test.
const PURCHASES: i64 = 8;

/// Real parallel purchases of the same products, with the lines in either order: every number
/// once, each line's numbers one after the other, nothing skipped.
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn concurrent_purchases_give_every_number_once_and_each_line_consecutive_numbers(
    pool: PgPool,
) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let a = product(&app, &alice, &lists, "9mm Luger", "Demo A").await;
    let b = product(&app, &alice, &lists, "9mm Luger", "Demo B").await;
    let calls = (0..PURCHASES)
        .map(|i| {
            let lines = if i % 2 == 0 {
                json!([{ "ammo_type_id": a, "boxes": 3, "rounds_per_box": 50 },
                       { "ammo_type_id": b, "boxes": 2, "rounds_per_box": 50 }])
            } else {
                json!([{ "ammo_type_id": b, "boxes": 2, "rounds_per_box": 50 },
                       { "ammo_type_id": a, "boxes": 3, "rounds_per_box": 50 }])
            };
            request(Method::POST, "/api/v1/ammo/purchases")
                .token(&alice.token)
                .json(&json!({ "date": "2026-05-01", "lines": lines }))
        })
        .collect();
    let replies = burst(&app, calls).await;
    let mut given: Vec<(String, i64)> = Vec::new();
    for reply in &replies {
        reply.assert(StatusCode::CREATED);
        let own = numbers(&reply.json);
        for (product, n) in [(&a, 3), (&b, 2)] {
            let mut mine: Vec<i64> = own
                .iter()
                .filter(|(p, _)| p == product)
                .map(|(_, no)| *no)
                .collect();
            mine.sort_unstable();
            assert_eq!(mine.len(), n);
            assert!(
                mine.windows(2).all(|w| w[1] == w[0] + 1),
                "not consecutive: {mine:?}"
            );
        }
        given.extend(own);
    }
    for (product, per) in [(&a, 3_i64), (&b, 2)] {
        let all: BTreeSet<i64> = given
            .iter()
            .filter(|(p, _)| p == product)
            .map(|(_, n)| *n)
            .collect();
        let expected: BTreeSet<i64> = (1..=per * PURCHASES).collect();
        assert_eq!(all, expected);
        assert_eq!(
            given.iter().filter(|(p, _)| p == product).count(),
            expected.len()
        );
        let next = get(&app, &alice, &format!("/types/{product}")).await["next_box_no"].as_i64();
        assert_eq!(next, Some(per * PURCHASES + 1));
    }
    assert_ledger(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_number_is_never_given_twice_within_a_product(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let a = product(&app, &alice, &lists, "9mm Luger", "Demo A").await;
    let other = product(&app, &alice, &lists, "9mm Luger", "Demo B").await;
    let bought = buy(&app, &alice, &[(&a, 3)], "2026-03-01").await;
    let (one, two, three) = (
        id(&box_of(&bought, &a, 1)),
        id(&box_of(&bought, &a, 2)),
        id(&box_of(&bought, &a, 3)),
    );
    // A number typed past the next one moves it; the old number stays given.
    let reply = renumber(&app, &alice, &three, 10).await;
    reply.assert(StatusCode::OK);
    assert_eq!(reply.json["box"]["box_no"], 10);
    assert_eq!(
        get(&app, &alice, &format!("/types/{a}")).await["next_box_no"],
        11
    );
    assert_eq!(
        numbers(&buy(&app, &alice, &[(&a, 1)], "2026-03-02").await),
        [(a.clone(), 11)]
    );
    // A gap that was never given can be typed; the next number stays.
    renumber(&app, &alice, &three, 7)
        .await
        .assert(StatusCode::OK);
    assert_eq!(
        get(&app, &alice, &format!("/types/{a}")).await["next_box_no"],
        12
    );
    // Given before: refused with the box that has it, or none when it has none any more.
    assert_eq!(
        taken(&renumber(&app, &alice, &three, 1).await),
        [(1, Some(one.clone()))]
    );
    assert_eq!(taken(&renumber(&app, &alice, &three, 3).await), [(3, None)]);
    assert_eq!(
        taken(&renumber(&app, &alice, &three, 10).await),
        [(10, None)]
    );
    // Renumbering to its own number changes nothing.
    renumber(&app, &alice, &three, 7)
        .await
        .assert(StatusCode::OK);
    // Deleted for good (30 days in the trash), the number stays given.
    ammo(
        &app,
        &alice,
        Method::DELETE,
        &format!("/boxes/{two}"),
        Value::Null,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    sqlx::query("UPDATE ammo_boxes SET deleted_at = now() - interval '31 days' WHERE id = $1")
        .bind(Uuid::parse_str(&two).unwrap())
        .execute(&pool)
        .await
        .unwrap();
    ammo(
        &app,
        &alice,
        Method::DELETE,
        &format!("/boxes/{one}"),
        Value::Null,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM ammo_boxes WHERE id = $1")
        .bind(Uuid::parse_str(&two).unwrap())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
    assert_eq!(taken(&renumber(&app, &alice, &three, 2).await), [(2, None)]);
    assert_eq!(
        numbers(&buy(&app, &alice, &[(&a, 1)], "2026-03-03").await),
        [(a.clone(), 12)]
    );
    // Another product counts on its own.
    let theirs = buy(&app, &alice, &[(&other, 1)], "2026-03-03").await;
    renumber(&app, &alice, &id(&box_of(&theirs, &other, 1)), 2)
        .await
        .assert(StatusCode::OK);
    // The database holds the rule whatever writes: no record removed, next_box_no never down,
    // no number twice.
    let a_id = Uuid::parse_str(&a).unwrap();
    for statement in [
        "DELETE FROM ammo_box_numbers WHERE ammo_type_id = $1",
        "UPDATE ammo_box_numbers SET box_no = box_no + 100 WHERE ammo_type_id = $1",
        "UPDATE ammo_types SET next_box_no = 1 WHERE id = $1",
        "UPDATE ammo_boxes SET box_no = 2 WHERE ammo_type_id = $1 AND box_no = 7",
        "INSERT INTO ammo_boxes (inventory_id, ammo_type_id, box_no, purchase_id, rounds_initial)
         SELECT inventory_id, ammo_type_id, 3, purchase_id, 50 FROM ammo_boxes
         WHERE ammo_type_id = $1 LIMIT 1",
    ] {
        let refused = sqlx::query(statement).bind(a_id).execute(&pool).await;
        assert!(refused.is_err(), "{statement}");
    }
    assert_ledger(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn merging_products_moves_boxes_and_is_refused_on_a_number_collision(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let keep = product(&app, &alice, &lists, "9mm Luger", "Demo FMJ 124").await;
    let twin = product(&app, &alice, &lists, "9mm Luger", "Demo FMJ 124 gr").await;
    let elsewhere = product(&app, &alice, &lists, ".45 ACP", "Demo FMJ 230").await;
    let kept = buy(&app, &alice, &[(&keep, 3)], "2026-01-01").await;
    let moved = buy(&app, &alice, &[(&twin, 2)], "2026-02-01").await;
    let twin_one = id(&box_of(&moved, &twin, 1));
    let twin_two = id(&box_of(&moved, &twin, 2));
    book(
        &app,
        &alice,
        &twin_one,
        json!({ "reason": "given", "rounds": -5, "date": "2026-02-02" }),
    )
    .await
    .assert(StatusCode::CREATED);
    let merge = |from: &str, into: &str| {
        let path = format!("/types/{from}/merge");
        let body = json!({ "into_id": into });
        let app = app.clone();
        let token = alice.token.clone();
        async move {
            request(Method::POST, &format!("/api/v1/ammo{path}"))
                .token(&token)
                .json(&body)
                .send(&app)
                .await
        }
    };
    let refused = merge(&twin, &keep).await;
    assert_eq!(
        taken(&refused),
        [
            (1, Some(id(&box_of(&kept, &keep, 1)))),
            (2, Some(id(&box_of(&kept, &keep, 2))))
        ]
    );
    let other_calibre = merge(&twin, &elsewhere).await;
    other_calibre.assert(StatusCode::CONFLICT);
    assert_eq!(other_calibre.code(), "merge_mismatch");
    assert_eq!(
        field_errors(&merge(&twin, &twin).await),
        ["into_id:invalid"]
    );
    // Renumbered past the other product's numbers, they move with their movements.
    renumber(&app, &alice, &twin_one, 7)
        .await
        .assert(StatusCode::OK);
    renumber(&app, &alice, &twin_two, 8)
        .await
        .assert(StatusCode::OK);
    let reply = merge(&twin, &keep).await;
    reply.assert(StatusCode::OK);
    assert_eq!(reply.json["next_box_no"], 9);
    assert_eq!(
        (reply.json["boxes"].as_i64(), reply.json["rounds"].as_i64()),
        (Some(5), Some(245))
    );
    ammo(
        &app,
        &alice,
        Method::GET,
        &format!("/types/{twin}"),
        Value::Null,
    )
    .await
    .assert(StatusCode::NOT_FOUND);
    let one = get(&app, &alice, &format!("/boxes/{twin_one}")).await;
    assert_eq!(one["box"]["ammo_type_id"], keep.as_str());
    assert_eq!(one["box"]["purchase_id"], moved["purchase"]["id"]);
    assert_eq!(one["movements"].as_array().unwrap().len(), 1);
    // The numbers the twin gave (1 and 2) stay given in the product that stays: no box of it
    // can take them, and the next number continues after all of them.
    assert_eq!(
        numbers(&buy(&app, &alice, &[(&keep, 1)], "2026-03-01").await),
        [(keep.clone(), 9)]
    );
    assert_ledger(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn every_booking_path_keeps_the_ledger_within_the_box(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let a = product(&app, &alice, &lists, "9mm Luger", "Demo A").await;
    let bought = buy(&app, &alice, &[(&a, 2)], "2026-03-01").await;
    let first = id(&box_of(&bought, &a, 1));
    let second = id(&box_of(&bought, &a, 2));
    // Out of the box, each reason; a box bought partly empty gets its opening.
    for (reason, rounds, date) in [
        ("opening", -10, "2026-03-01"),
        ("given", -5, "2026-03-05"),
        ("defective", -1, "2026-03-06"),
        ("lost", -2, "2026-03-07"),
        ("adjustment", 3, "2026-03-08"),
    ] {
        book(
            &app,
            &alice,
            &first,
            json!({ "reason": reason, "rounds": rounds, "date": date, "note": "Demo" }),
        )
        .await
        .assert(StatusCode::CREATED);
        assert_ledger(&pool).await;
    }
    let detail = get(&app, &alice, &format!("/boxes/{first}")).await;
    assert_eq!(detail["box"]["rounds_remaining"], 35);
    assert_eq!(detail["box"]["rounds_used"], 15);
    assert_eq!(detail["box"]["state"], "open");
    assert_eq!(detail["box"]["opened_on"], "2026-03-01");
    assert_eq!(detail["movements"].as_array().unwrap().len(), 5);
    // Never below 0, never above the size; only a correction puts rounds back.
    for (body, error) in [
        (
            json!({ "reason": "lost", "rounds": -36 }),
            "rounds:out_of_box",
        ),
        (
            json!({ "reason": "adjustment", "rounds": 16 }),
            "rounds:out_of_box",
        ),
        (json!({ "reason": "given", "rounds": 5 }), "rounds:invalid"),
        (
            json!({ "reason": "adjustment", "rounds": 0 }),
            "rounds:invalid",
        ),
        (
            json!({ "reason": "lost", "rounds": -2_000_000 }),
            "rounds:invalid",
        ),
    ] {
        assert_eq!(
            field_errors(&book(&app, &alice, &first, body).await),
            [error]
        );
    }
    assert_eq!(
        field_errors(
            &book(
                &app,
                &alice,
                &first,
                json!({ "reason": "session", "rounds": -1 })
            )
            .await
        ),
        ["reason:invalid"],
        "only a session books its rounds"
    );
    // The size can be corrected, not below what is used; the remaining rounds follow.
    let mut input = box_input(&detail["box"]);
    input["rounds_initial"] = json!(14);
    let reply = ammo(
        &app,
        &alice,
        Method::PUT,
        &format!("/boxes/{first}"),
        input.clone(),
    )
    .await;
    assert_eq!(field_errors(&reply), ["rounds_initial:invalid"]);
    input["rounds_initial"] = json!(60);
    let reply = ammo(
        &app,
        &alice,
        Method::PUT,
        &format!("/boxes/{first}"),
        input.clone(),
    )
    .await;
    reply.assert(StatusCode::OK);
    assert_eq!(reply.json["box"]["rounds_remaining"], 45);
    // A stale version shows the box as it is.
    let stale = ammo(&app, &alice, Method::PUT, &format!("/boxes/{first}"), input).await;
    stale.assert(StatusCode::CONFLICT);
    assert_eq!(stale.json["current"]["box"]["rounds_initial"], 60);
    assert_ledger(&pool).await;
    // The stock count books one adjustment per changed box, or nothing when a box changed.
    let count_path = format!("/types/{a}/stock-count");
    let count = |boxes: Value| {
        ammo(
            &app,
            &alice,
            Method::POST,
            &count_path,
            json!({ "date": "2026-04-01", "boxes": boxes }),
        )
    };
    let changed = count(
        json!([{ "box_id": first, "rounds_before": 44, "counted": 40 },
                               { "box_id": second, "rounds_before": 50, "counted": 0 }]),
    )
    .await;
    changed.assert(StatusCode::CONFLICT);
    assert_eq!(changed.code(), "stock_changed");
    assert_eq!(
        get(&app, &alice, &format!("/boxes/{second}")).await["box"]["rounds_remaining"],
        50
    );
    let too_many = count(json!([{ "box_id": first, "rounds_before": 45, "counted": 61 }])).await;
    assert_eq!(field_errors(&too_many), ["boxes[0].counted:out_of_box"]);
    let counted = count(
        json!([{ "box_id": first, "rounds_before": 45, "counted": 45 },
                               { "box_id": second, "rounds_before": 50, "counted": 0 }]),
    )
    .await;
    counted.assert(StatusCode::OK);
    assert_eq!(counted.json[1]["state"], "empty");
    assert_eq!(counted.json[1]["emptied_on"], "2026-04-01");
    assert_eq!(
        get(&app, &alice, &format!("/boxes/{first}")).await["movements"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    let empty = get(&app, &alice, &format!("/boxes/{second}")).await;
    assert_eq!(empty["movements"][0]["reason"], "adjustment");
    assert_eq!(empty["movements"][0]["rounds"], -50);
    assert_ledger(&pool).await;
    // The database keeps the box from its ledger, whatever writes: a remaining count written
    // by hand is recomputed, a movement is never changed, and none leaves the box below 0.
    let first_id = Uuid::parse_str(&first).unwrap();
    sqlx::query("UPDATE ammo_boxes SET rounds_remaining = 1 WHERE id = $1")
        .bind(first_id)
        .execute(&pool)
        .await
        .unwrap();
    assert_ledger(&pool).await;
    for statement in [
        "UPDATE ammo_movements SET rounds = -1 WHERE box_id = $1",
        "INSERT INTO ammo_movements (inventory_id, box_id, rounds, reason, date)
         SELECT inventory_id, id, -46, 'lost', '2026-05-01' FROM ammo_boxes WHERE id = $1",
        "INSERT INTO ammo_movements (inventory_id, box_id, rounds, reason, date)
         SELECT inventory_id, id, 16, 'adjustment', '2026-05-01' FROM ammo_boxes WHERE id = $1",
        "INSERT INTO ammo_movements (inventory_id, box_id, rounds, reason, date)
         SELECT inventory_id, id, 1, 'given', '2026-05-01' FROM ammo_boxes WHERE id = $1",
        "UPDATE ammo_boxes SET rounds_initial = 10 WHERE id = $1",
    ] {
        let refused = sqlx::query(statement).bind(first_id).execute(&pool).await;
        assert!(refused.is_err(), "{statement}");
    }
    assert_ledger(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn stock_per_calibre_product_and_box_oldest_first(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let a = product(&app, &alice, &lists, "9mm Luger", "Demo A").await;
    let b = product(&app, &alice, &lists, "9mm Luger", "Demo B").await;
    let c = product(&app, &alice, &lists, ".45 ACP", "Demo C").await;
    let newer = buy(&app, &alice, &[(&a, 2)], "2026-05-01").await;
    let older = buy(&app, &alice, &[(&a, 1)], "2026-01-01").await;
    let priced = ammo(
        &app,
        &alice,
        Method::POST,
        "/purchases",
        json!({ "date": "2026-02-01", "lines": [{ "ammo_type_id": b, "boxes": 1, "rounds_per_box": 3, "price": { "per_box": 100 } }] }),
    )
    .await;
    priced.assert(StatusCode::CREATED);
    buy(&app, &alice, &[(&c, 1)], "2026-02-01").await;
    // A started box comes first, then the oldest, then by number.
    let started = id(&box_of(&newer, &a, 2));
    book(
        &app,
        &alice,
        &started,
        json!({ "reason": "lost", "rounds": -10 }),
    )
    .await
    .assert(StatusCode::CREATED);
    let b_box = id(&priced.json["boxes"][0]);
    book(
        &app,
        &alice,
        &b_box,
        json!({ "reason": "given", "rounds": -1 }),
    )
    .await
    .assert(StatusCode::CREATED);
    let of_a = get(&app, &alice, &format!("/boxes?ammo_type_id={a}")).await;
    let order: Vec<i64> = of_a
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["box_no"].as_i64().unwrap())
        .collect();
    assert_eq!(order, [2, 3, 1]);
    assert_eq!(id(&of_a[1]), id(&box_of(&older, &a, 3)));
    // Empty boxes leave the stock and are listed apart.
    let c_box = get(&app, &alice, &format!("/boxes?ammo_type_id={c}")).await[0].clone();
    book(
        &app,
        &alice,
        &id(&c_box),
        json!({ "reason": "given", "rounds": -50 }),
    )
    .await
    .assert(StatusCode::CREATED);
    assert_eq!(
        get(&app, &alice, &format!("/boxes?ammo_type_id={c}")).await,
        json!([])
    );
    assert_eq!(
        get(
            &app,
            &alice,
            &format!("/boxes?ammo_type_id={c}&state=empty")
        )
        .await
        .as_array()
        .unwrap()
        .len(),
        1
    );
    assert_eq!(
        get(&app, &alice, "/boxes?state=all")
            .await
            .as_array()
            .unwrap()
            .len(),
        5
    );
    let nine = lists.id("calibres", "9mm Luger");
    assert_eq!(
        get(&app, &alice, &format!("/boxes?calibre_id={nine}"))
            .await
            .as_array()
            .unwrap()
            .len(),
        4
    );
    ammo(&app, &alice, Method::GET, "/boxes?state=open", Value::Null)
        .await
        .assert(StatusCode::UNPROCESSABLE_ENTITY);
    // Per product.
    let product_a = get(&app, &alice, &format!("/types/{a}")).await;
    assert_eq!(
        (
            product_a["rounds"].as_i64(),
            product_a["boxes"].as_i64(),
            product_a["open_boxes"].as_i64()
        ),
        (Some(140), Some(3), Some(1))
    );
    // Per calibre: rounds, value of the boxes with a price (2 of 3 rounds of 1.00: 0.67),
    // the boxes without one, and low stock against the threshold.
    sqlx::query("UPDATE calibres SET low_stock_rounds = 200 WHERE id = $1")
        .bind(Uuid::parse_str(&nine).unwrap())
        .execute(&pool)
        .await
        .unwrap();
    let stock = get(&app, &alice, "/stock").await;
    let calibres = stock["calibres"].as_array().unwrap();
    assert_eq!(calibres.len(), 1, "{stock}");
    assert_eq!(
        calibres[0],
        json!({ "calibre_id": nine, "rounds": 142, "boxes": 4, "open_boxes": 2, "value_rappen": 67,
                "boxes_without_price": 3, "low_stock_rounds": 200, "low": true })
    );
    assert_ledger(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_calibre_is_low_below_its_threshold_and_boxes_in_the_trash_do_not_count(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let a = product(&app, &alice, &lists, "9mm Luger", "Demo A").await;
    // Two boxes of 50.
    let bought = buy(&app, &alice, &[(&a, 2)], "2026-03-01").await;
    let nine = lists.id("calibres", "9mm Luger");
    let special = lists.id("calibres", ".38 Special");
    let set = async |calibre: &str, threshold: Option<i64>, version: i64| {
        let listed = get_lists(&app, &alice).await;
        let name = listed["calibres"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == calibre)
            .unwrap()["name"]
            .clone();
        request(Method::PUT, &format!("/api/v1/lists/calibres/{calibre}"))
            .token(&alice.token)
            .json(
                &json!({ "name": name, "low_stock_rounds": threshold, "version": version,
                           "aliases": [], "accepts": [], "hidden": false }),
            )
            .send(&app)
            .await
            .assert(StatusCode::OK);
    };
    let marks = async || {
        let stock = get(&app, &alice, "/stock").await;
        let mut marks: Vec<(String, i64, bool)> = stock["calibres"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                (
                    c["calibre_id"].as_str().unwrap().to_owned(),
                    c["rounds"].as_i64().unwrap(),
                    c["low"].as_bool().unwrap(),
                )
            })
            .collect();
        marks.sort_by_key(|(_, rounds, _)| *rounds);
        marks
    };
    let of_nine = |rounds, low| (nine.clone(), rounds, low);

    // No threshold, never low; at the threshold not yet, one below it is.
    assert_eq!(marks().await, [of_nine(100, false)]);
    set(&nine, Some(100), 1).await;
    assert_eq!(marks().await, [of_nine(100, false)]);
    set(&nine, Some(101), 2).await;
    assert_eq!(marks().await, [of_nine(100, true)]);
    set(&nine, Some(51), 3).await;
    // A calibre without any box is listed and low once it has a threshold.
    set(&special, Some(1), 1).await;
    assert_eq!(
        marks().await,
        [(special.clone(), 0, true), of_nine(100, false)]
    );
    // A box in the trash is no stock.
    let second = id(&box_of(&bought, &a, 2));
    ammo(
        &app,
        &alice,
        Method::DELETE,
        &format!("/boxes/{second}"),
        Value::Null,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    set(&special, None, 2).await;
    assert_eq!(marks().await, [of_nine(50, true)]);
    assert_ledger(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_box_in_the_trash_leaves_the_stock_and_comes_back_with_its_ledger(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let a = product(&app, &alice, &lists, "9mm Luger", "Demo A").await;
    let bought = buy(&app, &alice, &[(&a, 1)], "2026-03-01").await;
    let only = id(&box_of(&bought, &a, 1));
    book(
        &app,
        &alice,
        &only,
        json!({ "reason": "lost", "rounds": -4 }),
    )
    .await
    .assert(StatusCode::CREATED);
    let path = format!("/boxes/{only}");
    ammo(&app, &alice, Method::DELETE, &path, Value::Null)
        .await
        .assert(StatusCode::NO_CONTENT);
    ammo(&app, &alice, Method::DELETE, &path, Value::Null)
        .await
        .assert(StatusCode::NOT_FOUND);
    ammo(&app, &alice, Method::GET, &path, Value::Null)
        .await
        .assert(StatusCode::NOT_FOUND);
    book(
        &app,
        &alice,
        &only,
        json!({ "reason": "lost", "rounds": -1 }),
    )
    .await
    .assert(StatusCode::NOT_FOUND);
    assert_eq!(get(&app, &alice, "/boxes?state=all").await, json!([]));
    assert_eq!(get(&app, &alice, &format!("/types/{a}")).await["rounds"], 0);
    // The product cannot go while it has a box, also one in the trash.
    let reply = ammo(
        &app,
        &alice,
        Method::DELETE,
        &format!("/types/{a}"),
        Value::Null,
    )
    .await;
    reply.assert(StatusCode::CONFLICT);
    assert_eq!(reply.code(), "in_use");
    let restored = ammo(
        &app,
        &alice,
        Method::POST,
        &format!("{path}/restore"),
        Value::Null,
    )
    .await;
    restored.assert(StatusCode::OK);
    assert_eq!(restored.json["box"]["rounds_remaining"], 46);
    assert_eq!(restored.json["movements"].as_array().unwrap().len(), 1);
    // Deleted for good after 30 days, with its movements and its purchase, which has no other box.
    ammo(&app, &alice, Method::DELETE, &path, Value::Null)
        .await
        .assert(StatusCode::NO_CONTENT);
    sqlx::query("UPDATE ammo_boxes SET deleted_at = now() - interval '31 days'")
        .execute(&pool)
        .await
        .unwrap();
    ammo(
        &app,
        &alice,
        Method::POST,
        &format!("{path}/restore"),
        Value::Null,
    )
    .await
    .assert(StatusCode::NOT_FOUND);
    let next = buy(&app, &alice, &[(&a, 1)], "2026-03-02").await;
    ammo(
        &app,
        &alice,
        Method::DELETE,
        &format!("/boxes/{}", id(&box_of(&next, &a, 2))),
        Value::Null,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    for table in ["ammo_boxes", "ammo_movements"] {
        let left: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM {table} WHERE {} = $1",
            if table == "ammo_boxes" {
                "id"
            } else {
                "box_id"
            }
        )))
        .bind(Uuid::parse_str(&only).unwrap())
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(left, 0, "{table}");
    }
    ammo(
        &app,
        &alice,
        Method::GET,
        &format!("/purchases/{}", bought["purchase"]["id"].as_str().unwrap()),
        Value::Null,
    )
    .await
    .assert(StatusCode::NOT_FOUND);
    // A product without boxes can go.
    let unused = product(&app, &alice, &lists, ".45 ACP", "Demo unused").await;
    ammo(
        &app,
        &alice,
        Method::DELETE,
        &format!("/types/{unused}"),
        Value::Null,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    assert_ledger(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_product_is_checked_and_changed_with_its_version(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let brand = brand(&app, &alice).await;
    let base = json!({
        "category_id": lists.id("categories", "Armbrustbolzen"),
        "calibre_id": lists.id("calibres", "9mm Luger"),
        "manufacturer_id": brand,
        "name": "Demo Bolzen 20 Zoll",
        "bullet_weight_tenths_gr": 4000,
        "url": "https://example.invalid/demo",
    });
    let reply = ammo(&app, &alice, Method::POST, "/types", base.clone()).await;
    reply.assert(StatusCode::CREATED);
    let created = reply.json;
    // Reusable from the category; the weight in tenths of a grain.
    assert_eq!(
        (
            created["reusable"].as_bool(),
            created["bullet_weight_tenths_gr"].as_i64()
        ),
        (Some(true), Some(4000))
    );
    assert_eq!(created["next_box_no"], 1);
    // The same description in another spelling, a category of items, bad values.
    let mut twin = base.clone();
    twin["name"] = json!("demo bolzen 20-zoll");
    assert_eq!(
        field_errors(&ammo(&app, &alice, Method::POST, "/types", twin).await),
        ["name:taken"]
    );
    let mut wrong = base.clone();
    wrong["category_id"] = json!(lists.firearm());
    assert_eq!(
        field_errors(&ammo(&app, &alice, Method::POST, "/types", wrong).await),
        ["category_id:invalid"]
    );
    let mut bad = base.clone();
    bad["name"] = json!(" ");
    bad["bullet_weight_tenths_gr"] = json!(0);
    bad["default_rounds"] = json!(0);
    bad["url"] = json!("javascript:alert(1)");
    bad["default_price_rappen"] = json!(-1);
    assert_eq!(
        field_errors(&ammo(&app, &alice, Method::POST, "/types", bad).await),
        [
            "name:required",
            "bullet_weight_tenths_gr:invalid",
            "default_rounds:invalid",
            "default_price_rappen:invalid",
            "url:invalid"
        ]
    );
    let path = format!("/types/{}", id(&created));
    let mut update = base.clone();
    update["name"] = json!("Demo Bolzen 22 Zoll");
    update["reusable"] = json!(false);
    assert_eq!(
        field_errors(&ammo(&app, &alice, Method::PUT, &path, update.clone()).await),
        ["version:required"]
    );
    update["version"] = json!(1);
    let changed = ammo(&app, &alice, Method::PUT, &path, update.clone()).await;
    changed.assert(StatusCode::OK);
    assert_eq!(
        (
            changed.json["name"].as_str(),
            changed.json["reusable"].as_bool()
        ),
        (Some("Demo Bolzen 22 Zoll"), Some(false))
    );
    let stale = ammo(&app, &alice, Method::PUT, &path, update).await;
    stale.assert(StatusCode::CONFLICT);
    assert_eq!(stale.json["current"]["version"], 2);
    // A purchase changes the values for the next one: an open editor is stale.
    buy(&app, &alice, &[(&id(&created), 1)], "2026-03-01").await;
    assert_eq!(get(&app, &alice, &path).await["version"], 3);
    assert_eq!(
        get(&app, &alice, "/types").await.as_array().unwrap().len(),
        1
    );
    assert_ledger(&pool).await;
}

/// Merging brands or calibres can make two products one: they are merged like products, and
/// refused as a whole on a number collision. Vendors and categories move.
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn list_merges_move_products_and_purchases(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let upper = list_entry(
        &app,
        &alice,
        "manufacturers",
        json!({ "name": "DEMO WERK" }),
    )
    .await;
    let lower = list_entry(
        &app,
        &alice,
        "manufacturers",
        json!({ "name": "Demo Werk AG" }),
    )
    .await;
    let shop = list_entry(
        &app,
        &alice,
        "vendors",
        json!({ "name": "Demo Laden", "kind": "shop" }),
    )
    .await;
    let club = list_entry(
        &app,
        &alice,
        "vendors",
        json!({ "name": "Demo Verein", "kind": "club" }),
    )
    .await;
    let a = product_of(&app, &alice, &lists, "9mm Luger", &upper, "Demo FMJ").await;
    let b = product_of(&app, &alice, &lists, "9mm Luger", &lower, "Demo FMJ").await;
    let other = product_of(&app, &alice, &lists, ".45 ACP", &upper, "Demo FMJ").await;
    buy(&app, &alice, &[(&a, 2)], "2026-01-01").await;
    let theirs = ammo(
        &app,
        &alice,
        Method::POST,
        "/purchases",
        json!({ "vendor_id": shop, "lines": [{ "ammo_type_id": b, "boxes": 1, "rounds_per_box": 50 }] }),
    )
    .await;
    theirs.assert(StatusCode::CREATED);
    let list_merge = |list: &str, from: &str, into: &str| {
        let path = format!("/api/v1/lists/entries/{list}/{from}/merge");
        let body = json!({ "into_id": into });
        let app = app.clone();
        let token = alice.token.clone();
        async move {
            request(Method::POST, &path)
                .token(&token)
                .json(&body)
                .send(&app)
                .await
        }
    };
    // Both have #1: refused, nothing changes.
    let refused = list_merge("manufacturers", &lower, &upper).await;
    assert_eq!(taken(&refused).iter().map(|t| t.0).collect::<Vec<_>>(), [1]);
    assert_eq!(
        get(&app, &alice, &format!("/types/{b}")).await["manufacturer_id"],
        lower.as_str()
    );
    let b_box = id(&theirs.json["boxes"][0]);
    renumber(&app, &alice, &b_box, 5)
        .await
        .assert(StatusCode::OK);
    list_merge("manufacturers", &lower, &upper)
        .await
        .assert(StatusCode::NO_CONTENT);
    ammo(
        &app,
        &alice,
        Method::GET,
        &format!("/types/{b}"),
        Value::Null,
    )
    .await
    .assert(StatusCode::NOT_FOUND);
    let merged = get(&app, &alice, &format!("/types/{a}")).await;
    assert_eq!(
        (merged["boxes"].as_i64(), merged["next_box_no"].as_i64()),
        (Some(3), Some(6))
    );
    assert_eq!(
        get(&app, &alice, &format!("/types/{other}")).await["manufacturer_id"],
        upper.as_str()
    );
    // Vendors: the purchases and the products' defaults move.
    list_merge("vendors", &shop, &club)
        .await
        .assert(StatusCode::NO_CONTENT);
    let purchase = get(
        &app,
        &alice,
        &format!(
            "/purchases/{}",
            theirs.json["purchase"]["id"].as_str().unwrap()
        ),
    )
    .await;
    assert_eq!(purchase["purchase"]["vendor_id"], club.as_str());
    assert_eq!(
        get(&app, &alice, &format!("/types/{a}")).await["default_vendor_id"],
        club.as_str()
    );
    // Calibres: the product of the calibre that goes joins its twin.
    let nine = lists.id("calibres", "9mm Luger");
    let forty_five = lists.id("calibres", ".45 ACP");
    list_merge("calibres", &forty_five, &nine)
        .await
        .assert(StatusCode::NO_CONTENT);
    ammo(
        &app,
        &alice,
        Method::GET,
        &format!("/types/{other}"),
        Value::Null,
    )
    .await
    .assert(StatusCode::NOT_FOUND);
    // Categories of ammunition.
    let rifle = lists.id("categories", "Gewehrpatrone");
    let pistol = lists.id("categories", "Pistolenpatrone");
    list_merge("categories", &pistol, &rifle)
        .await
        .assert(StatusCode::NO_CONTENT);
    assert_eq!(
        get(&app, &alice, &format!("/types/{a}")).await["category_id"],
        rifle.as_str()
    );
    // A list entry a product or purchase uses cannot be deleted.
    let delete = request(
        Method::DELETE,
        &format!("/api/v1/lists/entries/vendors/{club}"),
    )
    .token(&alice.token)
    .send(&app)
    .await;
    assert_eq!(delete.code(), "in_use");
    assert_ledger(&pool).await;
}

/// Every ammunition route with the other user's IDs: `404`, as for an unknown ID, and nothing
/// of hers changes (security-and-privacy 4.2).
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn another_inventory_answers_404_on_every_ammo_route(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool.clone()).await;
    let hers = Lists::of(&app, &alice).await;
    let his = Lists::of(&app, &bob).await;
    let her_product = product(&app, &alice, &hers, "9mm Luger", "Demo A").await;
    let his_product = product(&app, &bob, &his, "9mm Luger", "Demo B").await;
    let bought = buy(&app, &alice, &[(&her_product, 2)], "2026-03-01").await;
    let her_box = id(&box_of(&bought, &her_product, 1));
    let trashed = id(&box_of(&bought, &her_product, 2));
    ammo(
        &app,
        &alice,
        Method::DELETE,
        &format!("/boxes/{trashed}"),
        Value::Null,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    let purchase = bought["purchase"]["id"].as_str().unwrap().to_owned();
    let before_types = get(&app, &alice, "/types").await;
    let before_box = get(&app, &alice, &format!("/boxes/{her_box}")).await;
    let product_input = json!({
        "category_id": his.id("categories", "Pistolenpatrone"), "calibre_id": his.id("calibres", "9mm Luger"),
        "manufacturer_id": brand(&app, &bob).await, "name": "Mine now", "version": 1,
    });
    let box_body = json!({ "box_no": 99, "rounds_initial": 50, "version": 1 });
    for (method, route, body) in [
        (Method::GET, format!("/types/{her_product}"), Value::Null),
        (Method::PUT, format!("/types/{her_product}"), product_input),
        (Method::DELETE, format!("/types/{her_product}"), Value::Null),
        (
            Method::POST,
            format!("/types/{her_product}/merge"),
            json!({ "into_id": his_product }),
        ),
        (
            Method::POST,
            format!("/types/{his_product}/merge"),
            json!({ "into_id": her_product }),
        ),
        (
            Method::POST,
            format!("/types/{her_product}/stock-count"),
            json!({ "boxes": [{ "box_id": her_box, "rounds_before": 50, "counted": 0 }] }),
        ),
        (
            Method::POST,
            format!("/types/{his_product}/stock-count"),
            json!({ "boxes": [{ "box_id": her_box, "rounds_before": 50, "counted": 0 }] }),
        ),
        (Method::GET, format!("/purchases/{purchase}"), Value::Null),
        (Method::GET, format!("/boxes/{her_box}"), Value::Null),
        (Method::PUT, format!("/boxes/{her_box}"), box_body),
        (Method::DELETE, format!("/boxes/{her_box}"), Value::Null),
        (
            Method::POST,
            format!("/boxes/{trashed}/restore"),
            Value::Null,
        ),
        (
            Method::POST,
            format!("/boxes/{her_box}/movements"),
            json!({ "reason": "lost", "rounds": -1 }),
        ),
        (
            Method::POST,
            "/purchases".to_owned(),
            json!({ "lines": [{ "ammo_type_id": her_product, "boxes": 1, "rounds_per_box": 5 }] }),
        ),
        (
            Method::POST,
            "/purchases".to_owned(),
            json!({ "vendor_id": list_entry(&app, &alice, "vendors", json!({ "name": "Demo Laden", "kind": "shop" })).await,
                                                       "lines": [{ "ammo_type_id": his_product, "boxes": 1, "rounds_per_box": 5 }] }),
        ),
    ] {
        let reply = ammo(&app, &bob, method.clone(), &route, body).await;
        reply.assert(StatusCode::NOT_FOUND);
        assert_eq!(reply.code(), "not_found", "{method} {route}");
    }
    // Her list entries in his product.
    for (field, value) in [
        ("category_id", hers.id("categories", "Pistolenpatrone")),
        ("calibre_id", hers.id("calibres", "9mm Luger")),
        ("manufacturer_id", brand(&app, &alice).await),
        (
            "default_vendor_id",
            list_entry(
                &app,
                &alice,
                "vendors",
                json!({ "name": "Demo Verein", "kind": "club" }),
            )
            .await,
        ),
    ] {
        let mut body = json!({
            "category_id": his.id("categories", "Pistolenpatrone"), "calibre_id": his.id("calibres", "9mm Luger"),
            "manufacturer_id": brand(&app, &bob).await, "name": "Demo X",
        });
        body[field] = json!(value);
        ammo(&app, &bob, Method::POST, "/types", body)
            .await
            .assert(StatusCode::NOT_FOUND);
    }
    // His lists show nothing of hers.
    let his_types = get(&app, &bob, "/types").await;
    assert_eq!(his_types.as_array().unwrap().len(), 1);
    assert_eq!(get(&app, &bob, "/boxes?state=all").await, json!([]));
    assert_eq!(
        get(&app, &bob, &format!("/boxes?ammo_type_id={her_product}")).await,
        json!([])
    );
    assert_eq!(get(&app, &bob, "/stock").await["calibres"], json!([]));
    assert_eq!(get(&app, &alice, "/types").await, before_types);
    assert_eq!(
        get(&app, &alice, &format!("/boxes/{her_box}")).await,
        before_box
    );
    assert_ledger(&pool).await;
}
