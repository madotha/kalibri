//! Accessories on weapons (M1.7): one open assignment per accessory, kinds and dates, moving
//! ends the old one, concurrent moves, disposal and its undo, the trash, the value as
//! configured, the open task, and another inventory answering `404`.

use axum::{
    Router,
    http::{Method, StatusCode},
};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{
    common::{SignedIn, TwoUsers, two_users},
    items::{Lists, as_input, call, create, field_errors, get, id, ids},
};

/// A made-up weapon (`Schusswaffe`).
async fn weapon(app: &Router, user: &SignedIn, lists: &Lists, model: &str) -> String {
    id(&create(
        app,
        user,
        json!({ "category_id": lists.firearm(), "model": model }),
    )
    .await)
}

/// A made-up accessory (`Zubehör`), free.
async fn accessory(app: &Router, user: &SignedIn, lists: &Lists, model: &str) -> String {
    id(&create(
        app,
        user,
        json!({ "category_id": lists.id("categories", "Zubehör"), "model": model }),
    )
    .await)
}

async fn mount(
    app: &Router,
    user: &SignedIn,
    accessory: &str,
    host: &str,
    from: Option<&str>,
    on: &str,
) -> crate::common::Reply {
    call(
        app,
        user,
        Method::PUT,
        &format!("/{accessory}/mount"),
        json!({ "host_id": host, "from_host_id": from, "on": on }),
    )
    .await
}

async fn unmount(
    app: &Router,
    user: &SignedIn,
    accessory: &str,
    host: &str,
    on: &str,
) -> crate::common::Reply {
    call(
        app,
        user,
        Method::DELETE,
        &format!("/{accessory}/mount?host_id={host}&on={on}"),
        Value::Null,
    )
    .await
}

async fn item(app: &Router, user: &SignedIn, id: &str) -> Value {
    let reply = get(app, user, &format!("/{id}")).await;
    reply.assert(StatusCode::OK);
    reply.json
}

async fn dispose(
    app: &Router,
    user: &SignedIn,
    item_id: &str,
    body: Value,
) -> crate::common::Reply {
    let mut body = body;
    body["version"] = item(app, user, item_id).await["version"].clone();
    call(
        app,
        user,
        Method::PUT,
        &format!("/{item_id}/disposal"),
        body,
    )
    .await
}

/// (weapon, from, to) of every assignment of an accessory, oldest first.
async fn history(pool: &PgPool, accessory: &str) -> Vec<(String, String, Option<String>)> {
    sqlx::query_as(
        "SELECT host_item_id::text, mounted_on::text, removed_on::text FROM mounts
         WHERE accessory_item_id = $1::uuid ORDER BY created_at, mounted_on",
    )
    .bind(accessory)
    .fetch_all(pool)
    .await
    .unwrap()
}

