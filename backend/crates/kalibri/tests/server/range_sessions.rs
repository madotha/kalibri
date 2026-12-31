//! Shooting sessions (M2.2): the combinations of weapon and ammunition, a borrowed weapon,
//! oldest-first allocation with open boxes first, chosen boxes with the hint for an older box,
//! shortage, reusable ammunition, editing (also after a later session emptied a box, and after a
//! stock count, where neither "remove first" nor "add first" would fit into the box), the cost
//! by place in the box's ledger, a double submit, the trash and restore, merges, and another
//! inventory answering `404`. Every test ends with [`assert_sessions`], which includes the
//! ledger's own [`assert_ledger`].

use axum::{
    Router,
    http::{Method, StatusCode},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    ammo::assert_ledger,
    common::{Reply, SignedIn, TwoUsers, burst, count, request, two_users},
    items::{Lists, field_errors, id, list_entry},
};

pub(crate) async fn sessions(
    app: &Router,
    user: &SignedIn,
    method: Method,
    path: &str,
    body: Value,
) -> Reply {
    let mut call = request(method, &format!("/api/v1/range-sessions{path}")).token(&user.token);
    if !body.is_null() {
        call = call.json(&body);
    }
    call.send(app).await
}

pub(crate) async fn save(app: &Router, user: &SignedIn, body: Value) -> Value {
    let reply = sessions(app, user, Method::POST, "", body).await;
    reply.assert(StatusCode::CREATED);
    reply.json
}

pub(crate) async fn edit(app: &Router, user: &SignedIn, session: &Value, body: Value) -> Reply {
    let mut body = body;
    body["version"] = session["version"].clone();
    sessions(app, user, Method::PUT, &format!("/{}", id(session)), body).await
}

async fn api(app: &Router, user: &SignedIn, method: Method, path: &str, body: Value) -> Reply {
    let mut call = request(method, &format!("/api/v1{path}")).token(&user.token);
    if !body.is_null() {
        call = call.json(&body);
    }
    call.send(app).await
}

/// A made-up product of the category and calibre.
pub(crate) async fn product(
    app: &Router,
    user: &SignedIn,
    lists: &Lists,
    category: &str,
    calibre: &str,
    name: &str,
) -> String {
    let brand = list_entry(
        app,
        user,
        "manufacturers",
        json!({ "name": format!("Demo {name}") }),
    )
    .await;
    let reply = api(
        app,
        user,
        Method::POST,
        "/ammo/types",
        json!({
            "category_id": lists.id("categories", category),
            "calibre_id": lists.id("calibres", calibre),
            "manufacturer_id": brand,
            "name": name,
        }),
    )
    .await;
    reply.assert(StatusCode::CREATED);
    id(&reply.json)
}

/// Buys `n` boxes of `size` rounds at `price` Rappen each; their IDs by number.
pub(crate) async fn buy(
    app: &Router,
    user: &SignedIn,
    product: &str,
    n: i32,
    size: i32,
    price: Option<i64>,
    date: &str,
) -> Vec<String> {
    let price = price.map_or(Value::Null, |p| json!({ "per_box": p }));
    let reply = api(
        app,
        user,
        Method::POST,
        "/ammo/purchases",
        json!({ "date": date, "lines": [{ "ammo_type_id": product, "boxes": n, "rounds_per_box": size, "price": price }] }),
    )
    .await;
    reply.assert(StatusCode::CREATED);
    let mut boxes: Vec<(i64, String)> = reply.json["boxes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| (b["box_no"].as_i64().unwrap(), id(b)))
        .collect();
    boxes.sort();
    boxes.into_iter().map(|(_, id)| id).collect()
}

pub(crate) async fn weapon(
    app: &Router,
    user: &SignedIn,
    lists: &Lists,
    ownership: &str,
) -> String {
    let reply = api(
        app,
        user,
        Method::POST,
        "/items",
        json!({ "category_id": lists.firearm(), "model": format!("Demo {ownership}"), "ownership": ownership }),
    )
    .await;
    reply.assert(StatusCode::CREATED);
    id(&reply.json)
}

pub(crate) async fn remaining(app: &Router, user: &SignedIn, box_id: &str) -> i64 {
    let reply = api(
        app,
        user,
        Method::GET,
        &format!("/ammo/boxes/{box_id}"),
        Value::Null,
    )
    .await;
    reply.assert(StatusCode::OK);
    reply.json["box"]["rounds_remaining"].as_i64().unwrap()
}

/// (box, rounds) of a line, in the order taken.
pub(crate) fn takes(line: &Value) -> Vec<(String, i64)> {
    line["boxes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            (
                b["box_id"].as_str().unwrap().to_owned(),
                b["rounds"].as_i64().unwrap(),
            )
        })
        .collect()
}

fn take(box_id: &str, rounds: i64) -> (String, i64) {
    (box_id.to_owned(), rounds)
}

