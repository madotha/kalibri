//! `/trash` (M1.14): the items and boxes in the trash on one list, deleting one of them or all
//! for good only with a fresh sign-in and audited, never anything outside the trash, and
//! another inventory's IDs answering `404`. Restoring is tested with items and boxes
//! (items.rs, ammo.rs).

use axum::{
    Router,
    http::{Method, StatusCode},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    ammo::assert_ledger,
    common::{PASSWORD, Reply, SignedIn, TwoUsers, get_as, login, request, two_users},
    demo::seed,
};

async fn send(app: &Router, user: &SignedIn, method: Method, path: &str) -> Reply {
    request(method, &format!("/api/v1{path}"))
        .token(&user.token)
        .send(app)
        .await
}

/// The demo data without its sessions: these tests delete weapons and boxes for good, which
/// sessions would keep. Trashed (that gives the rounds back), then removed outside the app, so
/// that neither the trash nor the audit log holds them.
async fn seed_without_sessions(app: &Router, pool: &PgPool, user: &SignedIn) {
    seed(pool, "alice").await;
    let sessions: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM range_sessions")
        .fetch_all(pool)
        .await
        .unwrap();
    for id in sessions {
        send(app, user, Method::DELETE, &format!("/range-sessions/{id}"))
            .await
            .assert(StatusCode::NO_CONTENT);
    }
    sqlx::query("DELETE FROM range_sessions")
        .execute(pool)
        .await
        .unwrap();
}

async fn item(pool: &PgPool, user: &SignedIn, model: &str) -> Uuid {
    sqlx::query_scalar("SELECT id FROM items WHERE model = $1 AND inventory_id = $2")
        .bind(model)
        .bind(user.inventory)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// The box with this number of the product of this calibre.
async fn ammo_box(pool: &PgPool, user: &SignedIn, calibre: &str, number: i32) -> Uuid {
    sqlx::query_scalar(
        "SELECT b.id FROM ammo_boxes b JOIN ammo_types t ON t.id = b.ammo_type_id
         JOIN calibres c ON c.id = t.calibre_id
         WHERE c.name = $1 AND b.box_no = $2 AND b.inventory_id = $3",
    )
    .bind(calibre)
    .bind(number)
    .bind(user.inventory)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn trash(app: &Router, user: &SignedIn) -> Value {
    let reply = get_as("/api/v1/trash", &user.token).send(app).await;
    reply.assert(StatusCode::OK);
    reply.json
}

fn ids(list: &Value) -> Vec<Uuid> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap().parse().unwrap())
        .collect()
}

