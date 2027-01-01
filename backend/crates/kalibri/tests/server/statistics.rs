//! `GET /statistics` (M4.1): cost per session and per shot (the session page's cost; defective
//! rounds cost but are no shots; foreign ammunition and a box without a price), shots per month
//! and calibre, the price per round of each purchase, the reach at the pace of the last 12
//! months, a year or the 12 months up to the browser's day; sessions in the trash and another
//! inventory's data count for nothing, and another inventory sees none of it.

use axum::{
    Router,
    http::{Method, StatusCode},
};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{
    common::{SignedIn, TwoUsers, get_as, request, two_users},
    items::{Lists, field_errors, id},
    range_sessions::{buy, product, save},
};

async fn statistics(app: &Router, user: &SignedIn, query: &str) -> Value {
    let reply = get_as(&format!("/api/v1/statistics?{query}"), &user.token)
        .send(app)
        .await;
    reply.assert(StatusCode::OK);
    reply.json
}

/// `(year, month, sessions, shots, stock shots, cost, incomplete)` of the months with sessions.
fn busy_months(stats: &Value) -> Vec<(i64, i64, i64, i64, i64, i64, bool)> {
    stats["months"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["sessions"] != 0)
        .map(|m| {
            (
                m["year"].as_i64().unwrap(),
                m["month"].as_i64().unwrap(),
                m["sessions"].as_i64().unwrap(),
                m["shots"].as_i64().unwrap(),
                m["stock_shots"].as_i64().unwrap(),
                m["cost_rappen"].as_i64().unwrap(),
                m["cost_incomplete"].as_bool().unwrap(),
            )
        })
        .collect()
}

