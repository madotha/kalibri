//! The lists (M1.3): starting values, unique keys, rename and hide with `version`, delete only
//! while nothing refers to the entry, merge moving the references, and another inventory's
//! entries answering `404`.

use axum::{
    Router,
    http::{Method, StatusCode},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::common::{
    PASSWORD, Reply, SignedIn, TwoUsers, auth_app, create_user, get_as, login, request, two_users,
};

async fn send(app: &Router, token: &str, method: Method, path: &str, body: Value) -> Reply {
    let mut call = request(method.clone(), &format!("/api/v1/lists{path}")).token(token);
    if method != Method::DELETE {
        call = call.json(&body);
    }
    call.send(app).await
}

async fn post(app: &Router, user: &SignedIn, path: &str, body: Value) -> Reply {
    send(app, &user.token, Method::POST, path, body).await
}

async fn put(app: &Router, user: &SignedIn, path: &str, body: Value) -> Reply {
    send(app, &user.token, Method::PUT, path, body).await
}

async fn delete(app: &Router, user: &SignedIn, path: &str) -> Reply {
    send(app, &user.token, Method::DELETE, path, Value::Null).await
}

async fn merge(app: &Router, user: &SignedIn, list: &str, from: &str, into: &str) -> Reply {
    let path = format!("/entries/{list}/{from}/merge");
    post(app, user, &path, json!({ "into_id": into })).await
}

async fn lists(app: &Router, user: &SignedIn) -> Value {
    let reply = get_as("/api/v1/lists", &user.token).send(app).await;
    reply.assert(StatusCode::OK);
    reply.json
}

/// Creates an entry and returns it.
async fn create(app: &Router, user: &SignedIn, list: &str, body: Value) -> Value {
    let reply = post(app, user, &format!("/{list}"), body).await;
    reply.assert(StatusCode::CREATED);
    reply.json
}

fn id(entry: &Value) -> String {
    entry["id"].as_str().expect("an id").to_owned()
}

fn find<'a>(all: &'a Value, list: &str, name: &str) -> Option<&'a Value> {
    all[list]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["name"] == name)
}

fn entry(all: &Value, list: &str, name: &str) -> Value {
    find(all, list, name)
        .unwrap_or_else(|| panic!("{name} in {list}"))
        .clone()
}

fn names(all: &Value, list: &str) -> Vec<String> {
    all[list]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["name"].as_str().unwrap().to_owned())
        .collect()
}