async fn exists(pool: &PgPool, table: &str, id: Uuid) -> bool {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT EXISTS (SELECT 1 FROM {table} WHERE id = $1)"
    )))
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn audited(pool: &PgPool) -> Vec<Value> {
    sqlx::query_scalar(
        "SELECT details FROM audit_log WHERE action = 'trash_emptied' ORDER BY at, id",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn age_sign_in(pool: &PgPool) {
    sqlx::query("UPDATE sessions SET authenticated_at = now() - interval '11 minutes'")
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn one_item_or_box_is_deleted_for_good_only_with_a_fresh_sign_in(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    seed_without_sessions(&app, &pool, &alice).await;
    let pistol = item(&pool, &alice, "MP9 Sport").await;
    let red_dot = item(&pool, &alice, "RD1 Mini").await;
    let rifle = item(&pool, &alice, "MR308 Match").await;
    let used = ammo_box(&pool, &alice, "9mm Luger", 2).await;
    send(&app, &alice, Method::DELETE, &format!("/items/{pistol}"))
        .await
        .assert(StatusCode::NO_CONTENT);
    send(&app, &alice, Method::DELETE, &format!("/ammo/boxes/{used}"))
        .await
        .assert(StatusCode::NO_CONTENT);

    // One list of both, with the day each went; no class A value.
    let listed = trash(&app, &alice).await;
    assert_eq!(ids(&listed["items"]), [pistol]);
    assert_eq!(ids(&listed["boxes"]), [used]);
    assert!(listed["items"][0]["deleted_at"].is_string());
    assert!(listed["boxes"][0]["deleted_at"].is_string());
    assert_eq!(listed["boxes"][0]["rounds_remaining"], 30);
    assert!(!listed.to_string().contains("DEMO-"));
    // A live box says it is not in the trash.
    let live = get_as(
        &format!(
            "/api/v1/ammo/boxes/{}",
            ammo_box(&pool, &alice, "9mm Luger", 3).await
        ),
        &alice.token,
    )
    .send(&app)
    .await;
    assert_eq!(live.json["box"]["deleted_at"], Value::Null);

    // Deleting for good needs a sign-in of the last 10 minutes.
    age_sign_in(&pool).await;
    for path in [
        format!("/trash/items/{pistol}"),
        format!("/trash/boxes/{used}"),
        "/trash".to_owned(),
    ] {
        let reply = send(&app, &alice, Method::DELETE, &path).await;
        reply.assert(StatusCode::FORBIDDEN);
        assert_eq!(reply.code(), "step_up_required", "{path}");
    }
    assert!(exists(&pool, "items", pistol).await);
    assert!(exists(&pool, "ammo_boxes", used).await);
    let alice = SignedIn {
        token: login(&app, "alice", PASSWORD).await,
        ..alice
    };

    // Only what is in the trash: a live item or box answers 404 and stays.
    send(
        &app,
        &alice,
        Method::DELETE,
        &format!("/trash/items/{rifle}"),
    )
    .await
    .assert(StatusCode::NOT_FOUND);
    let sealed = ammo_box(&pool, &alice, "9mm Luger", 4).await;
    send(
        &app,
        &alice,
        Method::DELETE,
        &format!("/trash/boxes/{sealed}"),
    )
    .await
    .assert(StatusCode::NOT_FOUND);
    // Not mixed up: an item's ID is no box.
    send(
        &app,
        &alice,
        Method::DELETE,
        &format!("/trash/boxes/{pistol}"),
    )
    .await
    .assert(StatusCode::NOT_FOUND);
    assert!(exists(&pool, "items", rifle).await);
    assert!(exists(&pool, "ammo_boxes", sealed).await);
    assert_eq!(audited(&pool).await, [] as [Value; 0]);

    send(
        &app,
        &alice,
        Method::DELETE,
        &format!("/trash/items/{pistol}"),
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    assert!(!exists(&pool, "items", pistol).await);
    send(
        &app,
        &alice,
        Method::POST,
        &format!("/items/{pistol}/restore"),
    )
    .await
    .assert(StatusCode::NOT_FOUND);
    // Its assignment went with it: the red dot is free for good.
    let mounts: i64 =
        sqlx::query_scalar("SELECT count(*) FROM mounts WHERE accessory_item_id = $1")
            .bind(red_dot)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(mounts, 0);
    assert!(exists(&pool, "items", red_dot).await);

    send(
        &app,
        &alice,
        Method::DELETE,
        &format!("/trash/boxes/{used}"),
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    assert!(!exists(&pool, "ammo_boxes", used).await);
    send(
        &app,
        &alice,
        Method::POST,
        &format!("/ammo/boxes/{used}/restore"),
    )
    .await
    .assert(StatusCode::NOT_FOUND);
    // Its movements went, its number stays given.
    let moved: i64 = sqlx::query_scalar("SELECT count(*) FROM ammo_movements WHERE box_id = $1")
        .bind(used)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(moved, 0);
    let given: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ammo_box_numbers n JOIN ammo_types t ON t.id = n.ammo_type_id
         JOIN calibres c ON c.id = t.calibre_id WHERE c.name = '9mm Luger' AND n.box_no = 2
         AND n.inventory_id = $1",
    )
    .bind(alice.inventory)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(given, 1);
    // A second time: gone.
    send(
        &app,
        &alice,
        Method::DELETE,
        &format!("/trash/items/{pistol}"),
    )
    .await
    .assert(StatusCode::NOT_FOUND);

    assert_eq!(
        trash(&app, &alice).await,
        json!({ "items": [], "boxes": [], "sessions": [], "events": [] })
    );
    assert_eq!(
        audited(&pool).await,
        [
            json!({ "items": 1, "boxes": 0, "sessions": 0, "events": 0, "all": false }),
            json!({ "items": 0, "boxes": 1, "sessions": 0, "events": 0, "all": false }),
        ]
    );
    assert_ledger(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn emptying_the_trash_deletes_what_is_in_it_and_nothing_else(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    seed_without_sessions(&app, &pool, &alice).await;
    let knife = item(&pool, &alice, "Classic 91").await;
    let tool = item(&pool, &alice, "Werkzeug 12").await;
    // Both boxes of one purchase: the purchase goes with them.
    let first = ammo_box(&pool, &alice, "7.5x55 Swiss", 1).await;
    let second = ammo_box(&pool, &alice, "7.5x55 Swiss", 2).await;
    let purchase: Uuid = sqlx::query_scalar("SELECT purchase_id FROM ammo_boxes WHERE id = $1")
        .bind(first)
        .fetch_one(&pool)
        .await
        .unwrap();
    for path in [
        format!("/items/{knife}"),
        format!("/items/{tool}"),
        format!("/ammo/boxes/{first}"),
        format!("/ammo/boxes/{second}"),
    ] {
        send(&app, &alice, Method::DELETE, &path)
            .await
            .assert(StatusCode::NO_CONTENT);
    }
    let items_before: i64 = sqlx::query_scalar("SELECT count(*) FROM items")
        .fetch_one(&pool)
        .await
        .unwrap();
    let boxes_before: i64 = sqlx::query_scalar("SELECT count(*) FROM ammo_boxes")
        .fetch_one(&pool)
        .await
        .unwrap();

    let emptied = send(&app, &alice, Method::DELETE, "/trash").await;
    emptied.assert(StatusCode::OK);
    assert_eq!(
        emptied.json,
        json!({ "items": 2, "boxes": 2, "sessions": 0, "events": 0 })
    );
    let items_after: i64 = sqlx::query_scalar("SELECT count(*) FROM items")
        .fetch_one(&pool)
        .await
        .unwrap();
    let boxes_after: i64 = sqlx::query_scalar("SELECT count(*) FROM ammo_boxes")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        (items_after, boxes_after),
        (items_before - 2, boxes_before - 2)
    );
    assert!(!exists(&pool, "purchases", purchase).await);
    assert_eq!(
        trash(&app, &alice).await,
        json!({ "items": [], "boxes": [], "sessions": [], "events": [] })
    );

    // An empty trash: nothing to do, nothing audited.
    let again = send(&app, &alice, Method::DELETE, "/trash").await;
    again.assert(StatusCode::OK);
    assert_eq!(
        again.json,
        json!({ "items": 0, "boxes": 0, "sessions": 0, "events": 0 })
    );
    assert_eq!(
        audited(&pool).await,
        [json!({ "items": 2, "boxes": 2, "sessions": 0, "events": 0, "all": true })]
    );
    assert_ledger(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn another_inventory_neither_sees_nor_deletes_the_trash(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool.clone()).await;
    seed_without_sessions(&app, &pool, &alice).await;
    let knife = item(&pool, &alice, "Classic 91").await;
    let used = ammo_box(&pool, &alice, ".308 Winchester", 1).await;
    send(&app, &alice, Method::DELETE, &format!("/items/{knife}"))
        .await
        .assert(StatusCode::NO_CONTENT);
    send(&app, &alice, Method::DELETE, &format!("/ammo/boxes/{used}"))
        .await
        .assert(StatusCode::NO_CONTENT);

    assert_eq!(
        trash(&app, &bob).await,
        json!({ "items": [], "boxes": [], "sessions": [], "events": [] })
    );
    send(&app, &bob, Method::DELETE, &format!("/trash/items/{knife}"))
        .await
        .assert(StatusCode::NOT_FOUND);
    send(&app, &bob, Method::DELETE, &format!("/trash/boxes/{used}"))
        .await
        .assert(StatusCode::NOT_FOUND);
    let emptied = send(&app, &bob, Method::DELETE, "/trash").await;
    emptied.assert(StatusCode::OK);
    assert_eq!(
        emptied.json,
        json!({ "items": 0, "boxes": 0, "sessions": 0, "events": 0 })
    );

    let hers = trash(&app, &alice).await;
    assert_eq!(ids(&hers["items"]), [knife]);
    assert_eq!(ids(&hers["boxes"]), [used]);
    assert_eq!(audited(&pool).await, [] as [Value; 0]);
}
