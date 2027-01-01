//! Accessory history (M4.2): the shots of an accessory come from the weapon it was on that day.
//! The first and last day of a period count, the day it moved counts for the newer one only, an
//! open period has no end; sessions and items in the trash count for nothing; another inventory
//! answers `404`.

use axum::{
    Router,
    http::{Method, StatusCode},
};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{
    common::{SignedIn, TwoUsers, request, two_users},
    items::{Lists, call, create, get, id},
};

async fn session(app: &Router, user: &SignedIn, date: &str, weapon: &str, shots: i32) -> String {
    let reply = request(Method::POST, "/api/v1/range-sessions")
        .token(&user.token)
        .json(&json!({
            "date": date,
            "lines": [{ "item_id": weapon, "foreign_ammo": "Demo Fremd", "shots": shots }],
        }))
        .send(app)
        .await;
    reply.assert(StatusCode::CREATED);
    id(&reply.json)
}

async fn usage(app: &Router, user: &SignedIn, item: &str) -> Value {
    let reply = get(app, user, &format!("/{item}/usage")).await;
    reply.assert(StatusCode::OK);
    reply.json
}

/// (other item, from, to, shots) of each period, newest first.
fn periods(usage: &Value) -> Vec<(String, String, Option<String>, i64)> {
    usage["periods"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["item_id"].as_str().unwrap().to_owned(),
                p["mounted_on"].as_str().unwrap().to_owned(),
                p["removed_on"].as_str().map(str::to_owned),
                p["shots"].as_i64().unwrap(),
            )
        })
        .collect()
}

fn period(
    item: &str,
    from: &str,
    to: Option<&str>,
    shots: i64,
) -> (String, String, Option<String>, i64) {
    (
        item.to_owned(),
        from.to_owned(),
        to.map(str::to_owned),
        shots,
    )
}

async fn mount(
    app: &Router,
    user: &SignedIn,
    accessory: &str,
    host: &str,
    from: Option<&str>,
    on: &str,
) {
    call(
        app,
        user,
        Method::PUT,
        &format!("/{accessory}/mount"),
        json!({ "host_id": host, "from_host_id": from, "on": on }),
    )
    .await
    .assert(StatusCode::OK);
}