/// The invariants of sessions on top of [`assert_ledger`]: every stock line of a live session
/// has `consumed = -sum(its movements) + unallocated`, a line without stock and a session in
/// the trash have no movements, and a movement's line is of the same inventory.
pub(crate) async fn assert_sessions(pool: &PgPool) {
    assert_ledger(pool).await;
    let off: Vec<Uuid> = sqlx::query_scalar(
        "SELECT l.id FROM session_lines l
         JOIN range_sessions s ON s.id = l.session_id
         LEFT JOIN (SELECT session_line_id, sum(rounds) AS moved FROM ammo_movements
                    WHERE session_line_id IS NOT NULL GROUP BY session_line_id) m
                ON m.session_line_id = l.id
         WHERE CASE WHEN s.deleted_at IS NULL AND l.books_stock
                    THEN l.consumed <> -coalesce(m.moved, 0) + l.unallocated
                    ELSE m.moved IS NOT NULL END",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    assert!(off.is_empty(), "session lines off their movements: {off:?}");
    let foreign: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ammo_movements m JOIN session_lines l ON l.id = m.session_line_id
         JOIN ammo_boxes b ON b.id = m.box_id
         WHERE l.inventory_id <> m.inventory_id OR b.ammo_type_id <> l.ammo_type_id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(
        foreign, 0,
        "movements of a line in another inventory or product"
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn every_combination_of_weapon_and_ammunition_books_and_counts(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let nine = product(
        &app,
        &alice,
        &lists,
        "Pistolenpatrone",
        "9mm Luger",
        "Demo FMJ",
    )
    .await;
    let boxes = buy(&app, &alice, &nine, 2, 50, Some(2000), "2026-03-01").await;
    let own = weapon(&app, &alice, &lists, "own").await;
    let borrowed = weapon(&app, &alice, &lists, "borrowed").await;
    let calibre = lists.id("calibres", "9mm Luger");
    let session = save(
        &app,
        &alice,
        json!({
            "date": "2026-04-01",
            "note": "Demo Training",
            "lines": [
                { "item_id": own, "ammo_type_id": nine, "shots": 30 },
                { "item_id": own, "foreign_ammo": "Demo Fremdmunition", "foreign_calibre_id": calibre, "shots": 20 },
                { "foreign_weapon": "Demo Fremdwaffe", "ammo_type_id": nine, "shots": 6, "approximate": true },
                { "foreign_weapon": "Demo Fremdwaffe", "foreign_ammo": "Demo Fremd", "shots": 10 },
                { "ammo_type_id": nine, "shots": 0, "consumed": 4, "note": "Demo weitergegeben" },
                { "item_id": borrowed, "ammo_type_id": nine, "shots": 25 },
            ],
        }),
    )
    .await;
    let lines = session["lines"].as_array().unwrap();
    let books: Vec<bool> = lines
        .iter()
        .map(|l| l["books_stock"].as_bool().unwrap())
        .collect();
    assert_eq!(books, [true, false, true, false, true, true]);
    let consumed: Vec<i64> = lines
        .iter()
        .map(|l| l["consumed"].as_i64().unwrap())
        .collect();
    assert_eq!(consumed, [30, 20, 6, 10, 4, 25]);
    // Oldest first through the lines: 30 + 6 + 4 + 10 from #1, then 15 from #2.
    assert_eq!(takes(&lines[0]), [take(&boxes[0], 30)]);
    assert!(takes(&lines[1]).is_empty() && takes(&lines[3]).is_empty());
    assert_eq!(takes(&lines[2]), [take(&boxes[0], 6)]);
    assert_eq!(takes(&lines[4]), [take(&boxes[0], 4)]);
    assert_eq!(takes(&lines[5]), [take(&boxes[0], 10), take(&boxes[1], 15)]);
    assert_eq!(lines[2]["approximate"], true);
    assert_eq!(lines[5]["item_id"], borrowed.as_str());
    assert_eq!(lines[5]["shots"], 25);
    assert_eq!(session["shots"], 91);
    assert_eq!(session["unallocated"], 0);
    // 65 rounds at 20.00 per 50: 40 Rappen each.
    assert_eq!(session["cost_rappen"], 2600);
    assert_eq!(lines[0]["cost_rappen"], 1200);
    assert_eq!(session["lines_without_price"], 0);
    assert_eq!(remaining(&app, &alice, &boxes[0]).await, 0);
    assert_eq!(remaining(&app, &alice, &boxes[1]).await, 35);
    // The box's ledger names the session.
    let detail = api(
        &app,
        &alice,
        Method::GET,
        &format!("/ammo/boxes/{}", boxes[1]),
        Value::Null,
    )
    .await;
    assert_eq!(detail.json["movements"][0]["reason"], "session");
    assert_eq!(
        detail.json["movements"][0]["session_id"],
        id(&session).as_str()
    );
    assert_eq!(detail.json["movements"][0]["date"], "2026-04-01");
    // Read back as saved; listed.
    let read = sessions(
        &app,
        &alice,
        Method::GET,
        &format!("/{}", id(&session)),
        Value::Null,
    )
    .await;
    read.assert(StatusCode::OK);
    assert_eq!(read.json, session);
    let list = sessions(&app, &alice, Method::GET, "", Value::Null).await;
    assert_eq!(list.json[0]["id"], id(&session).as_str());
    assert_eq!(list.json[0]["lines"], 6);
    assert_eq!(list.json[0]["shots"], 91);
    // A weapon that is not one, a session movement by hand, and the item's kind.
    let knife = api(
        &app,
        &alice,
        Method::POST,
        "/items",
        json!({ "category_id": lists.id("categories", "Messer"), "model": "Demo Messer" }),
    )
    .await;
    let reply = sessions(
        &app,
        &alice,
        Method::POST,
        "",
        json!({ "lines": [{ "item_id": id(&knife.json), "ammo_type_id": nine, "shots": 1 }] }),
    )
    .await;
    assert_eq!(field_errors(&reply), ["lines[0].item_id:invalid"]);
    let reply = api(
        &app,
        &alice,
        Method::POST,
        &format!("/ammo/boxes/{}/movements", boxes[1]),
        json!({ "reason": "session", "rounds": -1 }),
    )
    .await;
    assert_eq!(field_errors(&reply), ["reason:invalid"]);
    let item = api(
        &app,
        &alice,
        Method::GET,
        &format!("/items/{own}"),
        Value::Null,
    )
    .await;
    let mut input = crate::items::as_input(&item.json);
    input["category_id"] = json!(lists.id("categories", "Werkzeug"));
    let reply = api(&app, &alice, Method::PUT, &format!("/items/{own}"), input).await;
    assert_eq!(field_errors(&reply), ["category_id:in_sessions"]);
    assert_sessions(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn boxes_are_taken_oldest_first_or_as_chosen_and_a_shortage_stays_open(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let nine = product(
        &app,
        &alice,
        &lists,
        "Pistolenpatrone",
        "9mm Luger",
        "Demo FMJ",
    )
    .await;
    let late = buy(&app, &alice, &nine, 1, 50, None, "2026-02-01").await;
    let early = buy(&app, &alice, &nine, 2, 50, Some(1000), "2026-01-01").await;
    // The purchase date counts before the number: the later bought #1 comes last.
    let first = save(
        &app,
        &alice,
        json!({ "lines": [{ "ammo_type_id": nine, "shots": 60 }] }),
    )
    .await;
    assert_eq!(
        takes(&first["lines"][0]),
        [take(&early[0], 50), take(&early[1], 10)]
    );
    // An open box before an older sealed one: #2 is open now, so a chosen sealed box is
    // "newer" and gets the hint, and the next session finishes #2 first.
    let chosen = save(
        &app,
        &alice,
        json!({ "lines": [{ "ammo_type_id": nine, "shots": 5, "boxes": [{ "box_id": late[0], "rounds": 5 }] }] }),
    )
    .await;
    let line = &chosen["lines"][0];
    assert_eq!(takes(line), [take(&late[0], 5)]);
    assert_eq!(
        line["chosen_boxes"],
        json!([{ "box_id": late[0], "rounds": 5 }])
    );
    assert_eq!(line["boxes"][0]["older_box_id"], early[1].as_str());
    assert_eq!(line["without_price"], true);
    assert_eq!(chosen["lines_without_price"], 1);
    assert_eq!(chosen["cost_rappen"], 0);
    let next = save(
        &app,
        &alice,
        json!({ "lines": [{ "ammo_type_id": nine, "shots": 45 }] }),
    )
    .await;
    assert_eq!(
        takes(&next["lines"][0]),
        [take(&early[1], 40), take(&late[0], 5)]
    );
    assert_eq!(next["lines"][0]["boxes"][1]["older_box_id"], Value::Null);
    // Shortage: 40 left in the product, 50 asked; a chosen box short of rounds likewise.
    let short = save(
        &app,
        &alice,
        json!({ "lines": [{ "ammo_type_id": nine, "shots": 50 }] }),
    )
    .await;
    assert_eq!(takes(&short["lines"][0]), [take(&late[0], 40)]);
    assert_eq!(short["lines"][0]["unallocated"], 10);
    assert_eq!(short["unallocated"], 10);
    let none = save(
        &app,
        &alice,
        json!({ "lines": [{ "ammo_type_id": nine, "shots": 3, "boxes": [{ "box_id": early[0], "rounds": 3 }] }] }),
    )
    .await;
    assert_eq!(takes(&none["lines"][0]), Vec::<(String, i64)>::new());
    assert_eq!(none["lines"][0]["unallocated"], 3);
    // Chosen rounds must add up; a box of another product is refused.
    let other = product(
        &app,
        &alice,
        &lists,
        "Pistolenpatrone",
        "9mm Luger",
        "Demo HP",
    )
    .await;
    let other_box = buy(&app, &alice, &other, 1, 50, None, "2026-01-01").await;
    for (boxes, error) in [
        (
            json!([{ "box_id": late[0], "rounds": 2 }]),
            "lines[0].boxes:sum",
        ),
        (
            json!([{ "box_id": other_box[0], "rounds": 3 }]),
            "lines[0].boxes:invalid",
        ),
        (
            json!([{ "box_id": late[0], "rounds": 1 }, { "box_id": late[0], "rounds": 2 }]),
            "lines[0].boxes:invalid",
        ),
        (
            json!([{ "box_id": late[0], "rounds": 0 }]),
            "lines[0].boxes[0].rounds:invalid",
        ),
    ] {
        let reply = sessions(
            &app,
            &alice,
            Method::POST,
            "",
            json!({ "lines": [{ "ammo_type_id": nine, "shots": 3, "boxes": boxes }] }),
        )
        .await;
        assert_eq!(field_errors(&reply), [error]);
    }
    assert_sessions(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn reusable_ammunition_leaves_the_stock_only_when_lost(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let bolts = product(
        &app,
        &alice,
        &lists,
        "Armbrustbolzen",
        "9mm Luger",
        "Demo Bolzen",
    )
    .await;
    let quiver = buy(&app, &alice, &bolts, 1, 12, Some(6000), "2026-01-01").await;
    let session = save(
        &app,
        &alice,
        json!({ "lines": [
            { "ammo_type_id": bolts, "shots": 36 },
            { "ammo_type_id": bolts, "shots": 12, "consumed": 2, "note": "Demo zwei verloren" },
        ] }),
    )
    .await;
    assert_eq!(session["lines"][0]["consumed"], 0);
    assert_eq!(takes(&session["lines"][0]), Vec::<(String, i64)>::new());
    assert_eq!(takes(&session["lines"][1]), [take(&quiver[0], 2)]);
    assert_eq!(session["shots"], 48);
    assert_eq!(session["cost_rappen"], 1000);
    assert_eq!(remaining(&app, &alice, &quiver[0]).await, 10);
    assert_sessions(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn editing_books_again_without_tripping_the_ledger(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let nine = product(
        &app,
        &alice,
        &lists,
        "Pistolenpatrone",
        "9mm Luger",
        "Demo FMJ",
    )
    .await;
    let boxes = buy(&app, &alice, &nine, 3, 50, Some(2000), "2026-01-01").await;
    let (one, two, three) = (&boxes[0], &boxes[1], &boxes[2]);
    let auto = |n: i64| json!({ "ammo_type_id": nine, "shots": n });
    // A takes 30 of #1; B takes the other 20, emptying it, and 5 of #2.
    let a = save(
        &app,
        &alice,
        json!({ "date": "2026-02-01", "lines": [auto(30)] }),
    )
    .await;
    let b = save(
        &app,
        &alice,
        json!({ "date": "2026-02-02", "lines": [auto(25)] }),
    )
    .await;
    assert_eq!(takes(&b["lines"][0]), [take(one, 20), take(two, 5)]);
    // A again, only the remark changed: it keeps #1 (sealed again once its rounds are back,
    // while #2 is open), although #1 is empty now.
    let line_id = id(&a["lines"][0]);
    let same = json!({ "date": "2026-02-01", "note": "Demo", "lines": [{ "id": line_id, "ammo_type_id": nine, "shots": 30 }] });
    let reply = edit(&app, &alice, &a, same).await;
    reply.assert(StatusCode::OK);
    let a = reply.json;
    assert_eq!(takes(&a["lines"][0]), [take(one, 30)]);
    assert_eq!(a["lines"][0]["id"], line_id.as_str());
    assert_sessions(&pool).await;
    // More rounds than #1 can give back: the rest oldest first, from the open #2.
    let more = json!({ "date": "2026-02-01", "lines": [{ "id": line_id, "ammo_type_id": nine, "shots": 40 }] });
    let a = edit(&app, &alice, &a, more).await.json.clone();
    assert_eq!(takes(&a["lines"][0]), [take(one, 30), take(two, 10)]);
    assert_sessions(&pool).await;
    // A chosen box that a later session emptied: the difference is unallocated.
    let chosen = json!({ "date": "2026-02-01", "lines": [{ "id": line_id, "ammo_type_id": nine, "shots": 35,
        "boxes": [{ "box_id": one, "rounds": 35 }] }] });
    let a = edit(&app, &alice, &a, chosen).await.json.clone();
    assert_eq!(takes(&a["lines"][0]), [take(one, 30)]);
    assert_eq!(a["lines"][0]["unallocated"], 5);
    assert_eq!(remaining(&app, &alice, one).await, 0);
    assert_eq!(remaining(&app, &alice, two).await, 45);
    assert_sessions(&pool).await;
    // A stock count of #3 after C took 10 from it finds 5 more: C's 10 would overfill the box
    // when given back first, and 48 would empty it below 0 when taken first; the result (7)
    // fits, and the edit goes through.
    let c = save(
        &app,
        &alice,
        json!({ "lines": [{ "ammo_type_id": nine, "shots": 10, "boxes": [{ "box_id": three, "rounds": 10 }] }] }),
    )
    .await;
    let counted = api(
        &app,
        &alice,
        Method::POST,
        &format!("/ammo/types/{nine}/stock-count"),
        json!({ "boxes": [{ "box_id": three, "rounds_before": 40, "counted": 45 }] }),
    )
    .await;
    counted.assert(StatusCode::OK);
    let c_line = id(&c["lines"][0]);
    let reply = edit(
        &app,
        &alice,
        &c,
        json!({ "lines": [{ "id": c_line, "ammo_type_id": nine, "shots": 48, "boxes": [{ "box_id": three, "rounds": 48 }] }] }),
    )
    .await;
    reply.assert(StatusCode::OK);
    assert_eq!(remaining(&app, &alice, three).await, 7);
    assert_sessions(&pool).await;
    // Giving all of C back would overfill #3 (50 + 5): refused, nothing changed.
    let c = reply.json.clone();
    let reply = edit(
        &app,
        &alice,
        &c,
        json!({ "lines": [{ "id": c_line, "foreign_ammo": "Demo Fremd", "shots": 48 }] }),
    )
    .await;
    reply.assert(StatusCode::CONFLICT);
    assert_eq!(reply.code(), "stock_changed");
    assert_eq!(remaining(&app, &alice, three).await, 7);
    // A line removed gives its rounds back, a new one books; a stale version is refused.
    let reply = edit(
        &app,
        &alice,
        &a,
        json!({ "date": "2026-02-01", "lines": [{ "ammo_type_id": nine, "shots": 1, "boxes": [{ "box_id": two, "rounds": 1 }] }] }),
    )
    .await;
    reply.assert(StatusCode::OK);
    assert_eq!(takes(&reply.json["lines"][0]), [take(two, 1)]);
    assert_eq!(remaining(&app, &alice, one).await, 30);
    let stale = edit(&app, &alice, &a, json!({ "lines": [auto(1)] })).await;
    stale.assert(StatusCode::CONFLICT);
    assert_eq!(stale.code(), "version_conflict");
    // Another session's line is not one of this one.
    let fresh = reply.json.clone();
    let reply = edit(
        &app,
        &alice,
        &fresh,
        json!({ "lines": [{ "id": id(&b["lines"][0]), "ammo_type_id": nine, "shots": 1 }] }),
    )
    .await;
    assert_eq!(field_errors(&reply), ["lines[0].id:invalid"]);
    assert_sessions(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_cost_counts_by_place_in_the_box(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let slugs = product(
        &app,
        &alice,
        &lists,
        "Flintenlaufgeschoss",
        "9mm Luger",
        "Demo Slug",
    )
    .await;
    let boxes = buy(&app, &alice, &slugs, 1, 3, Some(100), "2026-01-01").await;
    let shot =
        |date: &str| json!({ "date": date, "lines": [{ "ammo_type_id": slugs, "shots": 1 }] });
    let first = save(&app, &alice, shot("2026-02-01")).await;
    let second = save(&app, &alice, shot("2026-02-02")).await;
    let third = save(&app, &alice, shot("2026-02-03")).await;
    let costs = |s: &Value| s["cost_rappen"].as_i64().unwrap();
    // Rounds 1, 2 and 3 of the box: 33 + 34 + 33 = the box's 100.
    assert_eq!([costs(&first), costs(&second), costs(&third)], [33, 34, 33]);
    assert_eq!(takes(&third["lines"][0]), [take(&boxes[0], 1)]);
    // Without the first session the second is round 1 now: a Rappen less.
    sessions(
        &app,
        &alice,
        Method::DELETE,
        &format!("/{}", id(&first)),
        Value::Null,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    let again = sessions(
        &app,
        &alice,
        Method::GET,
        &format!("/{}", id(&second)),
        Value::Null,
    )
    .await;
    assert_eq!(costs(&again.json), 33);
    assert_sessions(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_double_submit_saves_one_session(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let nine = product(
        &app,
        &alice,
        &lists,
        "Pistolenpatrone",
        "9mm Luger",
        "Demo FMJ",
    )
    .await;
    let boxes = buy(&app, &alice, &nine, 1, 50, None, "2026-01-01").await;
    let client_id = Uuid::now_v7();
    let body = json!({ "client_id": client_id, "lines": [{ "ammo_type_id": nine, "shots": 7 }] });
    let calls = (0..8)
        .map(|_| {
            request(Method::POST, "/api/v1/range-sessions")
                .token(&alice.token)
                .json(&body)
        })
        .collect();
    let replies = burst(&app, calls).await;
    assert_eq!(count(&replies, StatusCode::CREATED), 1);
    assert_eq!(count(&replies, StatusCode::OK), 7);
    let first = id(&replies[0].json);
    assert!(replies.iter().all(|r| id(&r.json) == first));
    assert!(
        replies
            .iter()
            .all(|r| r.json["client_id"] == client_id.to_string())
    );
    assert_eq!(remaining(&app, &alice, &boxes[0]).await, 43);
    let all = sessions(&app, &alice, Method::GET, "", Value::Null).await;
    assert_eq!(all.json.as_array().unwrap().len(), 1);
    // The same ID in another inventory is another draft.
    let his = Lists::of(&app, &bob).await;
    let his_product = product(&app, &bob, &his, "Pistolenpatrone", "9mm Luger", "Demo FMJ").await;
    let reply = sessions(
        &app,
        &bob,
        Method::POST,
        "",
        json!({ "client_id": client_id, "lines": [{ "ammo_type_id": his_product, "shots": 1 }] }),
    )
    .await;
    reply.assert(StatusCode::CREATED);
    assert_ne!(id(&reply.json), first);
    assert_sessions(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_trash_gives_the_rounds_back_and_restore_books_them_again(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let nine = product(
        &app,
        &alice,
        &lists,
        "Pistolenpatrone",
        "9mm Luger",
        "Demo FMJ",
    )
    .await;
    let boxes = buy(&app, &alice, &nine, 2, 50, None, "2026-01-01").await;
    let own = weapon(&app, &alice, &lists, "own").await;
    let session = save(
        &app,
        &alice,
        json!({ "lines": [
            { "item_id": own, "ammo_type_id": nine, "shots": 30 },
            { "ammo_type_id": nine, "shots": 50, "boxes": [{ "box_id": boxes[1], "rounds": 50 }] },
        ] }),
    )
    .await;
    let path = format!("/{}", id(&session));
    // A box a session took from stays out of the trash.
    let reply = api(
        &app,
        &alice,
        Method::DELETE,
        &format!("/ammo/boxes/{}", boxes[0]),
        Value::Null,
    )
    .await;
    reply.assert(StatusCode::CONFLICT);
    assert_eq!(reply.code(), "used_in_sessions");
    sessions(&app, &alice, Method::DELETE, &path, Value::Null)
        .await
        .assert(StatusCode::NO_CONTENT);
    assert_eq!(remaining(&app, &alice, &boxes[0]).await, 50);
    assert_eq!(remaining(&app, &alice, &boxes[1]).await, 50);
    sessions(&app, &alice, Method::GET, &path, Value::Null)
        .await
        .assert(StatusCode::NOT_FOUND);
    sessions(&app, &alice, Method::DELETE, &path, Value::Null)
        .await
        .assert(StatusCode::NOT_FOUND);
    let trash = sessions(&app, &alice, Method::GET, "/trash", Value::Null).await;
    assert_eq!(trash.json[0]["id"], id(&session).as_str());
    assert!(trash.json[0]["deleted_at"].is_string());
    assert_eq!(
        sessions(&app, &alice, Method::GET, "", Value::Null)
            .await
            .json,
        json!([])
    );
    assert_sessions(&pool).await;
    // An item named by a session in the trash is not deleted for good.
    api(
        &app,
        &alice,
        Method::DELETE,
        &format!("/items/{own}"),
        Value::Null,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    let reply = request(Method::DELETE, &format!("/api/v1/trash/items/{own}"))
        .token(&alice.token)
        .send(&app)
        .await;
    reply.assert(StatusCode::CONFLICT);
    assert_eq!(reply.code(), "used_in_sessions");
    // Restored, it books again: the chosen box as chosen, the other line oldest first.
    let restored = sessions(
        &app,
        &alice,
        Method::POST,
        &format!("{path}/restore"),
        Value::Null,
    )
    .await;
    restored.assert(StatusCode::OK);
    assert_eq!(takes(&restored.json["lines"][0]), [take(&boxes[0], 30)]);
    assert_eq!(takes(&restored.json["lines"][1]), [take(&boxes[1], 50)]);
    assert_eq!(restored.json["lines"][0]["item_id"], own.as_str());
    assert_eq!(restored.json["deleted_at"], Value::Null);
    assert_sessions(&pool).await;
    // In the trash again while other sessions take the stock: restored, what is gone is
    // unallocated, never refused.
    sessions(&app, &alice, Method::DELETE, &path, Value::Null)
        .await
        .assert(StatusCode::NO_CONTENT);
    save(
        &app,
        &alice,
        json!({ "lines": [{ "ammo_type_id": nine, "shots": 85 }] }),
    )
    .await;
    let restored = sessions(
        &app,
        &alice,
        Method::POST,
        &format!("{path}/restore"),
        Value::Null,
    )
    .await;
    restored.assert(StatusCode::OK);
    // The chosen line first: what is left of its box; nothing for the other one.
    let lines = &restored.json["lines"];
    assert_eq!(takes(&lines[0]), Vec::<(String, i64)>::new());
    assert_eq!(lines[0]["unallocated"], 30);
    assert_eq!(takes(&lines[1]), [take(&boxes[1], 15)]);
    assert_eq!(lines[1]["unallocated"], 35);
    assert_eq!(restored.json["unallocated"], 65);
    sessions(
        &app,
        &alice,
        Method::POST,
        &format!("{path}/restore"),
        Value::Null,
    )
    .await
    .assert(StatusCode::NOT_FOUND);
    assert_sessions(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_session_is_checked_before_anything_is_booked(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let nine = product(
        &app,
        &alice,
        &lists,
        "Pistolenpatrone",
        "9mm Luger",
        "Demo FMJ",
    )
    .await;
    let own = weapon(&app, &alice, &lists, "own").await;
    let calibre = lists.id("calibres", "9mm Luger");
    let place = list_entry(&app, &alice, "places", json!({ "name": "Demo Stand" })).await;
    let other_place = list_entry(&app, &alice, "places", json!({ "name": "Demo Halle" })).await;
    let facility = list_entry(
        &app,
        &alice,
        "facilities",
        json!({ "place_id": place, "name": "Demo 25 m" }),
    )
    .await;
    for (body, errors) in [
        (json!({ "lines": [] }), vec!["lines:required"]),
        (
            json!({ "lines": [{ "shots": 1 }] }),
            vec!["lines[0].ammo_type_id:required"],
        ),
        (
            json!({ "lines": [{ "ammo_type_id": nine, "foreign_ammo": "Demo", "shots": 1 }] }),
            vec!["lines[0].foreign_ammo:invalid"],
        ),
        (
            json!({ "lines": [{ "item_id": own, "foreign_weapon": "Demo", "ammo_type_id": nine, "shots": 1 }] }),
            vec!["lines[0].foreign_weapon:invalid"],
        ),
        (
            json!({ "lines": [{ "ammo_type_id": nine, "foreign_calibre_id": calibre, "shots": 1 }] }),
            vec!["lines[0].foreign_calibre_id:invalid"],
        ),
        (
            json!({ "lines": [{ "ammo_type_id": nine, "shots": -1, "consumed": 1_000_001 }] }),
            vec!["lines[0].shots:invalid", "lines[0].consumed:invalid"],
        ),
        (
            json!({ "lines": [{ "foreign_ammo": "Demo", "shots": 1, "boxes": [] }] }),
            vec!["lines[0].boxes:invalid"],
        ),
        (
            json!({ "note": "x".repeat(2001), "lines": [{ "ammo_type_id": nine, "shots": 1, "note": "Demo\u{200b}" }] }),
            vec!["note:too_long", "lines[0].note:invalid"],
        ),
        (
            json!({ "place_id": other_place, "facility_id": facility, "lines": [{ "ammo_type_id": nine, "shots": 1 }] }),
            vec!["facility_id:invalid"],
        ),
        (
            json!({ "lines": [{ "id": Uuid::now_v7(), "ammo_type_id": nine, "shots": 1 }] }),
            vec!["lines[0].id:invalid"],
        ),
        (
            json!({ "version": 1, "lines": [{ "ammo_type_id": nine, "shots": 1 }] }),
            vec!["version:invalid"],
        ),
    ] {
        let reply = sessions(&app, &alice, Method::POST, "", body.clone()).await;
        assert_eq!(field_errors(&reply), errors, "{body}");
    }
    // The place follows from the facility.
    let session = save(
        &app,
        &alice,
        json!({ "facility_id": facility, "lines": [{ "foreign_ammo": "Demo", "shots": 1 }] }),
    )
    .await;
    assert_eq!(session["place_id"], place.as_str());
    assert_eq!(session["facility_id"], facility.as_str());
    let reply = sessions(
        &app,
        &alice,
        Method::PUT,
        &format!("/{}", id(&session)),
        json!({ "lines": [{ "foreign_ammo": "Demo", "shots": 1 }] }),
    )
    .await;
    assert_eq!(field_errors(&reply), ["version:required"]);
    let none: i64 = sqlx::query_scalar("SELECT count(*) FROM ammo_movements")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(none, 0);
    assert_sessions(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn merges_move_what_sessions_name(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let a = product(
        &app,
        &alice,
        &lists,
        "Pistolenpatrone",
        "9mm Luger",
        "Demo A",
    )
    .await;
    let b = product(
        &app,
        &alice,
        &lists,
        "Pistolenpatrone",
        "9mm Luger",
        "Demo B",
    )
    .await;
    let boxes = buy(&app, &alice, &a, 1, 50, None, "2026-01-01").await;
    let place = list_entry(&app, &alice, "places", json!({ "name": "Demo Stand" })).await;
    let into_place = list_entry(&app, &alice, "places", json!({ "name": "Demo Anlage" })).await;
    let facility = list_entry(
        &app,
        &alice,
        "facilities",
        json!({ "place_id": place, "name": "Demo 50 m" }),
    )
    .await;
    let twin = list_entry(
        &app,
        &alice,
        "facilities",
        json!({ "place_id": into_place, "name": "Demo 50 m" }),
    )
    .await;
    let calibre = list_entry(&app, &alice, "calibres", json!({ "name": "Demo 22 kurz" })).await;
    let into_calibre = lists.id("calibres", ".22 LR");
    let with_facility = save(
        &app,
        &alice,
        json!({ "facility_id": facility, "lines": [
            { "ammo_type_id": a, "shots": 5 },
            { "foreign_ammo": "Demo", "foreign_calibre_id": calibre, "shots": 2 },
        ] }),
    )
    .await;
    let without = save(
        &app,
        &alice,
        json!({ "place_id": place, "lines": [{ "foreign_ammo": "Demo", "shots": 1 }] }),
    )
    .await;
    for (list, from, into) in [
        ("places", &place, &into_place),
        ("calibres", &calibre, &into_calibre),
    ] {
        let path = format!("/lists/entries/{list}/{from}/merge");
        api(
            &app,
            &alice,
            Method::POST,
            &path,
            json!({ "into_id": into }),
        )
        .await
        .assert(StatusCode::NO_CONTENT);
    }
    let merged = api(
        &app,
        &alice,
        Method::POST,
        &format!("/ammo/types/{a}/merge"),
        json!({ "into_id": b }),
    )
    .await;
    merged.assert(StatusCode::OK);
    let path = format!("/{}", id(&with_facility));
    let after = sessions(&app, &alice, Method::GET, &path, Value::Null)
        .await
        .json;
    assert_eq!(after["place_id"], into_place.as_str());
    assert_eq!(after["facility_id"], twin.as_str());
    assert_eq!(after["lines"][0]["ammo_type_id"], b.as_str());
    assert_eq!(takes(&after["lines"][0]), [take(&boxes[0], 5)]);
    assert_eq!(
        after["lines"][1]["foreign_calibre_id"],
        into_calibre.as_str()
    );
    assert!(after["version"].as_i64() > with_facility["version"].as_i64());
    let path = format!("/{}", id(&without));
    let after = sessions(&app, &alice, Method::GET, &path, Value::Null)
        .await
        .json;
    assert_eq!(after["place_id"], into_place.as_str());
    assert!(after["version"].as_i64() > without["version"].as_i64());
    // What a session names is in use.
    let reply = api(
        &app,
        &alice,
        Method::DELETE,
        &format!("/ammo/types/{b}"),
        Value::Null,
    )
    .await;
    reply.assert(StatusCode::CONFLICT);
    assert_eq!(reply.code(), "in_use");
    let reply = api(
        &app,
        &alice,
        Method::DELETE,
        &format!("/lists/entries/places/{into_place}"),
        Value::Null,
    )
    .await;
    reply.assert(StatusCode::CONFLICT);
    assert_eq!(reply.code(), "in_use");
    assert_sessions(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn another_inventory_answers_404_on_every_session_route(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool.clone()).await;
    let hers = Lists::of(&app, &alice).await;
    let his = Lists::of(&app, &bob).await;
    let her_product = product(
        &app,
        &alice,
        &hers,
        "Pistolenpatrone",
        "9mm Luger",
        "Demo A",
    )
    .await;
    let his_product = product(&app, &bob, &his, "Pistolenpatrone", "9mm Luger", "Demo B").await;
    let her_box = buy(&app, &alice, &her_product, 1, 50, None, "2026-01-01").await;
    let his_box = buy(&app, &bob, &his_product, 1, 50, None, "2026-01-01").await;
    let her_weapon = weapon(&app, &alice, &hers, "own").await;
    let her_place = list_entry(&app, &alice, "places", json!({ "name": "Demo Stand" })).await;
    let her_facility = list_entry(
        &app,
        &alice,
        "facilities",
        json!({ "place_id": her_place, "name": "Demo 25 m" }),
    )
    .await;
    let line = json!({ "ammo_type_id": her_product, "shots": 3 });
    let session = save(&app, &alice, json!({ "lines": [line] })).await;
    let trashed = save(&app, &alice, json!({ "lines": [line] })).await;
    sessions(
        &app,
        &alice,
        Method::DELETE,
        &format!("/{}", id(&trashed)),
        Value::Null,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    let before = sessions(
        &app,
        &alice,
        Method::GET,
        &format!("/{}", id(&session)),
        Value::Null,
    )
    .await
    .json;
    let his_line = json!({ "ammo_type_id": his_product, "shots": 1 });
    let body = json!({ "lines": [his_line], "version": 1 });
    for (method, path, body) in [
        (Method::GET, format!("/{}", id(&session)), Value::Null),
        (Method::PUT, format!("/{}", id(&session)), body.clone()),
        (Method::DELETE, format!("/{}", id(&session)), Value::Null),
        (
            Method::POST,
            format!("/{}/restore", id(&trashed)),
            Value::Null,
        ),
    ] {
        let reply = sessions(&app, &bob, method.clone(), &path, body).await;
        reply.assert(StatusCode::NOT_FOUND);
        assert_eq!(reply.code(), "not_found", "{method} {path}");
    }
    // Her IDs in his session.
    for body in [
        json!({ "place_id": her_place, "lines": [his_line] }),
        json!({ "facility_id": her_facility, "lines": [his_line] }),
        json!({ "lines": [{ "item_id": her_weapon, "ammo_type_id": his_product, "shots": 1 }] }),
        json!({ "lines": [{ "ammo_type_id": her_product, "shots": 1 }] }),
        json!({ "lines": [{ "foreign_ammo": "Demo", "foreign_calibre_id": hers.id("calibres", "9mm Luger"), "shots": 1 }] }),
        json!({ "lines": [{ "ammo_type_id": his_product, "shots": 1, "boxes": [{ "box_id": her_box[0], "rounds": 1 }] }] }),
    ] {
        let reply = sessions(&app, &bob, Method::POST, "", body.clone()).await;
        reply.assert(StatusCode::NOT_FOUND);
        assert_eq!(reply.code(), "not_found", "{body}");
    }
    // His lists show nothing of hers; hers is unchanged.
    for path in ["", "/trash"] {
        let reply = sessions(&app, &bob, Method::GET, path, Value::Null).await;
        assert!(reply.json.as_array().unwrap().is_empty(), "{path}");
    }
    let after = sessions(
        &app,
        &alice,
        Method::GET,
        &format!("/{}", id(&session)),
        Value::Null,
    )
    .await
    .json;
    assert_eq!(after, before);
    assert_eq!(remaining(&app, &alice, &her_box[0]).await, 47);
    assert_eq!(remaining(&app, &bob, &his_box[0]).await, 50);
    assert_sessions(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_session_in_the_trash_is_deleted_for_good_only_by_its_owner_with_a_fresh_sign_in(
    pool: PgPool,
) {
    let TwoUsers { app, alice, bob } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let own = weapon(&app, &alice, &lists, "own").await;
    let line = json!({ "item_id": own, "foreign_ammo": "Demo Fremd", "shots": 5 });
    let first = save(&app, &alice, json!({ "lines": [line] })).await;
    let second = save(&app, &alice, json!({ "lines": [line] })).await;
    let live = sessions(&app, &alice, Method::GET, "", Value::Null).await;
    assert_eq!(live.json[0]["item_ids"], json!([own]));
    assert_eq!(live.json[0]["ammo_type_ids"], json!([]));
    let send = async |user: &SignedIn, path: String| {
        request(Method::DELETE, &format!("/api/v1{path}"))
            .token(&user.token)
            .send(&app)
            .await
    };
    let one = format!("/trash/sessions/{}", id(&first));
    // Only what is in the trash.
    send(&alice, one.clone())
        .await
        .assert(StatusCode::NOT_FOUND);
    for session in [&first, &second] {
        send(&alice, format!("/range-sessions/{}", id(session)))
            .await
            .assert(StatusCode::NO_CONTENT);
    }
    send(&alice, format!("/items/{own}"))
        .await
        .assert(StatusCode::NO_CONTENT);
    send(&bob, one.clone()).await.assert(StatusCode::NOT_FOUND);
    let his = send(&bob, "/trash".to_owned()).await;
    assert_eq!(his.json["sessions"], 0);

    sqlx::query("UPDATE sessions SET authenticated_at = now() - interval '11 minutes'")
        .execute(&pool)
        .await
        .unwrap();
    let refused = send(&alice, one.clone()).await;
    refused.assert(StatusCode::FORBIDDEN);
    assert_eq!(refused.code(), "step_up_required");
    sqlx::query("UPDATE sessions SET authenticated_at = now()")
        .execute(&pool)
        .await
        .unwrap();

    send(&alice, one.clone())
        .await
        .assert(StatusCode::NO_CONTENT);
    send(&alice, one).await.assert(StatusCode::NOT_FOUND);
    // Emptying takes the other session first, so the weapon it named can go too.
    let emptied = send(&alice, "/trash".to_owned()).await;
    emptied.assert(StatusCode::OK);
    assert_eq!(
        emptied.json,
        json!({ "items": 1, "boxes": 0, "sessions": 1, "events": 0 })
    );
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM session_lines")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
    let audited: Vec<Value> = sqlx::query_scalar(
        "SELECT details FROM audit_log WHERE action = 'trash_emptied' ORDER BY at, id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        audited,
        [
            json!({ "items": 0, "boxes": 0, "sessions": 1, "events": 0, "all": false }),
            json!({ "items": 1, "boxes": 0, "sessions": 1, "events": 0, "all": true }),
        ]
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn defective_rounds_leave_the_stock_but_are_no_shots(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let nine = product(
        &app,
        &alice,
        &lists,
        "Pistolenpatrone",
        "9mm Luger",
        "Demo FMJ",
    )
    .await;
    let bolts = product(
        &app,
        &alice,
        &lists,
        "Armbrustbolzen",
        "9mm Luger",
        "Demo Bolzen",
    )
    .await;
    let boxes = buy(&app, &alice, &nine, 2, 50, Some(2000), "2026-01-01").await;
    let quiver = buy(&app, &alice, &bolts, 1, 12, Some(6000), "2026-01-01").await;
    let own = weapon(&app, &alice, &lists, "own").await;
    let line = |defective: i32, cause: Value| {
        json!({ "item_id": own, "ammo_type_id": nine, "shots": 48, "defective": defective,
                "defect_cause": cause })
    };
    let session = save(
        &app,
        &alice,
        json!({ "lines": [
            line(2, json!("Demo Zündversager")),
            { "ammo_type_id": bolts, "shots": 12, "defective": 2 },
            { "foreign_ammo": "Demo Fremd", "shots": 5, "defective": 1 },
        ] }),
    )
    .await;
    // Booked and paid like fired rounds, counted apart from the shots.
    let first = &session["lines"][0];
    assert_eq!(
        [&first["shots"], &first["defective"], &first["consumed"]],
        [&json!(48), &json!(2), &json!(50)]
    );
    assert_eq!(first["defect_cause"], "Demo Zündversager");
    assert_eq!(takes(first), [take(&boxes[0], 50)]);
    assert_eq!(first["cost_rappen"], 2000);
    // Broken bolts leave the stock by default; foreign ammunition only records them.
    assert_eq!(session["lines"][1]["consumed"], 2);
    assert_eq!(takes(&session["lines"][1]), [take(&quiver[0], 2)]);
    assert_eq!(session["lines"][2]["consumed"], 6);
    assert!(session["lines"][2]["defect_cause"].is_null());
    assert_eq!(takes(&session["lines"][2]), Vec::<(String, i64)>::new());
    assert_eq!(
        [&session["shots"], &session["defective"]],
        [&json!(65), &json!(5)]
    );
    let listed = sessions(&app, &alice, Method::GET, "", Value::Null).await;
    assert_eq!(listed.json[0]["defective"], 5);
    let usage = api(
        &app,
        &alice,
        Method::GET,
        &format!("/items/{own}/usage"),
        Value::Null,
    )
    .await;
    assert_eq!(usage.json["shots_recorded"], 48);
    assert_sessions(&pool).await;

    // Up: more rounds out of the stock, the next box started.
    let line_id = first["id"].clone();
    let mut more = line(5, Value::Null);
    more["id"] = line_id.clone();
    let reply = edit(&app, &alice, &session, json!({ "lines": [more] })).await;
    reply.assert(StatusCode::OK);
    let session = reply.json;
    assert_eq!(session["lines"][0]["consumed"], 53);
    assert!(session["lines"][0]["defect_cause"].is_null());
    assert_eq!(
        takes(&session["lines"][0]),
        [take(&boxes[0], 50), take(&boxes[1], 3)]
    );
    assert_eq!(remaining(&app, &alice, &quiver[0]).await, 12);
    assert_sessions(&pool).await;
    // Down to none: the rounds go back.
    let mut none = line(0, Value::Null);
    none["id"] = line_id;
    let reply = edit(&app, &alice, &session, json!({ "lines": [none] })).await;
    reply.assert(StatusCode::OK);
    let session = reply.json;
    assert_eq!(session["lines"][0]["consumed"], 48);
    assert_eq!(remaining(&app, &alice, &boxes[1]).await, 50);
    assert_sessions(&pool).await;

    // The trash gives them back, restoring books them again.
    let path = format!("/{}", id(&session));
    let reply = edit(
        &app,
        &alice,
        &session,
        json!({ "lines": [line(3, json!("Demo Hülse"))] }),
    )
    .await;
    reply.assert(StatusCode::OK);
    sessions(&app, &alice, Method::DELETE, &path, Value::Null)
        .await
        .assert(StatusCode::NO_CONTENT);
    assert_eq!(remaining(&app, &alice, &boxes[0]).await, 50);
    assert_sessions(&pool).await;
    let restored = sessions(
        &app,
        &alice,
        Method::POST,
        &format!("{path}/restore"),
        Value::Null,
    )
    .await;
    restored.assert(StatusCode::OK);
    let back = &restored.json["lines"][0];
    assert_eq!(
        [&back["defective"], &back["defect_cause"], &back["consumed"]],
        [&json!(3), &json!("Demo Hülse"), &json!(51)]
    );
    assert_eq!(remaining(&app, &alice, &boxes[0]).await, 0);
    assert_eq!(remaining(&app, &alice, &boxes[1]).await, 49);
    assert_sessions(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn defective_rounds_are_checked(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let nine = product(
        &app,
        &alice,
        &lists,
        "Pistolenpatrone",
        "9mm Luger",
        "Demo FMJ",
    )
    .await;
    let bolts = product(
        &app,
        &alice,
        &lists,
        "Armbrustbolzen",
        "9mm Luger",
        "Demo Bolzen",
    )
    .await;
    for (line, errors) in [
        (
            json!({ "ammo_type_id": nine, "shots": 1, "defect_cause": "Demo" }),
            vec!["lines[0].defective:required"],
        ),
        (
            json!({ "ammo_type_id": nine, "shots": 1, "defective": -1, "defect_cause": "x".repeat(201) }),
            vec![
                "lines[0].defective:invalid",
                "lines[0].defect_cause:too_long",
            ],
        ),
        (
            json!({ "ammo_type_id": nine, "shots": 1_000_000, "defective": 1 }),
            vec!["lines[0].defective:invalid"],
        ),
        (
            json!({ "ammo_type_id": nine, "shots": 10, "defective": 3, "consumed": 2 }),
            vec!["lines[0].defective:too_large"],
        ),
        (
            json!({ "ammo_type_id": bolts, "shots": 10, "defective": 3, "consumed": 2 }),
            vec!["lines[0].defective:too_large"],
        ),
    ] {
        let body = json!({ "lines": [line] });
        let reply = sessions(&app, &alice, Method::POST, "", body.clone()).await;
        assert_eq!(field_errors(&reply), errors, "{body}");
    }
    // A cause of blanks is no cause.
    let session = save(
        &app,
        &alice,
        json!({ "lines": [{ "foreign_ammo": "Demo", "shots": 1, "defect_cause": "  " }] }),
    )
    .await;
    assert!(session["lines"][0]["defect_cause"].is_null());
    assert_sessions(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_product_lists_its_defective_rounds(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let nine = product(
        &app,
        &alice,
        &lists,
        "Pistolenpatrone",
        "9mm Luger",
        "Demo FMJ",
    )
    .await;
    let twin = product(
        &app,
        &alice,
        &lists,
        "Pistolenpatrone",
        "9mm Luger",
        "Demo FMJ 2",
    )
    .await;
    let boxes = buy(&app, &alice, &nine, 3, 50, None, "2026-01-01").await;
    let defects = |product: &str| format!("/ammo/types/{product}/defects");
    let empty = api(&app, &alice, Method::GET, &defects(&nine), Value::Null).await;
    empty.assert(StatusCode::OK);
    assert_eq!(empty.json, json!({ "rounds": 0, "entries": [] }));

    let session = save(
        &app,
        &alice,
        json!({ "date": "2026-03-01", "lines": [
            { "ammo_type_id": nine, "shots": 10, "defective": 2, "defect_cause": "Demo Zündversager" },
            { "ammo_type_id": nine, "shots": 10 },
        ] }),
    )
    .await;
    let trashed = save(
        &app,
        &alice,
        json!({ "date": "2026-03-02", "lines": [{ "ammo_type_id": nine, "shots": 1, "defective": 7 }] }),
    )
    .await;
    sessions(
        &app,
        &alice,
        Method::DELETE,
        &format!("/{}", id(&trashed)),
        Value::Null,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    for (box_id, rounds, date, note) in [
        (&boxes[1], -3, "2026-04-01", json!("Demo Hülse gerissen")),
        (&boxes[1], -1, "2026-02-01", Value::Null),
        (&boxes[2], -4, "2026-05-01", Value::Null),
    ] {
        api(
            &app,
            &alice,
            Method::POST,
            &format!("/ammo/boxes/{box_id}/movements"),
            json!({ "reason": "defective", "rounds": rounds, "date": date, "note": note }),
        )
        .await
        .assert(StatusCode::CREATED);
    }
    // A box in the trash counts no more, like a session in the trash.
    api(
        &app,
        &alice,
        Method::DELETE,
        &format!("/ammo/boxes/{}", boxes[2]),
        Value::Null,
    )
    .await
    .assert(StatusCode::NO_CONTENT);

    // Merged, the product that stays has them.
    api(
        &app,
        &alice,
        Method::POST,
        &format!("/ammo/types/{nine}/merge"),
        json!({ "into_id": twin }),
    )
    .await
    .assert(StatusCode::OK);
    api(&app, &alice, Method::GET, &defects(&nine), Value::Null)
        .await
        .assert(StatusCode::NOT_FOUND);
    let reply = api(&app, &alice, Method::GET, &defects(&twin), Value::Null).await;
    reply.assert(StatusCode::OK);
    assert_eq!(
        reply.json,
        json!({ "rounds": 6, "entries": [
            { "date": "2026-04-01", "rounds": 3, "cause": "Demo Hülse gerissen",
              "session_id": null, "box_id": boxes[1], "box_no": 2 },
            { "date": "2026-03-01", "rounds": 2, "cause": "Demo Zündversager",
              "session_id": id(&session), "box_id": null, "box_no": null },
            { "date": "2026-02-01", "rounds": 1, "cause": null,
              "session_id": null, "box_id": boxes[1], "box_no": 2 },
        ] })
    );
    // Another inventory's product is unknown.
    let reply = request(Method::GET, &format!("/api/v1{}", defects(&twin)))
        .token(&bob.token)
        .send(&app)
        .await;
    reply.assert(StatusCode::NOT_FOUND);
    assert_sessions(&pool).await;
}