fn field_errors(reply: &Reply) -> Vec<String> {
    reply.assert(StatusCode::UNPROCESSABLE_ENTITY);
    reply.json["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            format!(
                "{}:{}",
                e["field"].as_str().unwrap(),
                e["code"].as_str().unwrap()
            )
        })
        .collect()
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_first_use_writes_the_starting_values_once_in_the_owners_language(pool: PgPool) {
    let app = auth_app(pool.clone());
    create_user(&pool, "de-user", PASSWORD).await;
    create_user(&pool, "en-user", PASSWORD).await;
    sqlx::query("UPDATE users SET language = 'en' WHERE username = 'en-user'")
        .execute(&pool)
        .await
        .unwrap();
    let german = login(&app, "de-user", PASSWORD).await;
    let english = login(&app, "en-user", PASSWORD).await;
    let get = |token: String| {
        let app = app.clone();
        async move {
            let reply = get_as("/api/v1/lists", &token).send(&app).await;
            reply.assert(StatusCode::OK);
            reply.json
        }
    };

    let de = get(german.clone()).await;
    let accessory = entry(&de, "categories", "Zubehör");
    assert_eq!(accessory["scope"], "item");
    assert_eq!(accessory["kind"], "accessory");
    assert_eq!(entry(&de, "categories", "Schusswaffe")["kind"], "shooting");
    assert_eq!(entry(&de, "categories", "Pfeil")["reusable"], true);
    assert_eq!(entry(&de, "categories", "Schrotpatrone")["reusable"], false);
    assert_eq!(
        entry(&de, "subcategories", "Schalldämpfer")["category_id"],
        accessory["id"]
    );
    let luger = entry(&de, "calibres", "9mm Luger");
    assert!(
        luger["aliases"]
            .as_array()
            .unwrap()
            .contains(&json!("9mm Para/Luger"))
    );
    assert_eq!(
        entry(&de, "calibres", "12/76")["accepts"],
        json!([
            entry(&de, "calibres", "12/67.5")["id"],
            entry(&de, "calibres", "12/70")["id"]
        ])
    );
    assert_eq!(de["manufacturers"], json!([]));
    assert_eq!(de["vendors"], json!([]));

    let en = get(english).await;
    assert!(find(&en, "categories", "Accessory").is_some());
    assert!(find(&en, "categories", "Zubehör").is_none());
    assert!(find(&en, "subcategories", "Suppressor").is_some());

    // Once only: nothing doubles, and what was deleted stays away.
    assert_eq!(get(german.clone()).await, de);
    let tool = entry(&de, "subcategories", "Holster");
    send(
        &app,
        &german,
        Method::DELETE,
        &format!("/entries/subcategories/{}", id(&tool)),
        Value::Null,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    assert!(find(&get(german).await, "subcategories", "Holster").is_none());
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_name_is_used_once_however_it_is_spelled(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool).await;
    let glock = create(&app, &alice, "manufacturers", json!({ "name": " GLOCK " })).await;
    assert_eq!(glock["name"], "GLOCK");
    let again = post(&app, &alice, "/manufacturers", json!({ "name": "G-lock." })).await;
    assert_eq!(field_errors(&again), ["name:taken"]);
    // Hidden entries keep their name; another inventory has its own names.
    let path = format!("/manufacturers/{}", id(&glock));
    let hide = json!({ "name": "GLOCK", "hidden": true, "version": 1 });
    put(&app, &alice, &path, hide).await.assert(StatusCode::OK);
    let again = post(&app, &alice, "/manufacturers", json!({ "name": "glock" })).await;
    assert_eq!(field_errors(&again), ["name:taken"]);
    create(&app, &bob, "manufacturers", json!({ "name": "glock" })).await;

    // Calibre names and aliases are one namespace, at create and at update.
    for (body, errors) in [
        (json!({ "name": "9x19" }), "name:taken"),
        (
            json!({ "name": "Demo", "aliases": ["9 MM LUGER"] }),
            "aliases:taken",
        ),
    ] {
        let reply = post(&app, &alice, "/calibres", body).await;
        assert_eq!(field_errors(&reply), [errors]);
    }
    let demo = create(
        &app,
        &alice,
        "calibres",
        json!({ "name": "20 Zoll", "aliases": ["20 zoll", "20\"", "20in", "20 IN"] }),
    )
    .await;
    // Spellings of the name itself or of each other are kept once.
    assert_eq!(demo["aliases"], json!(["20\"", "20in"]));
    let update = json!({
        "name": "9 x 19", "aliases": [], "accepts": [], "hidden": false, "version": 1,
        "low_stock_rounds": null, "note": null
    });
    let reply = put(&app, &alice, &format!("/calibres/{}", id(&demo)), update).await;
    assert_eq!(field_errors(&reply), ["name:taken"]);

    // Categories: per scope; subcategories: per category.
    let body = json!({ "scope": "item", "name": "messer", "kind": "blade" });
    let reply = post(&app, &alice, "/categories", body).await;
    assert_eq!(field_errors(&reply), ["name:taken"]);
    create(
        &app,
        &alice,
        "categories",
        json!({ "scope": "ammo", "name": "Messer" }),
    )
    .await;
    let all = lists(&app, &alice).await;
    let knife = id(&entry(&all, "categories", "Messer"));
    let tool = id(&entry(&all, "categories", "Werkzeug"));
    let body = json!({ "category_id": knife, "name": "fixed-blade" });
    let reply = post(&app, &alice, "/subcategories", body).await;
    assert_eq!(field_errors(&reply), ["name:taken"]);
    let body = json!({ "category_id": tool, "name": "Fixed Blade" });
    create(&app, &alice, "subcategories", body).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn bad_values_are_refused_field_by_field(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool).await;
    let cases = [
        ("manufacturers", json!({ "name": "  " }), "name:required"),
        ("manufacturers", json!({ "name": "+++" }), "name:invalid"),
        (
            "manufacturers",
            json!({ "name": "a\u{202e}b" }),
            "name:invalid",
        ),
        (
            "manufacturers",
            json!({ "name": "a".repeat(101) }),
            "name:too_long",
        ),
        (
            "vendors",
            json!({ "name": "Demo", "kind": "shop", "url": "javascript:alert(1)" }),
            "url:invalid",
        ),
        (
            "vendors",
            json!({ "name": "Demo", "kind": "shop", "url": "https://" }),
            "url:invalid",
        ),
        (
            "vendors",
            json!({ "name": "Demo", "kind": "club", "note": "a\nb" }),
            "note:invalid",
        ),
        (
            "categories",
            json!({ "scope": "item", "name": "Demo" }),
            "kind:required",
        ),
        (
            "categories",
            json!({ "scope": "ammo", "name": "Demo", "kind": "tool" }),
            "kind:invalid",
        ),
        (
            "calibres",
            json!({ "name": "Demo", "low_stock_rounds": 0 }),
            "low_stock_rounds:invalid",
        ),
    ];
    for (list, body, error) in cases {
        let reply = post(&app, &alice, &format!("/{list}"), body.clone()).await;
        assert_eq!(field_errors(&reply), [error], "{list} {body}");
    }
    let vendor = json!({ "name": "Demo", "kind": "person", "url": " HTTPS://example.org/x " });
    assert_eq!(
        create(&app, &alice, "vendors", vendor).await["url"],
        "HTTPS://example.org/x"
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn an_update_names_the_version_it_read(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool).await;
    let maker = create(
        &app,
        &alice,
        "manufacturers",
        json!({ "name": "Demo Werke" }),
    )
    .await;
    let path = format!("/manufacturers/{}", id(&maker));
    let renamed = put(
        &app,
        &alice,
        &path,
        json!({ "name": "Demo AG", "hidden": true, "version": 1 }),
    )
    .await;
    renamed.assert(StatusCode::OK);
    assert_eq!(renamed.json["version"], 2);
    assert_eq!(renamed.json["hidden"], true);

    let stale = put(
        &app,
        &alice,
        &path,
        json!({ "name": "Other", "hidden": false, "version": 1 }),
    )
    .await;
    stale.assert(StatusCode::CONFLICT);
    assert_eq!(stale.code(), "version_conflict");
    assert_eq!(stale.json["current"], renamed.json);
    assert_eq!(
        names(&lists(&app, &alice).await, "manufacturers"),
        ["Demo AG"]
    );

    // The calibre's links are replaced with it.
    let all = lists(&app, &alice).await;
    let special = id(&entry(&all, "calibres", ".38 Special"));
    let magnum = entry(&all, "calibres", ".357 Magnum");
    let body = json!({
        "name": ".357 Mag.", "low_stock_rounds": 100, "note": " Demo ",
        "aliases": ["357er"], "accepts": [special, special], "hidden": false, "version": 1
    });
    let reply = put(&app, &alice, &format!("/calibres/{}", id(&magnum)), body).await;
    // ".357 Mag." is the key of the seeded alias, which the update replaces.
    reply.assert(StatusCode::OK);
    assert_eq!(reply.json["aliases"], json!(["357er"]));
    assert_eq!(reply.json["accepts"], json!([special]));
    assert_eq!(reply.json["low_stock_rounds"], 100);
    assert_eq!(reply.json["note"], "Demo");
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn an_entry_in_use_cannot_be_deleted(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool).await;
    let all = lists(&app, &alice).await;
    // A category with subcategories, and a calibre that another one accepts.
    for path in [
        format!(
            "/entries/categories/{}",
            id(&entry(&all, "categories", "Werkzeug"))
        ),
        format!(
            "/entries/calibres/{}",
            id(&entry(&all, "calibres", ".38 Special"))
        ),
    ] {
        let reply = delete(&app, &alice, &path).await;
        reply.assert(StatusCode::CONFLICT);
        assert_eq!(reply.code(), "in_use", "{path}");
    }
    assert_eq!(lists(&app, &alice).await, all, "nothing changed");

    // Once nothing refers to it, it goes; a calibre takes its aliases and its own list of
    // accepted calibres along.
    for (list, entry_list, name) in [
        ("subcategories", "subcategories", "Multitool"),
        ("categories", "categories", "Werkzeug"),
        ("calibres", "calibres", ".357 Magnum"),
        ("calibres", "calibres", ".38 Special"),
    ] {
        let path = format!("/entries/{list}/{}", id(&entry(&all, entry_list, name)));
        delete(&app, &alice, &path)
            .await
            .assert(StatusCode::NO_CONTENT);
        delete(&app, &alice, &path)
            .await
            .assert(StatusCode::NOT_FOUND);
    }
    // The alias of the deleted calibre is free again.
    create(&app, &alice, "calibres", json!({ "name": ".357 Mag" })).await;
    delete(
        &app,
        &alice,
        &format!("/entries/nothing/{}", Uuid::now_v7()),
    )
    .await
    .assert(StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_merge_moves_the_references(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool).await;
    let all = lists(&app, &alice).await;

    // Categories: subcategories move, twins become one.
    let knife = id(&entry(&all, "categories", "Messer"));
    let blades = id(&create(
        &app,
        &alice,
        "categories",
        json!({ "scope": "item", "name": "Klingen", "kind": "blade" }),
    )
    .await);
    for name in ["schwert", "Dolch"] {
        create(
            &app,
            &alice,
            "subcategories",
            json!({ "category_id": blades, "name": name }),
        )
        .await;
    }
    let tool = id(&entry(&all, "categories", "Werkzeug"));
    let ammo = id(&entry(&all, "categories", "Pfeil"));
    for wrong in [&tool, &ammo] {
        let reply = merge(&app, &alice, "categories", &blades, wrong).await;
        reply.assert(StatusCode::CONFLICT);
        assert_eq!(reply.code(), "merge_mismatch");
    }
    let reply = merge(&app, &alice, "categories", &blades, &blades).await;
    assert_eq!(field_errors(&reply), ["into_id:invalid"]);
    merge(&app, &alice, "categories", &blades, &knife)
        .await
        .assert(StatusCode::NO_CONTENT);
    let after = lists(&app, &alice).await;
    assert!(find(&after, "categories", "Klingen").is_none());
    let under_knife: Vec<_> = after["subcategories"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["category_id"] == knife.as_str())
        .map(|s| s["name"].as_str().unwrap())
        .collect();
    assert_eq!(under_knife.len(), 4, "{under_knife:?}");
    assert!(under_knife.contains(&"Dolch") && under_knife.contains(&"Schwert"));
    assert!(find(&after, "subcategories", "schwert").is_none());

    // Subcategories: within one category only.
    let dagger = id(&entry(&after, "subcategories", "Dolch"));
    let sword = id(&entry(&after, "subcategories", "Schwert"));
    let multitool = id(&entry(&after, "subcategories", "Multitool"));
    merge(&app, &alice, "subcategories", &dagger, &multitool)
        .await
        .assert(StatusCode::CONFLICT);
    merge(&app, &alice, "subcategories", &dagger, &sword)
        .await
        .assert(StatusCode::NO_CONTENT);

    for (list, body) in [
        ("manufacturers", json!({ "name": "Demo Werke" })),
        ("vendors", json!({ "name": "Demo Laden", "kind": "shop" })),
    ] {
        let from = id(&create(&app, &alice, list, body.clone()).await);
        let mut other = body;
        other["name"] = json!("Demo Zwei");
        let into = id(&create(&app, &alice, list, other).await);
        merge(&app, &alice, list, &from, &into)
            .await
            .assert(StatusCode::NO_CONTENT);
        assert_eq!(names(&lists(&app, &alice).await, list), ["Demo Zwei"]);
    }
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_merged_calibre_hands_over_its_spellings_and_accepted_calibres(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool).await;
    let all = lists(&app, &alice).await;
    let special = id(&entry(&all, "calibres", ".38 Special"));
    let acp = id(&entry(&all, "calibres", ".45 ACP"));
    let typed = id(&create(
        &app,
        &alice,
        "calibres",
        json!({
            "name": "38er", "aliases": ["38 Spez."], "low_stock_rounds": 50,
            "accepts": [acp, special]
        }),
    )
    .await);
    // Another chamber accepts the one that goes.
    let chamber = json!({ "name": "Demo Lager", "accepts": [typed, special] });
    create(&app, &alice, "calibres", chamber).await;

    merge(&app, &alice, "calibres", &typed, &special)
        .await
        .assert(StatusCode::NO_CONTENT);
    let after = lists(&app, &alice).await;
    assert!(find(&after, "calibres", "38er").is_none());
    let kept = entry(&after, "calibres", ".38 Special");
    assert_eq!(kept["aliases"], json!(["38er", "38 Spez.", ".38 Spl"]));
    assert_eq!(kept["low_stock_rounds"], 50, "fills a gap");
    // What it accepted, without itself.
    assert_eq!(kept["accepts"], json!([acp]));
    assert_eq!(kept["version"], 2);
    assert_eq!(
        entry(&after, "calibres", "Demo Lager")["accepts"],
        json!([special])
    );
    assert_eq!(
        entry(&after, "calibres", ".357 Magnum")["accepts"],
        json!([special])
    );
}

/// Data access: another inventory's entries are `404` everywhere an ID can be given, and
/// stay as they are.
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_second_user_gets_404_for_the_first_users_entries(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool).await;
    let maker = id(&create(
        &app,
        &alice,
        "manufacturers",
        json!({ "name": "Demo Werke" }),
    )
    .await);
    let vendor = json!({ "name": "Demo Laden", "kind": "shop" });
    let vendor = id(&create(&app, &alice, "vendors", vendor).await);
    let place = json!({ "name": "Demo Anlage" });
    let place = id(&create(&app, &alice, "places", place).await);
    let facility = json!({ "place_id": place, "name": "25 m", "rate_rappen": 1200 });
    let facility = id(&create(&app, &alice, "facilities", facility).await);
    let his_place = json!({ "name": "His Anlage" });
    let his_place = id(&create(&app, &bob, "places", his_place).await);
    let his_facility = json!({ "place_id": his_place, "name": "25 m" });
    let his_facility = id(&create(&app, &bob, "facilities", his_facility).await);
    let hers = lists(&app, &alice).await;
    let category = id(&entry(&hers, "categories", "Messer"));
    let subcategory = id(&entry(&hers, "subcategories", "Schwert"));
    let calibre = id(&entry(&hers, "calibres", ".45 ACP"));
    let his = lists(&app, &bob).await;
    assert_eq!(his["manufacturers"], json!([]));
    assert!(!his.to_string().contains(&category));

    let update = json!({ "name": "Taken over", "hidden": true, "version": 1 });
    let mut vendor_update = update.clone();
    vendor_update["kind"] = json!("shop");
    let calibre_update = json!({
        "name": "Taken over", "aliases": [], "accepts": [], "hidden": true, "version": 1
    });
    for (path, body) in [
        (format!("/places/{place}"), update.clone()),
        (format!("/facilities/{facility}"), update.clone()),
    ] {
        put(&app, &bob, &path, body)
            .await
            .assert(StatusCode::NOT_FOUND);
    }
    for (path, body) in [
        (format!("/categories/{category}"), update.clone()),
        (format!("/subcategories/{subcategory}"), update.clone()),
        (format!("/manufacturers/{maker}"), update),
        (format!("/vendors/{vendor}"), vendor_update),
        (format!("/calibres/{calibre}"), calibre_update),
    ] {
        put(&app, &bob, &path, body)
            .await
            .assert(StatusCode::NOT_FOUND);
    }
    for (list, id_of_hers, his_own) in [
        (
            "categories",
            &category,
            id(&entry(&his, "categories", "Messer")),
        ),
        (
            "subcategories",
            &subcategory,
            id(&entry(&his, "subcategories", "Schwert")),
        ),
        (
            "calibres",
            &calibre,
            id(&entry(&his, "calibres", ".45 ACP")),
        ),
        (
            "manufacturers",
            &maker,
            id(&create(&app, &bob, "manufacturers", json!({ "name": "His" })).await),
        ),
        (
            "vendors",
            &vendor,
            id(&create(
                &app,
                &bob,
                "vendors",
                json!({ "name": "His", "kind": "shop" }),
            )
            .await),
        ),
        ("places", &place, his_place),
        ("facilities", &facility, his_facility),
    ] {
        delete(&app, &bob, &format!("/entries/{list}/{id_of_hers}"))
            .await
            .assert(StatusCode::NOT_FOUND);
        merge(&app, &bob, list, id_of_hers, &his_own)
            .await
            .assert(StatusCode::NOT_FOUND);
        merge(&app, &bob, list, &his_own, id_of_hers)
            .await
            .assert(StatusCode::NOT_FOUND);
    }
    // In the body: her category and her calibre.
    let body = json!({ "category_id": category, "name": "Demo" });
    post(&app, &bob, "/subcategories", body)
        .await
        .assert(StatusCode::NOT_FOUND);
    let body = json!({ "place_id": place, "name": "Demo" });
    post(&app, &bob, "/facilities", body)
        .await
        .assert(StatusCode::NOT_FOUND);
    let body = json!({ "name": "Demo", "accepts": [calibre] });
    post(&app, &bob, "/calibres", body)
        .await
        .assert(StatusCode::NOT_FOUND);
    assert!(find(&lists(&app, &bob).await, "calibres", "Demo").is_none());
    assert_eq!(lists(&app, &alice).await, hers);
}

/// Places and their facilities (M2.1): nothing is seeded, create, update and delete, a
/// place's name once per inventory and a facility's once per place, the rate in whole Rappen.
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn places_and_their_facilities_are_kept(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool).await;
    let none = lists(&app, &alice).await;
    assert_eq!(none["places"], json!([]));
    assert_eq!(none["facilities"], json!([]));

    let range = json!({ "name": " Demo Anlage ", "note": "  " });
    let range = create(&app, &alice, "places", range).await;
    assert_eq!(range["name"], "Demo Anlage");
    assert_eq!(range["note"], Value::Null);
    let other = id(&create(&app, &alice, "places", json!({ "name": "Demo Stand" })).await);
    let again = post(&app, &alice, "/places", json!({ "name": "demo-anlage" })).await;
    assert_eq!(field_errors(&again), ["name:taken"]);

    let hall = json!({ "place_id": range["id"], "name": "25 m", "rate_rappen": 1250 });
    let hall = create(&app, &alice, "facilities", hall).await;
    assert_eq!(hall["rate_rappen"], 1250);
    assert_eq!(hall["place_id"], range["id"]);
    let again = json!({ "place_id": range["id"], "name": "25M" });
    let reply = post(&app, &alice, "/facilities", again).await;
    assert_eq!(field_errors(&reply), ["name:taken"]);
    // The same name at another place; no rate.
    let elsewhere = json!({ "place_id": other, "name": "25 m" });
    let elsewhere = create(&app, &alice, "facilities", elsewhere).await;
    assert_eq!(elsewhere["rate_rappen"], Value::Null);
    for rate in [-1_i64, 9_007_199_254_740_992] {
        let body = json!({ "place_id": range["id"], "name": "300 m", "rate_rappen": rate });
        let reply = post(&app, &alice, "/facilities", body).await;
        assert_eq!(field_errors(&reply), ["rate_rappen:invalid"], "{rate}");
    }

    let path = format!("/facilities/{}", id(&hall));
    let update = json!({
        "name": "Halle 25 m", "rate_rappen": null, "note": " Demo ", "hidden": true, "version": 1
    });
    let reply = put(&app, &alice, &path, update.clone()).await;
    reply.assert(StatusCode::OK);
    assert_eq!(reply.json["rate_rappen"], Value::Null);
    assert_eq!(reply.json["note"], "Demo");
    assert_eq!(reply.json["hidden"], true);
    assert_eq!(reply.json["version"], 2);
    let stale = put(&app, &alice, &path, update).await;
    stale.assert(StatusCode::CONFLICT);
    assert_eq!(stale.code(), "version_conflict");
    let update = json!({ "name": "Demo Anlage", "note": "Demo", "hidden": false, "version": 1 });
    let reply = put(&app, &alice, &format!("/places/{}", id(&range)), update).await;
    reply.assert(StatusCode::OK);
    assert_eq!(reply.json["note"], "Demo");

    // A place with facilities is in use.
    let place = format!("/entries/places/{}", id(&range));
    let reply = delete(&app, &alice, &place).await;
    reply.assert(StatusCode::CONFLICT);
    assert_eq!(reply.code(), "in_use");
    delete(&app, &alice, &format!("/entries/facilities/{}", id(&hall)))
        .await
        .assert(StatusCode::NO_CONTENT);
    delete(&app, &alice, &place)
        .await
        .assert(StatusCode::NO_CONTENT);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn merged_places_keep_their_facilities(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool).await;
    let from = json!({ "name": "Demo Alt", "note": "Demo Bemerkung" });
    let from = id(&create(&app, &alice, "places", from).await);
    let into = id(&create(&app, &alice, "places", json!({ "name": "Demo Neu" })).await);
    let other = id(&create(&app, &alice, "places", json!({ "name": "Demo Dritte" })).await);
    let facility = async |place: &str, name: &str, rate: Option<i64>, note: Option<&str>| {
        let body = json!({ "place_id": place, "name": name, "rate_rappen": rate, "note": note });
        id(&create(&app, &alice, "facilities", body).await)
    };
    facility(&from, "25 m", Some(1200), Some("alt")).await;
    let moving = facility(&from, "300 m", Some(2000), None).await;
    let twin = facility(&into, "25M", None, Some("neu")).await;
    let outside = facility(&other, "25 m", None, None).await;

    // Facilities merge within their place only.
    let reply = merge(&app, &alice, "facilities", &outside, &twin).await;
    reply.assert(StatusCode::CONFLICT);
    assert_eq!(reply.code(), "merge_mismatch");
    let reply = merge(&app, &alice, "places", &from, &from).await;
    assert_eq!(field_errors(&reply), ["into_id:invalid"]);

    merge(&app, &alice, "places", &from, &into)
        .await
        .assert(StatusCode::NO_CONTENT);
    let after = lists(&app, &alice).await;
    assert_eq!(names(&after, "places"), ["Demo Dritte", "Demo Neu"]);
    assert_eq!(
        entry(&after, "places", "Demo Neu")["note"],
        "Demo Bemerkung"
    );
    assert_eq!(after["facilities"].as_array().unwrap().len(), 3);
    // The twin stays, with the rate it lacked and its own remark.
    let kept = entry(&after, "facilities", "25M");
    assert_eq!(kept["id"], twin.as_str());
    assert_eq!(kept["rate_rappen"], 1200);
    assert_eq!(kept["note"], "neu");
    assert_eq!(entry(&after, "facilities", "300 m")["place_id"], into);

    merge(&app, &alice, "facilities", &moving, &twin)
        .await
        .assert(StatusCode::NO_CONTENT);
    let kept = entry(&lists(&app, &alice).await, "facilities", "25M");
    assert_eq!(kept["rate_rappen"], 1200, "its own rate stays");
}

/// Later tables that refer to a list must be handled by the merge (`api/lists.rs`): this
/// fails when a foreign key appears that is not listed here.
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn every_reference_to_a_list_is_known_to_the_merge(pool: PgPool) {
    let references: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT conrelid::regclass::text, confrelid::regclass::text, confdeltype::text
         FROM pg_constraint
         WHERE contype = 'f' AND confrelid::regclass::text IN
           ('categories', 'subcategories', 'manufacturers', 'vendors', 'calibres', 'places',
            'facilities')
         ORDER BY 1, 2, 3",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let references: Vec<_> = references
        .iter()
        .map(|(from, to, on_delete)| (from.as_str(), to.as_str(), on_delete.as_str()))
        .collect();
    assert_eq!(
        references,
        [
            // Products of ammunition (M1.8): brand and calibre merges can make two one.
            ("ammo_types", "calibres", "a"),
            ("ammo_types", "categories", "a"),
            ("ammo_types", "manufacturers", "a"),
            ("ammo_types", "vendors", "a"),
            // Part of the calibre ('c'), or in use ('a', no action).
            ("calibre_accepts", "calibres", "a"),
            ("calibre_accepts", "calibres", "c"),
            ("calibre_aliases", "calibres", "c"),
            // Events (M3.2): like sessions, the place and the facility of a place.
            ("events", "facilities", "a"),
            ("events", "places", "a"),
            ("facilities", "places", "a"),
            ("item_calibres", "calibres", "a"),
            ("items", "categories", "a"),
            ("items", "manufacturers", "a"),
            // Of the inventory, and of the item's category (follows a merge: on update cascade).
            ("items", "subcategories", "a"),
            ("items", "subcategories", "a"),
            ("items", "vendors", "a"),
            ("purchases", "vendors", "a"),
            // Sessions (M2.2): the place and the facility of a place, the calibre of foreign
            // ammunition; merges move them.
            ("range_sessions", "facilities", "a"),
            ("range_sessions", "places", "a"),
            ("session_lines", "calibres", "a"),
            ("subcategories", "categories", "a"),
        ]
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn deleting_an_inventory_takes_its_lists_along(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool.clone()).await;
    let hers = lists(&app, &alice).await;
    let his = lists(&app, &bob).await;
    // An item that refers to her lists goes along with them.
    let calibre = &hers["calibres"][0]["id"];
    let category = hers["categories"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "shooting")
        .unwrap();
    let weapon = request(Method::POST, "/api/v1/items")
        .token(&alice.token)
        .json(&json!({ "category_id": category["id"], "model": "M", "calibre_ids": [calibre] }))
        .send(&app)
        .await;
    weapon.assert(StatusCode::CREATED);
    let accessory = hers["categories"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "accessory")
        .unwrap();
    request(Method::POST, "/api/v1/items")
        .token(&alice.token)
        .json(&json!({ "category_id": accessory["id"], "model": "A",
                       "mount": { "host_id": weapon.json["id"] } }))
        .send(&app)
        .await
        .assert(StatusCode::CREATED);
    let range = create(&app, &alice, "places", json!({ "name": "Demo Anlage" })).await;
    let hall = json!({ "place_id": range["id"], "name": "25 m" });
    create(&app, &alice, "facilities", hall).await;
    // Ammunition with a box and a movement goes along too.
    let brand = create(
        &app,
        &alice,
        "manufacturers",
        json!({ "name": "Demo Munition" }),
    )
    .await["id"]
        .clone();
    let ammo_category = hers["categories"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["scope"] == "ammo")
        .unwrap();
    let product = request(Method::POST, "/api/v1/ammo/types")
        .token(&alice.token)
        .json(
            &json!({ "category_id": ammo_category["id"], "calibre_id": calibre,
                       "manufacturer_id": brand, "name": "Demo" }),
        )
        .send(&app)
        .await;
    product.assert(StatusCode::CREATED);
    let purchase = request(Method::POST, "/api/v1/ammo/purchases")
        .token(&alice.token)
        .json(
            &json!({ "lines": [{ "ammo_type_id": product.json["id"], "boxes": 2,
                                   "rounds_per_box": 20 }] }),
        )
        .send(&app)
        .await;
    purchase.assert(StatusCode::CREATED);
    let box_id = purchase.json["boxes"][0]["id"].as_str().unwrap();
    request(
        Method::POST,
        &format!("/api/v1/ammo/boxes/{box_id}/movements"),
    )
    .token(&alice.token)
    .json(&json!({ "reason": "lost", "rounds": -20 }))
    .send(&app)
    .await
    .assert(StatusCode::CREATED);
    // A session at the place with the weapon, a booked box and a chosen one goes along too.
    let second_box = purchase.json["boxes"][1]["id"].as_str().unwrap();
    request(Method::POST, "/api/v1/range-sessions")
        .token(&alice.token)
        .json(&json!({ "place_id": range["id"], "lines": [
            { "item_id": weapon.json["id"], "ammo_type_id": product.json["id"], "shots": 5,
              "boxes": [{ "box_id": second_box, "rounds": 5 }] },
            { "foreign_ammo": "Demo", "foreign_calibre_id": calibre, "shots": 1 },
        ] }))
        .send(&app)
        .await
        .assert(StatusCode::CREATED);
    sqlx::query("DELETE FROM inventories WHERE id = $1")
        .bind(alice.inventory)
        .execute(&pool)
        .await
        .unwrap();
    for table in [
        "categories",
        "subcategories",
        "calibres",
        "calibre_aliases",
        "calibre_accepts",
        "places",
        "facilities",
        "items",
        "item_calibres",
        "mounts",
        "ammo_types",
        "ammo_box_numbers",
        "purchases",
        "ammo_boxes",
        "ammo_movements",
        "range_sessions",
        "session_lines",
        "session_line_boxes",
        "events",
        "event_participants",
        "event_prep_rates",
        "cost_lines",
        "cost_shares",
        "event_box_prices",
    ] {
        let left: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM {table} WHERE inventory_id = $1"
        )))
        .bind(alice.inventory)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(left, 0, "{table}");
    }
    assert_eq!(lists(&app, &bob).await, his);
}