async fn delete(app: &Router, user: &SignedIn, path: &str) {
    request(Method::DELETE, path)
        .token(&user.token)
        .send(app)
        .await
        .assert(StatusCode::NO_CONTENT);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_shots_of_an_accessory_come_from_its_assignment_periods(pool: PgPool) {
    let TwoUsers {
        app, alice, bob, ..
    } = two_users(pool).await;
    let lists = Lists::of(&app, &alice).await;
    let weapon = |model: &str| json!({ "category_id": lists.firearm(), "model": model, "round_count_start": 500 });
    // A starting value does not count for an accessory: its count begins with the assignment.
    let thing = |model: &str| json!({ "category_id": lists.id("categories", "Zubehör"), "model": model, "round_count_start": 70 });
    let pistol = id(&create(&app, &alice, weapon("Demo Eins")).await);
    let rifle = id(&create(&app, &alice, weapon("Demo Zwei")).await);
    let scope = id(&create(&app, &alice, thing("Demo Visier")).await);
    let light = id(&create(&app, &alice, thing("Demo Lampe")).await);

    let never = usage(&app, &alice, &scope).await;
    assert_eq!(never["round_count"], 0);
    assert_eq!(never["round_count_start"], 0);
    assert_eq!(never["periods"], json!([]));

    // Pistol from 01.03., moved to the rifle 01.05., removed 01.06., on the pistol again since
    // 01.08.
    mount(&app, &alice, &scope, &pistol, None, "2026-03-01").await;
    mount(&app, &alice, &scope, &rifle, Some(&pistol), "2026-05-01").await;
    call(
        &app,
        &alice,
        Method::DELETE,
        &format!("/{scope}/mount?host_id={rifle}&on=2026-06-01"),
        Value::Null,
    )
    .await
    .assert(StatusCode::OK);
    mount(&app, &alice, &scope, &pistol, None, "2026-08-01").await;
    // A second accessory on the same weapon counts the same shots on its own.
    mount(&app, &alice, &light, &pistol, None, "2026-08-01").await;

    session(&app, &alice, "2026-02-28", &pistol, 1).await; // before it was assigned
    session(&app, &alice, "2026-03-01", &pistol, 2).await; // the first day
    session(&app, &alice, "2026-04-30", &pistol, 4).await;
    session(&app, &alice, "2026-05-01", &pistol, 8).await; // moved that day: not the old weapon
    session(&app, &alice, "2026-05-01", &rifle, 16).await; // but the new one
    session(&app, &alice, "2026-06-01", &rifle, 32).await; // removed that day: still counts
    session(&app, &alice, "2026-06-02", &rifle, 64).await;
    session(&app, &alice, "2026-07-01", &pistol, 128).await; // between two assignments
    session(&app, &alice, "2026-08-01", &pistol, 256).await;
    session(&app, &alice, "2099-01-01", &pistol, 512).await; // an open period has no end
    let trashed = session(&app, &alice, "2026-08-02", &pistol, 1024).await;
    delete(&app, &alice, &format!("/api/v1/range-sessions/{trashed}")).await;

    let of_scope = usage(&app, &alice, &scope).await;
    assert_eq!(
        periods(&of_scope),
        [
            period(&pistol, "2026-08-01", None, 768),
            period(&rifle, "2026-05-01", Some("2026-06-01"), 48),
            period(&pistol, "2026-03-01", Some("2026-05-01"), 6),
        ]
    );
    assert_eq!(of_scope["shots_recorded"], 822);
    assert_eq!(of_scope["round_count"], 822);
    assert_eq!(of_scope["history_unknown"], false);
    assert_eq!(of_scope["last_used"], "2099-01-01");
    assert_eq!(of_scope["sessions"].as_array().unwrap().len(), 6);
    assert_eq!(of_scope["years"][1]["shots"], 310);

    // The item and the list say the same.
    let item = get(&app, &alice, &format!("/{scope}")).await.json;
    assert_eq!(item["round_count"], 822);
    assert_eq!(item["last_used"], "2099-01-01");

    // The weapon's page: which accessories when; its own count is untouched.
    let of_pistol = usage(&app, &alice, &pistol).await;
    assert_eq!(of_pistol["round_count"], 500 + 911);
    assert_eq!(
        periods(&of_pistol),
        [
            period(&light, "2026-08-01", None, 768),
            period(&scope, "2026-08-01", None, 768),
            period(&scope, "2026-03-01", Some("2026-05-01"), 6),
        ]
    );

    // Another inventory's accessory or weapon is like none.
    for item in [&scope, &pistol] {
        get(&app, &bob, &format!("/{item}/usage"))
            .await
            .assert(StatusCode::NOT_FOUND);
    }

    // A weapon in the trash: its periods neither show nor count, until it is restored.
    delete(&app, &alice, &format!("/api/v1/items/{rifle}")).await;
    let without = usage(&app, &alice, &scope).await;
    assert_eq!(without["round_count"], 774 + 8); // 01.05. is the pistol's again
    assert_eq!(without["periods"].as_array().unwrap().len(), 2);
    call(
        &app,
        &alice,
        Method::POST,
        &format!("/{rifle}/restore"),
        Value::Null,
    )
    .await
    .assert(StatusCode::OK);
    assert_eq!(usage(&app, &alice, &scope).await["round_count"], 822);

    // An accessory in the trash does not show on the weapon.
    delete(&app, &alice, &format!("/api/v1/items/{light}")).await;
    let of_pistol = usage(&app, &alice, &pistol).await;
    assert_eq!(of_pistol["periods"].as_array().unwrap().len(), 2);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_day_with_several_changes_belongs_to_the_last_one(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool).await;
    let lists = Lists::of(&app, &alice).await;
    let weapon = |model: &str| json!({ "category_id": lists.firearm(), "model": model });
    let first = id(&create(&app, &alice, weapon("Demo Eins")).await);
    let second = id(&create(&app, &alice, weapon("Demo Zwei")).await);
    let third = id(&create(&app, &alice, weapon("Demo Drei")).await);
    let scope = id(&create(
        &app,
        &alice,
        json!({ "category_id": lists.id("categories", "Zubehör"), "model": "Demo Visier" }),
    )
    .await);
    for (weapon, shots) in [(&first, 1), (&second, 2), (&third, 4)] {
        session(&app, &alice, "2026-05-01", weapon, shots).await;
    }

    mount(&app, &alice, &scope, &first, None, "2026-05-01").await;
    mount(&app, &alice, &scope, &second, Some(&first), "2026-05-01").await;
    mount(&app, &alice, &scope, &third, Some(&second), "2026-05-01").await;

    let usage = usage(&app, &alice, &scope).await;
    assert_eq!(usage["round_count"], 4);
    assert_eq!(
        periods(&usage),
        [
            period(&third, "2026-05-01", None, 4),
            period(&second, "2026-05-01", Some("2026-05-01"), 0),
            period(&first, "2026-05-01", Some("2026-05-01"), 0),
        ]
    );
}
