//! Round counts and usage (M2.5): the starting value and the sessions, with years, months and
//! the newest first; a foreign weapon and a session in the trash count for nothing; history
//! without a stock booking counts; the unknown-history flag; another inventory answers `404`.

use axum::{
    Router,
    http::{Method, StatusCode},
};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{
    common::{Reply, SignedIn, TwoUsers, request, two_users},
    items::{Lists, create, get, id},
};

async fn session(app: &Router, user: &SignedIn, date: &str, lines: Value) -> String {
    let reply = request(Method::POST, "/api/v1/range-sessions")
        .token(&user.token)
        .json(&json!({ "date": date, "lines": lines }))
        .send(app)
        .await;
    reply.assert(StatusCode::CREATED);
    id(&reply.json)
}

async fn usage(app: &Router, user: &SignedIn, item: &str) -> Reply {
    get(app, user, &format!("/{item}/usage")).await
}

fn shots(item: &str, shots: i32) -> Value {
    json!({ "item_id": item, "foreign_ammo": "Demo Fremdmunition", "shots": shots })
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_count_is_the_starting_value_and_the_sessions_of_the_item(pool: PgPool) {
    let TwoUsers {
        app, alice, bob, ..
    } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let weapon = |model: &str, start: i32, unknown: bool| {
        json!({
            "category_id": lists.firearm(),
            "model": model,
            "round_count_start": start,
            "history_unknown": unknown,
        })
    };
    let used = id(&create(&app, &alice, weapon("Demo Eins", 1000, true)).await);
    let other = id(&create(&app, &alice, weapon("Demo Zwei", 0, false)).await);

    // Never used: the starting value alone.
    let reply = usage(&app, &alice, &used).await;
    reply.assert(StatusCode::OK);
    assert_eq!(
        reply.json,
        json!({
            "round_count_start": 1000, "history_unknown": true, "shots_recorded": 0,
            "round_count": 1000, "approximate": false, "last_used": null,
            "years": [], "sessions": [],
        })
    );

    let old = session(&app, &alice, "2025-11-30", json!([shots(&used, 40)])).await;
    // Two lines of one session add up; a foreign weapon and another one do not count.
    let mut about = shots(&used, 15);
    about["approximate"] = json!(true);
    let spring = session(
        &app,
        &alice,
        "2026-03-07",
        json!([
            shots(&used, 20),
            about,
            shots(&other, 7),
            { "foreign_weapon": "Demo Fremdwaffe", "foreign_ammo": "Demo Fremd", "shots": 500 },
        ]),
    )
    .await;
    let june = session(&app, &alice, "2026-06-01", json!([shots(&used, 10)])).await;
    session(&app, &alice, "2026-06-20", json!([shots(&used, 5)])).await;
    let trashed = session(&app, &alice, "2026-07-01", json!([shots(&used, 900)])).await;
    request(Method::DELETE, &format!("/api/v1/range-sessions/{trashed}"))
        .token(&alice.token)
        .send(&app)
        .await
        .assert(StatusCode::NO_CONTENT);

    // Imported history (M2.7): a line of a product that books nothing out of the stock.
    sqlx::query(
        "WITH brand AS (
             INSERT INTO manufacturers (inventory_id, name, name_key)
             VALUES ($1, 'Demo Alt', 'demo alt') RETURNING id),
         product AS (
             INSERT INTO ammo_types (inventory_id, category_id, calibre_id, manufacturer_id,
                                     name, name_key)
             SELECT $1, c.id, k.id, brand.id, 'Demo Alt', 'demo alt'
             FROM brand,
                  (SELECT id FROM categories WHERE inventory_id = $1 AND scope = 'ammo' LIMIT 1) c,
                  (SELECT id FROM calibres WHERE inventory_id = $1 LIMIT 1) k
             RETURNING id),
         imported AS (
             INSERT INTO range_sessions (inventory_id, date)
             VALUES ($1, '2024-05-04') RETURNING id)
         INSERT INTO session_lines (inventory_id, session_id, sort, item_id, ammo_type_id,
                                    shots, consumed, books_stock)
         SELECT $1, imported.id, 0, $2::uuid, product.id, 100, 100, false
         FROM imported, product",
    )
    .bind(alice.inventory)
    .bind(&used)
    .execute(&pool)
    .await
    .unwrap();

    let reply = usage(&app, &alice, &used).await;
    reply.assert(StatusCode::OK);
    let body = &reply.json;
    assert_eq!(body["history_unknown"], true);
    assert_eq!(body["round_count_start"], 1000);
    assert_eq!(body["shots_recorded"], 190);
    assert_eq!(body["round_count"], 1190);
    assert_eq!(body["approximate"], true);
    assert_eq!(body["last_used"], "2026-06-20");
    assert_eq!(
        body["years"],
        json!([
            { "year": 2026, "shots": 50, "approximate": true, "months": [
                { "month": 6, "shots": 15, "approximate": false },
                { "month": 3, "shots": 35, "approximate": true },
            ] },
            { "year": 2025, "shots": 40, "approximate": false, "months": [
                { "month": 11, "shots": 40, "approximate": false },
            ] },
            { "year": 2024, "shots": 100, "approximate": false, "months": [
                { "month": 5, "shots": 100, "approximate": false },
            ] },
        ])
    );
    let sessions = body["sessions"].as_array().unwrap();
    let dates: Vec<&str> = sessions
        .iter()
        .map(|s| s["date"].as_str().unwrap())
        .collect();
    assert_eq!(
        dates,
        [
            "2026-06-20",
            "2026-06-01",
            "2026-03-07",
            "2025-11-30",
            "2024-05-04"
        ]
    );
    assert_eq!(sessions[1]["session_id"], june.as_str());
    assert_eq!(sessions[2]["session_id"], spring.as_str());
    assert_eq!(sessions[2]["shots"], 35);
    assert_eq!(sessions[3]["session_id"], old.as_str());

    // The item and the list say the same.
    let item = get(&app, &alice, &format!("/{used}")).await;
    let list = get(&app, &alice, "").await;
    let listed = list.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == used.as_str())
        .unwrap()
        .clone();
    for answer in [&item.json, &listed] {
        assert_eq!(answer["round_count"], 1190);
        assert_eq!(answer["rounds_approximate"], true);
        assert_eq!(answer["last_used"], "2026-06-20");
    }
    let second = usage(&app, &alice, &other).await;
    assert_eq!(second.json["round_count"], 7);
    assert_eq!(second.json["history_unknown"], false);
    assert_eq!(second.json["approximate"], false);

    // Another inventory's item is like none.
    usage(&app, &bob, &used).await.assert(StatusCode::NOT_FOUND);

    // An item in the trash is hidden here too.
    let spare = id(&create(&app, &alice, weapon("Demo Drei", 0, false)).await);
    request(Method::DELETE, &format!("/api/v1/items/{spare}"))
        .token(&alice.token)
        .send(&app)
        .await
        .assert(StatusCode::NO_CONTENT);
    usage(&app, &alice, &spare)
        .await
        .assert(StatusCode::NOT_FOUND);
}