fn row(host: &str, from: &str, to: Option<&str>) -> (String, String, Option<String>) {
    (host.to_owned(), from.to_owned(), to.map(str::to_owned))
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn an_accessory_is_assigned_moved_and_removed_with_its_dates(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let pistol = weapon(&app, &alice, &lists, "Demo P1").await;
    let rifle = weapon(&app, &alice, &lists, "Demo R1").await;
    let scope = accessory(&app, &alice, &lists, "Demo Scope").await;
    let open_task = || async {
        let list = get(&app, &alice, "?unassigned=true").await.json;
        let listed = ids(&list["items"]);
        assert_eq!(list["unassigned_accessories"], listed.len());
        listed
    };
    assert_eq!(open_task().await, std::slice::from_ref(&scope));

    let assigned = call(
        &app,
        &alice,
        Method::PUT,
        &format!("/{scope}/mount"),
        json!({ "host_id": pistol, "on": "2026-03-01", "note": " zeroed at 25 m " }),
    )
    .await;
    assigned.assert(StatusCode::OK);
    assert_eq!(
        assigned.json["mount"],
        json!({ "host_id": pistol, "mounted_on": "2026-03-01", "note": "zeroed at 25 m" })
    );
    assert_eq!(assigned.json["version"], 1, "an assignment is no edit");
    assert_eq!(item(&app, &alice, &pistol).await["accessory_count"], 1);
    assert_eq!(open_task().await, Vec::<String>::new());

    // On that weapon already: nothing changes.
    mount(&app, &alice, &scope, &pistol, None, "2026-04-01")
        .await
        .assert(StatusCode::OK);
    // A page that still showed it as free does not move it.
    let stale = mount(&app, &alice, &scope, &rifle, None, "2026-04-01").await;
    stale.assert(StatusCode::CONFLICT);
    assert_eq!(stale.code(), "mount_changed");
    let early = mount(&app, &alice, &scope, &rifle, Some(&pistol), "2026-02-28").await;
    assert_eq!(field_errors(&early), ["on:invalid"]);

    mount(&app, &alice, &scope, &rifle, Some(&pistol), "2026-05-01")
        .await
        .assert(StatusCode::OK);
    assert_eq!(
        history(&pool, &scope).await,
        [
            row(&pistol, "2026-03-01", Some("2026-05-01")),
            row(&rifle, "2026-05-01", None)
        ]
    );
    let accessories = get(&app, &alice, &format!("/{rifle}/accessories")).await;
    assert_eq!(
        ids(&accessories.json["accessories"]),
        std::slice::from_ref(&scope)
    );
    assert_eq!(
        get(&app, &alice, &format!("/{pistol}/accessories"))
            .await
            .json["accessories"],
        json!([])
    );

    // Removed from the weapon it is on, not from another one, and not before it started.
    let other = unmount(&app, &alice, &scope, &pistol, "2026-06-01").await;
    assert_eq!(other.code(), "mount_changed");
    let early = unmount(&app, &alice, &scope, &rifle, "2026-04-30").await;
    assert_eq!(field_errors(&early), ["on:invalid"]);
    let removed = unmount(&app, &alice, &scope, &rifle, "2026-06-01").await;
    removed.assert(StatusCode::OK);
    assert_eq!(removed.json["mount"], Value::Null);
    let again = unmount(&app, &alice, &scope, &rifle, "2026-06-01").await;
    assert_eq!(again.code(), "mount_changed");
    // The periods of one accessory do not overlap.
    let overlapping = mount(&app, &alice, &scope, &pistol, None, "2026-05-31").await;
    assert_eq!(field_errors(&overlapping), ["on:invalid"]);
    mount(&app, &alice, &scope, &pistol, None, "2026-06-01")
        .await
        .assert(StatusCode::OK);
    assert_eq!(history(&pool, &scope).await.len(), 3);

    // The database itself holds one open assignment per accessory and the order of the dates.
    for (from, to) in [("2026-07-01", None), ("2026-07-02", Some("2026-07-01"))] {
        let refused = sqlx::query(
            "INSERT INTO mounts (inventory_id, accessory_item_id, host_item_id, mounted_on, removed_on)
             VALUES ($1, $2::uuid, $3::uuid, $4::date, $5::date)",
        )
        .bind(alice.inventory)
        .bind(&scope)
        .bind(&rifle)
        .bind(from)
        .bind(to)
        .execute(&pool)
        .await;
        assert!(refused.is_err(), "{from}");
    }
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn only_an_active_accessory_goes_on_an_active_weapon(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let pistol = weapon(&app, &alice, &lists, "Demo P1").await;
    let sold = weapon(&app, &alice, &lists, "Demo P2").await;
    dispose(
        &app,
        &alice,
        &sold,
        json!({ "kind": "sold", "date": "2026-01-01" }),
    )
    .await
    .assert(StatusCode::OK);
    let knife = id(&create(
        &app,
        &alice,
        json!({ "category_id": lists.id("categories", "Messer"), "model": "Demo Knife" }),
    )
    .await);
    let scope = accessory(&app, &alice, &lists, "Demo Scope").await;
    let lamp = accessory(&app, &alice, &lists, "Demo Lamp").await;
    for host in [&knife, &lamp, &sold, &scope] {
        let refused = mount(&app, &alice, &scope, host, None, "2026-03-01").await;
        assert_eq!(field_errors(&refused), ["host_id:invalid"], "{host}");
    }
    for not_accessory in [&knife, &pistol] {
        let refused = mount(&app, &alice, not_accessory, &pistol, None, "2026-03-01").await;
        assert_eq!(field_errors(&refused), ["item:invalid"]);
    }
    let long = call(
        &app,
        &alice,
        Method::PUT,
        &format!("/{scope}/mount"),
        json!({ "host_id": pistol, "note": "x".repeat(201) }),
    )
    .await;
    assert_eq!(field_errors(&long), ["note:too_long"]);

    // With a new item: an accessory only, from its purchase date; later only by its own route.
    let zubehoer = lists.id("categories", "Zubehör");
    let body = json!({ "category_id": zubehoer, "model": "Demo Magazine",
        "purchase_date": "2025-11-05", "mount": { "host_id": pistol } });
    let magazine = create(&app, &alice, body).await;
    assert_eq!(magazine["mount"]["mounted_on"], "2025-11-05");
    for (body, expected) in [
        (
            json!({ "category_id": lists.firearm(), "model": "M", "mount": { "host_id": pistol } }),
            "mount:invalid",
        ),
        (
            json!({ "category_id": zubehoer, "model": "M", "mount": { "host_id": knife } }),
            "mount:invalid",
        ),
    ] {
        let refused = call(&app, &alice, Method::POST, "", body).await;
        assert_eq!(field_errors(&refused), [expected]);
    }
    let mut update = as_input(&magazine);
    update["mount"] = json!({ "host_id": pistol });
    let refused = call(
        &app,
        &alice,
        Method::PUT,
        &format!("/{}", id(&magazine)),
        update,
    )
    .await;
    assert_eq!(field_errors(&refused), ["mount:invalid"]);
    assert_eq!(
        get(&app, &alice, "?status=all").await.json["items"]
            .as_array()
            .unwrap()
            .len(),
        6,
        "a refused item is not created"
    );

    // With assignments, also ended ones, neither side changes to another kind.
    unmount(&app, &alice, &id(&magazine), &pistol, "2026-02-01")
        .await
        .assert(StatusCode::OK);
    for item_id in [&id(&magazine), &pistol] {
        let mut update = as_input(&item(&app, &alice, item_id).await);
        update["category_id"] = json!(lists.id("categories", "Werkzeug"));
        let refused = call(&app, &alice, Method::PUT, &format!("/{item_id}"), update).await;
        assert_eq!(field_errors(&refused), ["category_id:mounted"]);
    }
    let mut update = as_input(&item(&app, &alice, &lamp).await);
    update["category_id"] = json!(lists.id("categories", "Werkzeug"));
    call(&app, &alice, Method::PUT, &format!("/{lamp}"), update)
        .await
        .assert(StatusCode::OK);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn two_moves_at_once_leave_one_open_assignment(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let first = weapon(&app, &alice, &lists, "Demo P1").await;
    let second = weapon(&app, &alice, &lists, "Demo P2").await;
    let third = weapon(&app, &alice, &lists, "Demo P3").await;
    let scope = accessory(&app, &alice, &lists, "Demo Scope").await;
    mount(&app, &alice, &scope, &first, None, "2026-03-01")
        .await
        .assert(StatusCode::OK);
    let (a, b) = tokio::join!(
        mount(&app, &alice, &scope, &second, Some(&first), "2026-04-01"),
        mount(&app, &alice, &scope, &third, Some(&first), "2026-04-01"),
    );
    let mut statuses = [a.status, b.status];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::CONFLICT]);
    let rows = history(&pool, &scope).await;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows.iter().filter(|r| r.2.is_none()).count(), 1);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_disposal_ends_assignments_takes_accessories_along_and_its_undo_reopens(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let pistol = weapon(&app, &alice, &lists, "Demo P1").await;
    let rifle = weapon(&app, &alice, &lists, "Demo R1").await;
    let goes = accessory(&app, &alice, &lists, "Demo Holster").await;
    let stays = accessory(&app, &alice, &lists, "Demo Scope").await;
    let free = accessory(&app, &alice, &lists, "Demo Lamp").await;
    for accessory in [&goes, &stays] {
        mount(&app, &alice, accessory, &pistol, None, "2026-03-01")
            .await
            .assert(StatusCode::OK);
    }
    // Only what is assigned can go along; only a borrowed one goes "back".
    let refused = dispose(
        &app,
        &alice,
        &pistol,
        json!({ "kind": "sold", "date": "2026-04-01", "accessory_ids": [free] }),
    )
    .await;
    assert_eq!(refused.code(), "mount_changed");

    let sold = dispose(
        &app,
        &alice,
        &pistol,
        json!({ "kind": "sold", "date": "2026-04-01", "price_rappen": 90_000,
                "buyer": "DEMO Buyer", "accessory_ids": [goes] }),
    )
    .await;
    sold.assert(StatusCode::OK);
    assert_eq!(sold.json["accessory_count"], 0);
    let gone = item(&app, &alice, &goes).await;
    assert_eq!(
        gone["disposal"],
        json!({ "kind": "sold", "date": "2026-04-01", "price_rappen": null,
                "has_buyer": true, "has_note": false })
    );
    let sensitive = get(&app, &alice, &format!("/{goes}/sensitive")).await;
    assert_eq!(sensitive.json["disposal_buyer"]["value"], "DEMO Buyer");
    let kept = item(&app, &alice, &stays).await;
    assert_eq!(
        (kept["status"].clone(), kept["mount"].clone()),
        (json!("active"), Value::Null)
    );
    for accessory in [&goes, &stays] {
        assert_eq!(
            history(&pool, accessory).await,
            [row(&pistol, "2026-03-01", Some("2026-04-01"))]
        );
    }

    // Another date of the disposal moves the end; one before the start ends on the start.
    dispose(
        &app,
        &alice,
        &pistol,
        json!({ "kind": "sold", "date": "2026-02-01" }),
    )
    .await
    .assert(StatusCode::OK);
    assert_eq!(
        history(&pool, &stays).await,
        [row(&pistol, "2026-03-01", Some("2026-03-01"))]
    );

    // Undo: what stayed is on the weapon again; what went along follows with its own undo.
    let undone = call(
        &app,
        &alice,
        Method::DELETE,
        &format!("/{pistol}/disposal"),
        Value::Null,
    )
    .await;
    assert_eq!(undone.json["accessory_count"], 1);
    assert_eq!(item(&app, &alice, &goes).await["status"], "disposed");
    call(
        &app,
        &alice,
        Method::DELETE,
        &format!("/{goes}/disposal"),
        Value::Null,
    )
    .await
    .assert(StatusCode::OK);
    assert_eq!(item(&app, &alice, &pistol).await["accessory_count"], 2);

    // Assigned elsewhere since: the undo leaves it there.
    dispose(
        &app,
        &alice,
        &pistol,
        json!({ "kind": "sold", "date": "2026-05-01" }),
    )
    .await
    .assert(StatusCode::OK);
    mount(&app, &alice, &stays, &rifle, None, "2026-05-02")
        .await
        .assert(StatusCode::OK);
    call(
        &app,
        &alice,
        Method::DELETE,
        &format!("/{pistol}/disposal"),
        Value::Null,
    )
    .await
    .assert(StatusCode::OK);
    assert_eq!(item(&app, &alice, &stays).await["mount"]["host_id"], rifle);
    assert_eq!(item(&app, &alice, &goes).await["mount"]["host_id"], pistol);

    // An accessory's own disposal ends its assignment too; a disposed one is not assigned.
    dispose(
        &app,
        &alice,
        &stays,
        json!({ "kind": "destroyed", "date": "2026-06-01" }),
    )
    .await
    .assert(StatusCode::OK);
    assert_eq!(item(&app, &alice, &rifle).await["accessory_count"], 0);
    let refused = mount(&app, &alice, &stays, &rifle, None, "2026-06-02").await;
    assert_eq!(field_errors(&refused), ["item:invalid"]);
    let returned = dispose(
        &app,
        &alice,
        &rifle,
        json!({ "kind": "returned", "date": "2026-06-01" }),
    )
    .await;
    assert_eq!(field_errors(&returned), ["kind:invalid"]);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_trash_hides_assignments_and_restoring_brings_them_back(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let pistol = weapon(&app, &alice, &lists, "Demo P1").await;
    let rifle = weapon(&app, &alice, &lists, "Demo R1").await;
    let scope = accessory(&app, &alice, &lists, "Demo Scope").await;
    mount(&app, &alice, &scope, &pistol, None, "2026-03-01")
        .await
        .assert(StatusCode::OK);
    let trash = async |item_id: &str| {
        call(
            &app,
            &alice,
            Method::DELETE,
            &format!("/{item_id}"),
            Value::Null,
        )
        .await
        .assert(StatusCode::NO_CONTENT);
    };
    let restore = async |item_id: &str| {
        call(
            &app,
            &alice,
            Method::POST,
            &format!("/{item_id}/restore"),
            Value::Null,
        )
        .await
        .assert(StatusCode::OK);
    };

    trash(&scope).await;
    assert_eq!(item(&app, &alice, &pistol).await["accessory_count"], 0);
    restore(&scope).await;
    assert_eq!(item(&app, &alice, &pistol).await["accessory_count"], 1);

    trash(&pistol).await;
    assert_eq!(item(&app, &alice, &scope).await["mount"], Value::Null);
    assert_eq!(
        get(&app, &alice, "").await.json["unassigned_accessories"],
        1
    );
    restore(&pistol).await;
    assert_eq!(item(&app, &alice, &scope).await["mount"]["host_id"], pistol);

    // Assigned elsewhere while its weapon is in the trash: that assignment ends then.
    trash(&pistol).await;
    mount(&app, &alice, &scope, &rifle, None, "2026-04-01")
        .await
        .assert(StatusCode::OK);
    restore(&pistol).await;
    assert_eq!(item(&app, &alice, &pistol).await["accessory_count"], 0);
    assert_eq!(
        history(&pool, &scope).await,
        [
            row(&pistol, "2026-03-01", Some("2026-04-01")),
            row(&rifle, "2026-04-01", None)
        ]
    );

    // Deleted for good (after 30 days), an item takes its assignments with it, and only them.
    trash(&pistol).await;
    sqlx::query("UPDATE items SET deleted_at = now() - interval '31 days' WHERE id = $1::uuid")
        .bind(&pistol)
        .execute(&pool)
        .await
        .unwrap();
    let other = accessory(&app, &alice, &lists, "Demo Lamp").await;
    trash(&other).await;
    assert_eq!(
        history(&pool, &scope).await,
        [row(&rifle, "2026-04-01", None)]
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_value_as_configured_counts_own_prices_only(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool).await;
    let lists = Lists::of(&app, &alice).await;
    let pistol = id(&create(
        &app,
        &alice,
        json!({ "category_id": lists.firearm(), "model": "Demo P1", "paid_price_rappen": 80_000 }),
    )
    .await);
    let value = async |item_id: &str| {
        let reply = get(&app, &alice, &format!("/{item_id}/accessories")).await;
        reply.assert(StatusCode::OK);
        (
            reply.json["value_rappen"].clone(),
            reply.json["without_paid_price"].clone(),
        )
    };
    assert_eq!(value(&pistol).await, (json!(80_000), json!(0)));
    let zubehoer = lists.id("categories", "Zubehör");
    for body in [
        json!({ "category_id": zubehoer, "model": "Demo Scope", "paid_price_rappen": 30_050 }),
        json!({ "category_id": zubehoer, "model": "Demo Holster" }),
        json!({ "category_id": zubehoer, "model": "Demo Lamp", "ownership": "borrowed",
                "paid_price_rappen": 9_000 }),
    ] {
        let mut body = body;
        body["mount"] = json!({ "host_id": pistol });
        create(&app, &alice, body).await;
    }
    assert_eq!(value(&pistol).await, (json!(110_050), json!(1)));
    let bare = weapon(&app, &alice, &lists, "Demo R1").await;
    assert_eq!(value(&bare).await, (Value::Null, json!(1)));
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn another_inventory_answers_404_on_every_mount_route(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool.clone()).await;
    let hers = Lists::of(&app, &alice).await;
    let his = Lists::of(&app, &bob).await;
    let pistol = weapon(&app, &alice, &hers, "Demo P1").await;
    let scope = accessory(&app, &alice, &hers, "Demo Scope").await;
    let free = accessory(&app, &alice, &hers, "Demo Lamp").await;
    mount(&app, &alice, &scope, &pistol, None, "2026-03-01")
        .await
        .assert(StatusCode::OK);
    let own_weapon = weapon(&app, &bob, &his, "Demo B1").await;
    let own_accessory = accessory(&app, &bob, &his, "Demo B-Scope").await;
    for reply in [
        get(&app, &bob, &format!("/{pistol}/accessories")).await,
        mount(&app, &bob, &free, &pistol, None, "2026-04-01").await,
        mount(&app, &bob, &free, &own_weapon, None, "2026-04-01").await,
        mount(&app, &bob, &scope, &own_weapon, Some(&pistol), "2026-04-01").await,
        mount(&app, &bob, &own_accessory, &pistol, None, "2026-04-01").await,
        unmount(&app, &bob, &scope, &pistol, "2026-04-01").await,
    ] {
        reply.assert(StatusCode::NOT_FOUND);
        assert_eq!(reply.code(), "not_found");
    }
    // Her weapon with a new item of his, and her accessory going along with his weapon.
    let body = json!({ "category_id": his.id("categories", "Zubehör"), "model": "M",
        "mount": { "host_id": pistol } });
    call(&app, &bob, Method::POST, "", body)
        .await
        .assert(StatusCode::NOT_FOUND);
    let refused = dispose(
        &app,
        &bob,
        &own_weapon,
        json!({ "kind": "sold", "date": "2026-04-01", "accessory_ids": [scope] }),
    )
    .await;
    assert_eq!(refused.code(), "mount_changed");
    assert_eq!(
        history(&pool, &scope).await,
        [row(&pistol, "2026-03-01", None)]
    );
    assert_eq!(history(&pool, &free).await, []);
}