fn line(product: &str, shots: i32) -> Value {
    json!({ "ammo_type_id": product, "shots": shots })
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_statistics_count_cost_shots_prices_and_reach_of_the_inventory(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool).await;
    let lists = Lists::of(&app, &alice).await;
    let nine_mm = lists.id("calibres", "9mm Luger");
    let rimfire = lists.id("calibres", ".22 LR");
    let gp11 = lists.id("calibres", "7.5x55 Swiss");
    let fmj = product(
        &app,
        &alice,
        &lists,
        "Pistolenpatrone",
        "9mm Luger",
        "Demo FMJ",
    )
    .await;
    let plain = product(&app, &alice, &lists, "Kleinkaliber", ".22 LR", "Demo Ohne").await;
    // Two purchases of one product at two prices, and one without a price.
    buy(&app, &alice, &fmj, 2, 50, Some(1_000), "2026-01-10").await;
    buy(&app, &alice, &plain, 1, 500, None, "2026-01-10").await;
    buy(&app, &alice, &fmj, 1, 50, Some(1_250), "2026-06-01").await;

    // 48 shots and 2 defective rounds: the whole first box, 10.00; 48 shots.
    let mut defective = line(&fmj, 48);
    defective["defective"] = json!(2);
    let first = save(
        &app,
        &alice,
        json!({ "date": "2026-02-14", "lines": [defective] }),
    )
    .await;
    // 30 rounds of the second box (6.00), and foreign ammunition: shots without a cost.
    let second = save(
        &app,
        &alice,
        json!({ "date": "2026-03-07", "lines": [
            line(&fmj, 30),
            { "foreign_ammo": "Demo Leih", "foreign_calibre_id": gp11, "shots": 20 },
        ] }),
    )
    .await;
    // A box without a price: 0, and said so.
    let third = save(
        &app,
        &alice,
        json!({ "date": "2026-03-21", "lines": [line(&plain, 100)] }),
    )
    .await;
    // Another year: foreign ammunition only, no cost at all.
    let old = save(
        &app,
        &alice,
        json!({ "date": "2025-06-01", "lines": [
            { "foreign_ammo": "Demo Fremd", "foreign_calibre_id": nine_mm, "shots": 15 },
        ] }),
    )
    .await;
    // In the trash: counts for nothing, its rounds are back in the box.
    let trashed = save(
        &app,
        &alice,
        json!({ "date": "2026-04-04", "lines": [line(&fmj, 5)] }),
    )
    .await;
    request(
        Method::DELETE,
        &format!("/api/v1/range-sessions/{}", id(&trashed)),
    )
    .token(&alice.token)
    .send(&app)
    .await
    .assert(StatusCode::NO_CONTENT);
    // Bob shoots too: nothing of it is Alice's.
    let bobs = Lists::of(&app, &bob).await;
    let his = product(
        &app,
        &bob,
        &bobs,
        "Pistolenpatrone",
        "9mm Luger",
        "Demo Bob",
    )
    .await;
    buy(&app, &bob, &his, 1, 50, Some(2_000), "2026-01-10").await;
    save(
        &app,
        &bob,
        json!({ "date": "2026-02-14", "lines": [line(&his, 25)] }),
    )
    .await;

    let year = statistics(&app, &alice, "year=2026&today=2026-12-15").await;
    assert_eq!(
        year["period"],
        json!({ "year": 2026, "from": "2026-01-01", "until": "2026-12-31" })
    );
    assert_eq!(year["years"], json!([2026, 2025]));
    assert_eq!(year["months"].as_array().unwrap().len(), 12);
    assert_eq!(
        busy_months(&year),
        [
            (2026, 2, 1, 48, 48, 1_000, false),
            (2026, 3, 2, 150, 130, 600, true),
        ]
    );
    // Per session: the cost of its page; per shot in thousandths of a franc.
    assert_eq!(
        year["sessions"],
        json!([
            { "id": id(&third), "date": "2026-03-21", "place_id": null, "facility_id": null,
              "shots": 100, "stock_shots": 100, "defective": 0,
              "cost_rappen": 0, "cost_incomplete": true, "cost_per_shot_millis": 0 },
            { "id": id(&second), "date": "2026-03-07", "place_id": null, "facility_id": null,
              "shots": 50, "stock_shots": 30, "defective": 0,
              "cost_rappen": 600, "cost_incomplete": false, "cost_per_shot_millis": 200 },
            // 10.00 for 48 shots: the defective rounds are paid, not shot.
            { "id": id(&first), "date": "2026-02-14", "place_id": null, "facility_id": null,
              "shots": 48, "stock_shots": 48, "defective": 2,
              "cost_rappen": 1_000, "cost_incomplete": false, "cost_per_shot_millis": 208 },
        ])
    );
    for session in [&first, &second, &third] {
        let page = get_as(
            &format!("/api/v1/range-sessions/{}", id(session)),
            &alice.token,
        )
        .send(&app)
        .await;
        let listed = year["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == session["id"])
            .unwrap();
        assert_eq!(listed["cost_rappen"], page.json["cost_rappen"]);
    }
    assert_eq!(
        year["totals"],
        json!({
            "sessions": 3, "shots": 198, "stock_shots": 178, "defective": 2,
            "cost_rappen": 1_600, "cost_incomplete": true, "cost_per_shot_millis": 90,
        })
    );
    // Most shots first; foreign ammunition by its named calibre.
    let calibres: Vec<(Value, i64, Vec<i64>)> = year["calibres"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let months: Vec<i64> = c["months"]
                .as_array()
                .unwrap()
                .iter()
                .map(|m| m.as_i64().unwrap())
                .collect();
            (
                c["calibre_id"].clone(),
                c["shots"].as_i64().unwrap(),
                months,
            )
        })
        .collect();
    let months = |feb: i64, mar: i64| {
        let mut all = vec![0; 12];
        all[1] = feb;
        all[2] = mar;
        all
    };
    assert_eq!(
        calibres,
        [
            (json!(rimfire), 100, months(0, 100)),
            (json!(nine_mm), 78, months(48, 30)),
            (json!(gp11), 20, months(0, 20)),
        ]
    );
    // One point per purchase, all time; the product without a price has none.
    let bought = |point: &Value| {
        let mut point = point.clone();
        point.as_object_mut().unwrap().remove("purchase_id");
        point
    };
    let prices = year["prices"].as_array().unwrap();
    assert_eq!(prices.len(), 1);
    assert_eq!(prices[0]["ammo_type_id"], json!(fmj));
    let points: Vec<Value> = prices[0]["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(bought)
        .collect();
    assert_eq!(
        points,
        [
            json!({ "date": "2026-01-10", "boxes": 2, "rounds": 100, "price_rappen": 2_000, "per_round_millis": 200 }),
            json!({ "date": "2026-06-01", "boxes": 1, "rounds": 50, "price_rappen": 1_250, "per_round_millis": 250 }),
        ]
    );
    // The pace of the 12 months up to the day: 9mm 80 rounds (the defective ones included, the
    // foreign ammunition and the trash not), 70 left; .22 LR 100 rounds, 400 left.
    assert_eq!(
        year["reach"],
        json!({
            "from": "2025-12-16", "until": "2026-12-15",
            "calibres": [
                { "calibre_id": nine_mm, "rounds": 70, "consumed": 80, "per_month": 7, "months": 10 },
                { "calibre_id": rimfire, "rounds": 400, "consumed": 100, "per_month": 8, "months": 48 },
            ],
        })
    );
    // Nothing of a class A value or a name: IDs, dates, counts and sums.
    assert!(!year.to_string().contains("Demo"));

    // The 12 months up to the browser's day, this month included.
    let last = statistics(&app, &alice, "today=2026-12-15").await;
    assert_eq!(
        last["period"],
        json!({ "year": null, "from": "2026-01-01", "until": "2026-12-15" })
    );
    assert_eq!(last["totals"], year["totals"]);
    let later = statistics(&app, &alice, "today=2027-03-01").await;
    assert_eq!(later["period"]["from"], "2026-04-01");
    assert_eq!(
        later["months"][0],
        json!({ "year": 2026, "month": 4, "sessions": 0, "shots": 0, "stock_shots": 0, "cost_rappen": 0, "cost_incomplete": false })
    );
    assert_eq!(later["months"].as_array().unwrap().len(), 12);
    assert_eq!(later["sessions"], json!([]));
    assert_eq!(
        later["totals"],
        json!({
            "sessions": 0, "shots": 0, "stock_shots": 0, "defective": 0,
            "cost_rappen": 0, "cost_incomplete": false, "cost_per_shot_millis": null,
        })
    );
    // From 2 March 2026 on: the first session is no longer part of the pace.
    assert_eq!(
        later["reach"]["calibres"],
        json!([
            { "calibre_id": nine_mm, "rounds": 70, "consumed": 30, "per_month": 3, "months": 28 },
            { "calibre_id": rimfire, "rounds": 400, "consumed": 100, "per_month": 8, "months": 48 },
        ])
    );
    // A year ago: nothing consumed, so no pace and no reach.
    let before = statistics(&app, &alice, "year=2025&today=2025-12-31").await;
    assert_eq!(
        before["reach"]["calibres"],
        json!([
            { "calibre_id": rimfire, "rounds": 400, "consumed": 0, "per_month": 0, "months": null },
            { "calibre_id": nine_mm, "rounds": 70, "consumed": 0, "per_month": 0, "months": null },
        ])
    );
    // Foreign ammunition only: shots, no cost, nothing missing.
    assert_eq!(
        before["totals"],
        json!({
            "sessions": 1, "shots": 15, "stock_shots": 0, "defective": 0,
            "cost_rappen": 0, "cost_incomplete": false, "cost_per_shot_millis": null,
        })
    );
    assert_eq!(before["sessions"][0]["id"], json!(id(&old)));
    assert_eq!(before["sessions"][0]["cost_rappen"], Value::Null);
    assert_eq!(before["calibres"][0]["calibre_id"], json!(nine_mm));
    assert_eq!(before["calibres"][0]["shots"], 15);

    // Bob sees his own session only, and none of Alice's data.
    let other = statistics(&app, &bob, "year=2026&today=2026-12-15").await;
    assert_eq!(other["years"], json!([2026]));
    assert_eq!(other["totals"]["shots"], 25);
    assert_eq!(other["totals"]["cost_rappen"], 1_000);
    assert_eq!(other["sessions"].as_array().unwrap().len(), 1);
    assert_eq!(other["prices"].as_array().unwrap().len(), 1);
    assert_eq!(other["prices"][0]["ammo_type_id"], json!(his));
    let text = other.to_string();
    for alices in [&fmj, &plain, &id(&first), &id(&old)] {
        assert!(!text.contains(alices.as_str()), "{alices}");
    }
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_year_out_of_range_or_an_unknown_parameter_is_refused(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool).await;
    for (query, errors) in [
        ("year=0", vec!["year:invalid"]),
        ("year=10000", vec!["year:invalid"]),
        ("year=zwei", vec!["query:invalid"]),
        ("today=1.1.2026", vec!["query:invalid"]),
        ("month=3", vec!["query:invalid"]),
    ] {
        let reply = get_as(&format!("/api/v1/statistics?{query}"), &alice.token)
            .send(&app)
            .await;
        reply.assert(StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(field_errors(&reply), errors, "{query}");
    }
    // An empty inventory: every month, nothing in it.
    let empty = statistics(&app, &alice, "today=2026-12-15").await;
    assert_eq!(empty["years"], json!([]));
    assert_eq!(empty["months"].as_array().unwrap().len(), 12);
    assert_eq!(empty["calibres"], json!([]));
    assert_eq!(empty["prices"], json!([]));
    assert_eq!(empty["reach"]["calibres"], json!([]));
}
