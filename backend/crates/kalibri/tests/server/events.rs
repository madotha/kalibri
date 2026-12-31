//! Events (M3.2): shots of an event book stock once and count for the weapon; the preparation
//! rows follow the weapons used; a final event is read-only and shown from its snapshot, which
//! a later price change does not touch; reopening; "bezahlt"; a participant with lines cannot
//! be removed; prices typed for one event, unallocated rounds and lines nobody carries keep
//! the settlement open; the trash; merges and deleting the inventory; another inventory
//! answering `404`. Every test ends with [`assert_events`], which includes the ledger's and the
//! sessions' invariants.

use axum::{
    Router,
    http::{Method, StatusCode},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    common::{Reply, SignedIn, TwoUsers, request, two_users},
    items::{Lists, field_errors, id, list_entry},
    range_sessions::{assert_sessions, buy, edit, product, remaining, save, sessions, takes},
};

async fn api(app: &Router, user: &SignedIn, method: Method, path: &str, body: Value) -> Reply {
    let mut call = request(method, &format!("/api/v1{path}")).token(&user.token);
    if !body.is_null() {
        call = call.json(&body);
    }
    call.send(app).await
}

async fn create(app: &Router, user: &SignedIn, body: Value) -> Value {
    let reply = api(app, user, Method::POST, "/events", body).await;
    reply.assert(StatusCode::CREATED);
    reply.json
}

async fn get(app: &Router, user: &SignedIn, event: &Value) -> Value {
    let reply = api(
        app,
        user,
        Method::GET,
        &format!("/events/{}", id(event)),
        Value::Null,
    )
    .await;
    reply.assert(StatusCode::OK);
    reply.json
}

/// `PUT` of the event as it is now, with `change` applied to the body.
async fn put(app: &Router, user: &SignedIn, event: &Value, change: Value) -> Reply {
    let current = get(app, user, event).await;
    let mut body = json!({
        "name": current["name"],
        "date": current["date"],
        "place_id": current["place_id"],
        "facility_id": current["facility_id"],
        "prep_include_self": current["prep_include_self"],
        "participants": current["participants"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| if p["is_self"] == true {
                json!({ "id": p["id"], "is_self": true })
            } else {
                json!({ "id": p["id"], "name": p["name"] })
            })
            .collect::<Vec<_>>(),
        "cost_lines": current["cost_lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| json!({
                "id": c["id"], "section": c["section"], "description": c["description"],
                "quantity_milli": c["quantity_milli"], "unit_price_rappen": c["unit_price_rappen"],
                "split": c["split"], "included": c["included"], "amounts": c["amounts"],
            }))
            .collect::<Vec<_>>(),
        "box_prices": current["box_prices"],
        "version": current["version"],
    });
    for (key, value) in change.as_object().unwrap() {
        body[key] = value.clone();
    }
    api(
        app,
        user,
        Method::PUT,
        &format!("/events/{}", id(event)),
        body,
    )
    .await
}

async fn action(app: &Router, user: &SignedIn, event: &Value, what: &str) -> Reply {
    let current = get(app, user, event).await;
    api(
        app,
        user,
        Method::POST,
        &format!("/events/{}/{what}", id(event)),
        json!({ "version": current["version"] }),
    )
    .await
}

/// The ID of a participant of the event by name, `"Ich"` for the user.
fn participant(event: &Value, name: &str) -> String {
    event["participants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| {
            if name == "Ich" {
                p["is_self"] == true
            } else {
                p["name"] == name
            }
        })
        .map_or_else(|| panic!("no participant {name}"), id)
}

async fn weapon(
    app: &Router,
    user: &SignedIn,
    lists: &Lists,
    model: &str,
    rate: Option<i64>,
) -> String {
    let reply = api(
        app,
        user,
        Method::POST,
        "/items",
        json!({ "category_id": lists.firearm(), "model": model, "prep_rate_rappen": rate }),
    )
    .await;
    reply.assert(StatusCode::CREATED);
    id(&reply.json)
}

async fn round_count(app: &Router, user: &SignedIn, item: &str) -> i64 {
    let reply = api(
        app,
        user,
        Method::GET,
        &format!("/items/{item}"),
        Value::Null,
    )
    .await;
    reply.assert(StatusCode::OK);
    reply.json["round_count"].as_i64().unwrap()
}

/// (item, rate) of the event's preparation rows.
fn prep(event: &Value) -> Vec<(String, i64)> {
    event["prep_rates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["item_id"].as_str().unwrap().to_owned(),
                r["rate_rappen"].as_i64().unwrap(),
            )
        })
        .collect()
}

fn shares(line: &Value) -> Vec<i64> {
    line["shares"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_i64().unwrap())
        .collect()
}

/// On top of [`assert_sessions`]: a line of an event's session names a participant of that
/// event and a line of another session none; a draft event has exactly one preparation row per
/// weapon with shots in its live sessions; a final event has its snapshot.
async fn assert_events(pool: &PgPool) {
    assert_sessions(pool).await;
    let stray: Vec<Uuid> = sqlx::query_scalar(
        "SELECT l.id FROM session_lines l JOIN range_sessions s ON s.id = l.session_id
         LEFT JOIN event_participants p ON p.id = l.participant_id
         WHERE CASE WHEN s.event_id IS NULL THEN l.participant_id IS NOT NULL
                    ELSE p.event_id IS DISTINCT FROM s.event_id END",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    assert!(
        stray.is_empty(),
        "lines with a participant of another event: {stray:?}"
    );
    let off: Vec<Uuid> = sqlx::query_scalar(
        "WITH used AS (
             SELECT DISTINCT s.event_id, l.item_id FROM session_lines l
             JOIN range_sessions s ON s.id = l.session_id
             WHERE s.event_id IS NOT NULL AND s.deleted_at IS NULL AND l.item_id IS NOT NULL
               AND l.shots > 0)
         SELECT e.id FROM events e
         WHERE e.status = 'draft' AND (
             EXISTS (SELECT 1 FROM used u WHERE u.event_id = e.id AND NOT EXISTS
                     (SELECT 1 FROM event_prep_rates r
                      WHERE r.event_id = e.id AND r.item_id = u.item_id))
             OR EXISTS (SELECT 1 FROM event_prep_rates r WHERE r.event_id = e.id AND NOT EXISTS
                     (SELECT 1 FROM used u WHERE u.event_id = e.id AND u.item_id = r.item_id)))",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    assert!(
        off.is_empty(),
        "preparation rows off the weapons used: {off:?}"
    );
    let users: Vec<Uuid> = sqlx::query_scalar(
        "SELECT e.id FROM events e
         WHERE (SELECT count(*) FROM event_participants p WHERE p.event_id = e.id AND p.is_self)
               <> 1",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    assert!(
        users.is_empty(),
        "events without exactly one user: {users:?}"
    );
}

/// A product with boxes of 50 at the price (Rappen) and a weapon of the inventory.
struct Stock {
    product: String,
    boxes: Vec<String>,
}

async fn stock(app: &Router, user: &SignedIn, lists: &Lists, n: i32, price: Option<i64>) -> Stock {
    let product = product(app, user, lists, "Pistolenpatrone", "9mm Luger", "Demo FMJ").await;
    let boxes = buy(app, user, &product, n, 50, price, "2026-01-01").await;
    Stock { product, boxes }
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn shots_of_an_event_book_stock_once_and_count_for_the_weapon(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let Stock { product, boxes } = stock(&app, &alice, &lists, 1, Some(2500)).await;
    let gun = weapon(&app, &alice, &lists, "Demo P", Some(1500)).await;
    let event = create(
        &app,
        &alice,
        json!({ "name": "Demo Anlass", "date": "2026-09-12",
                "participants": [{ "name": "Alex" }, { "name": "Bea" }],
                "cost_lines": [{ "section": "service", "description": "Standmiete",
                                 "quantity_milli": 1500, "unit_price_rappen": 12000,
                                 "split": "equal", "included": [true, true, false] }] }),
    )
    .await;
    assert_eq!(event["status"], "draft");
    // The user is put first, without a name.
    assert_eq!(event["participants"][0]["is_self"], true);
    assert_eq!(event["participants"][0]["name"], Value::Null);
    let (alex, bea) = (participant(&event, "Alex"), participant(&event, "Bea"));
    let session = save(
        &app,
        &alice,
        json!({ "event_id": id(&event), "date": "2026-09-12", "lines": [
            { "item_id": gun, "ammo_type_id": product, "shots": 10 },
            { "item_id": gun, "ammo_type_id": product, "shots": 20, "participant_id": alex },
            { "foreign_weapon": "Demo Fremd", "ammo_type_id": product, "shots": 4,
              "defective": 1, "participant_id": bea },
        ] }),
    )
    .await;
    assert_eq!(session["event_id"], id(&event));
    assert_eq!(
        session["lines"][0]["participant_id"],
        participant(&event, "Ich")
    );
    // Booked once: 35 rounds out of the box; the weapon counts the shots of its lines.
    assert_eq!(remaining(&app, &alice, &boxes[0]).await, 15);
    assert_eq!(round_count(&app, &alice, &gun).await, 30);
    let event = get(&app, &alice, &event).await;
    assert_eq!(event["sessions"][0]["id"], id(&session));
    let settlement = &event["settlement"];
    assert_eq!(settlement["shots"], json!([10, 20, 4]));
    let ammo = &settlement["boxes"][0];
    assert_eq!(ammo["box_id"], boxes[0].as_str());
    assert_eq!(ammo["rounds"], json!([10, 20, 5]));
    assert_eq!(
        (
            ammo["rounds_initial"].as_i64(),
            ammo["rounds_used"].as_i64(),
            ammo["rounds_remaining"].as_i64()
        ),
        (Some(50), Some(35), Some(15))
    );
    // 35 of 50 rounds of 25.00 cost 17.50, split by the rounds each took.
    assert_eq!(ammo["line"]["total_rappen"], 1750);
    assert_eq!(shares(&ammo["line"]), [500, 1000, 250]);
    // The weapon used has its default amount, split by shots (defective rounds are none).
    assert_eq!(prep(&event), [(gun.clone(), 1500)]);
    assert_eq!(settlement["preparation"]["total_rappen"], 1500);
    assert_eq!(shares(&settlement["preparation"]).iter().sum::<i64>(), 1500);
    // 1.5 h at 120.00, equal among the user and Alex.
    assert_eq!(
        shares(&settlement["cost_lines"][0]["line"]),
        [9000, 9000, 0]
    );
    assert_eq!(settlement["checksum"], 0);
    assert_eq!(settlement["complete"], true);
    assert_eq!(settlement["total"]["total_rappen"], 1750 + 1500 + 18000);
    assert_eq!(event["settlement_error"], Value::Null);
    // A session of an event is in the session list like any other.
    let listed = sessions(&app, &alice, Method::GET, "", Value::Null).await;
    assert_eq!(listed.json[0]["event_id"], id(&event));
    // Editing a line keeps its participant when the form leaves it out; another one moves it.
    let mut lines = session["lines"].clone();
    for line in lines.as_array_mut().unwrap() {
        let keep = json!({ "id": line["id"], "item_id": line["item_id"],
            "foreign_weapon": line["foreign_weapon"], "ammo_type_id": line["ammo_type_id"],
            "shots": line["shots"], "defective": line["defective"] });
        *line = keep;
    }
    lines[0]["participant_id"] = json!(bea);
    let edited = edit(&app, &alice, &session, json!({ "lines": lines })).await;
    edited.assert(StatusCode::OK);
    assert_eq!(edited.json["lines"][0]["participant_id"], bea.as_str());
    assert_eq!(edited.json["lines"][1]["participant_id"], alex.as_str());
    assert_eq!(takes(&edited.json["lines"][0]), takes(&session["lines"][0]));
    let after = get(&app, &alice, &event).await;
    assert_eq!(after["settlement"]["shots"], json!([0, 20, 14]));
    assert!(after["version"].as_i64() > event["version"].as_i64());
    assert_events(&pool).await;
    // An edit stays in its event.
    let other = create(&app, &alice, json!({ "name": "Demo Zwei" })).await;
    let moved = edit(
        &app,
        &alice,
        &edited.json,
        json!({ "event_id": id(&other), "lines": [{ "ammo_type_id": product, "shots": 1 }] }),
    )
    .await;
    assert_eq!(field_errors(&moved), ["event_id:invalid"]);
    // A participant of another event, or one in a session without an event.
    for body in [
        json!({ "event_id": id(&other), "lines": [{ "ammo_type_id": product, "shots": 1, "participant_id": alex }] }),
        json!({ "lines": [{ "ammo_type_id": product, "shots": 1, "participant_id": alex }] }),
    ] {
        let reply = sessions(&app, &alice, Method::POST, "", body).await;
        assert_eq!(field_errors(&reply), ["lines[0].participant_id:invalid"]);
    }
    assert_events(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_weapon_added_to_or_removed_from_the_event_adds_or_removes_its_amount(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let Stock { product, .. } = stock(&app, &alice, &lists, 2, Some(2500)).await;
    let a = weapon(&app, &alice, &lists, "Demo A", Some(1500)).await;
    let b = weapon(&app, &alice, &lists, "Demo B", None).await;
    let event = create(&app, &alice, json!({ "name": "Demo Anlass" })).await;
    assert_eq!(event["settlement"]["preparation"], Value::Null);
    let session = save(
        &app,
        &alice,
        json!({ "event_id": id(&event), "lines": [
            { "item_id": a, "ammo_type_id": product, "shots": 10 },
            // No shots: the weapon is not used for the preparation.
            { "item_id": b, "ammo_type_id": product, "shots": 0 },
        ] }),
    )
    .await;
    let event = get(&app, &alice, &event).await;
    assert_eq!(prep(&event), [(a.clone(), 1500)]);
    // The amount is changed for this event only.
    put(
        &app,
        &alice,
        &event,
        json!({ "prep_rates": [{ "item_id": a, "rate_rappen": 2000 }] }),
    )
    .await
    .assert(StatusCode::OK);
    let reply = put(
        &app,
        &alice,
        &event,
        json!({ "prep_rates": [{ "item_id": b, "rate_rappen": 100 }] }),
    )
    .await;
    assert_eq!(field_errors(&reply), ["prep_rates[0].item_id:invalid"]);
    // B joins with its default (none: 0); A keeps the amount typed for the event.
    let line_a = json!({ "id": session["lines"][0]["id"], "item_id": a, "ammo_type_id": product, "shots": 10 });
    let line_b = json!({ "item_id": b, "ammo_type_id": product, "shots": 5 });
    let edited = edit(&app, &alice, &session, json!({ "lines": [line_a, line_b] })).await;
    edited.assert(StatusCode::OK);
    let event = get(&app, &alice, &event).await;
    assert_eq!(prep(&event), [(a.clone(), 2000), (b.clone(), 0)]);
    assert_eq!(event["settlement"]["preparation"]["total_rappen"], 2000);
    // A leaves the event: its row goes.
    let line_b = json!({ "id": edited.json["lines"][1]["id"], "item_id": b, "ammo_type_id": product, "shots": 5 });
    let edited = edit(&app, &alice, &edited.json, json!({ "lines": [line_b] })).await;
    edited.assert(StatusCode::OK);
    let event = get(&app, &alice, &event).await;
    assert_eq!(prep(&event), [(b.clone(), 0)]);
    assert_events(&pool).await;
    // The trash takes the rows away, a restore brings the defaults back.
    let path = format!("/{}", id(&edited.json));
    sessions(&app, &alice, Method::DELETE, &path, Value::Null)
        .await
        .assert(StatusCode::NO_CONTENT);
    assert_eq!(prep(&get(&app, &alice, &event).await), []);
    assert_events(&pool).await;
    sessions(
        &app,
        &alice,
        Method::POST,
        &format!("{path}/restore"),
        Value::Null,
    )
    .await
    .assert(StatusCode::OK);
    assert_eq!(prep(&get(&app, &alice, &event).await), [(b, 0)]);
    assert_events(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_final_event_is_read_only_and_shown_from_the_snapshot(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let Stock { product, boxes } = stock(&app, &alice, &lists, 1, Some(2500)).await;
    let gun = weapon(&app, &alice, &lists, "Demo P", Some(1500)).await;
    let event = create(
        &app,
        &alice,
        json!({ "name": "Demo Anlass", "participants": [{ "name": "Alex" }] }),
    )
    .await;
    let alex = participant(&event, "Alex");
    let session = save(
        &app,
        &alice,
        json!({ "event_id": id(&event), "lines": [
            { "item_id": gun, "ammo_type_id": product, "shots": 10 },
            { "item_id": gun, "ammo_type_id": product, "shots": 10, "participant_id": alex },
        ] }),
    )
    .await;
    let draft = get(&app, &alice, &event).await;
    // A settlement read before a write of a session is stale.
    let stale = draft["version"].clone();
    let line = json!({ "id": session["lines"][0]["id"], "item_id": gun, "ammo_type_id": product, "shots": 10 });
    let line2 = json!({ "id": session["lines"][1]["id"], "item_id": gun, "ammo_type_id": product, "shots": 10, "note": "Demo" });
    let session = edit(&app, &alice, &session, json!({ "lines": [line, line2] }))
        .await
        .json;
    let reply = api(
        &app,
        &alice,
        Method::POST,
        &format!("/events/{}/finalise", id(&event)),
        json!({ "version": stale }),
    )
    .await;
    reply.assert(StatusCode::CONFLICT);
    assert_eq!(reply.code(), "version_conflict");
    let draft = get(&app, &alice, &event).await;
    let reply = action(&app, &alice, &event, "finalise").await;
    reply.assert(StatusCode::OK);
    let final_event = reply.json;
    assert_eq!(final_event["status"], "final");
    assert!(final_event["finalised_at"].is_string());
    assert_eq!(final_event["settlement"], draft["settlement"]);
    assert_eq!(
        final_event["settlement"]["boxes"][0]["line"]["total_rappen"],
        1000
    );
    // Read-only: the event and its sessions.
    let reply = put(&app, &alice, &event, json!({ "name": "Demo Neu" })).await;
    reply.assert(StatusCode::CONFLICT);
    assert_eq!(reply.code(), "event_final");
    let reply = edit(
        &app,
        &alice,
        &session,
        json!({ "lines": [{ "ammo_type_id": product, "shots": 1 }] }),
    )
    .await;
    assert_eq!(reply.code(), "event_final");
    let path = format!("/{}", id(&session));
    let reply = sessions(&app, &alice, Method::DELETE, &path, Value::Null).await;
    assert_eq!(reply.code(), "event_final");
    let reply = sessions(
        &app,
        &alice,
        Method::POST,
        "",
        json!({ "event_id": id(&event), "lines": [{ "ammo_type_id": product, "shots": 1 }] }),
    )
    .await;
    reply.assert(StatusCode::CONFLICT);
    assert_eq!(reply.code(), "event_final");
    for (method, what) in [(Method::DELETE, ""), (Method::POST, "/finalise")] {
        let reply = api(
            &app,
            &alice,
            method,
            &format!("/events/{}{what}", id(&event)),
            json!({ "version": final_event["version"] }),
        )
        .await;
        assert_eq!(reply.code(), "event_final", "{what}");
    }
    // A later price correction of the box does not change it.
    let current = api(
        &app,
        &alice,
        Method::GET,
        &format!("/ammo/boxes/{}", boxes[0]),
        Value::Null,
    )
    .await
    .json;
    let b = &current["box"];
    api(
        &app,
        &alice,
        Method::PUT,
        &format!("/ammo/boxes/{}", boxes[0]),
        json!({ "box_no": b["box_no"], "rounds_initial": b["rounds_initial"], "price_rappen": 5000, "version": b["version"] }),
    )
    .await
    .assert(StatusCode::OK);
    let shown = get(&app, &alice, &event).await;
    assert_eq!(shown["settlement"], draft["settlement"]);
    // "bezahlt" on the final event; the user has nothing to tick.
    let listed = api(&app, &alice, Method::GET, "/events", Value::Null)
        .await
        .json;
    assert_eq!(
        (listed[0]["payers"].as_i64(), listed[0]["unpaid"].as_i64()),
        (Some(1), Some(1))
    );
    let paid = api(
        &app,
        &alice,
        Method::PUT,
        &format!("/events/{}/participants/{alex}/paid", id(&event)),
        json!({ "paid": true, "paid_on": "2026-09-20", "version": shown["version"] }),
    )
    .await;
    paid.assert(StatusCode::OK);
    assert_eq!(paid.json["participants"][1]["paid_on"], "2026-09-20");
    let reply = api(
        &app,
        &alice,
        Method::PUT,
        &format!(
            "/events/{}/participants/{}/paid",
            id(&event),
            participant(&event, "Ich")
        ),
        json!({ "paid": true, "version": paid.json["version"] }),
    )
    .await;
    assert_eq!(field_errors(&reply), ["participant_id:invalid"]);
    let listed = api(&app, &alice, Method::GET, "/events", Value::Null)
        .await
        .json;
    assert_eq!(listed[0]["unpaid"], 0);
    assert_events(&pool).await;
    // Reopening discards the snapshot: the new price counts, "bezahlt" stays.
    let reply = action(&app, &alice, &event, "reopen").await;
    reply.assert(StatusCode::OK);
    assert_eq!(reply.json["status"], "draft");
    assert_eq!(reply.json["finalised_at"], Value::Null);
    assert_eq!(
        reply.json["settlement"]["boxes"][0]["line"]["total_rappen"],
        2000
    );
    assert_eq!(reply.json["participants"][1]["paid_on"], "2026-09-20");
    let again = action(&app, &alice, &event, "reopen").await;
    assert_eq!(again.code(), "event_draft");
    let snapshots: i64 =
        sqlx::query_scalar("SELECT count(*) FROM events WHERE snapshot IS NOT NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(snapshots, 0);
    // The session is editable again.
    let line = json!({ "id": session["lines"][0]["id"], "item_id": gun, "ammo_type_id": product, "shots": 12 });
    edit(&app, &alice, &session, json!({ "lines": [line] }))
        .await
        .assert(StatusCode::OK);
    assert_eq!(remaining(&app, &alice, &boxes[0]).await, 38);
    assert_events(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn removing_a_participant_with_lines_is_refused(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let Stock { product, .. } = stock(&app, &alice, &lists, 1, Some(2500)).await;
    let event = create(
        &app,
        &alice,
        json!({ "name": "Demo Anlass", "participants": [{ "name": "Alex" }, { "name": "Bea" }, { "name": "Cem" }] }),
    )
    .await;
    let (alex, bea) = (participant(&event, "Alex"), participant(&event, "Bea"));
    let session = save(
        &app,
        &alice,
        json!({ "event_id": id(&event), "lines": [
            { "ammo_type_id": product, "shots": 5, "participant_id": alex },
        ] }),
    )
    .await;
    let me = json!({ "is_self": true });
    let reply = put(
        &app,
        &alice,
        &event,
        json!({ "participants": [me, { "id": bea, "name": "Bea" }] }),
    )
    .await;
    reply.assert(StatusCode::CONFLICT);
    assert_eq!(reply.code(), "participant_in_use");
    // Without lines a participant goes; names are swapped in one save; the user can move.
    let reply = put(
        &app,
        &alice,
        &event,
        json!({ "participants": [{ "id": bea, "name": "Alex" }, { "id": alex, "name": "Bea" }, me] }),
    )
    .await;
    reply.assert(StatusCode::OK);
    let names: Vec<Value> = reply.json["participants"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].clone())
        .collect();
    assert_eq!(names, [json!("Alex"), json!("Bea"), Value::Null]);
    assert_eq!(reply.json["participants"][1]["lines"], 1);
    // The lines are reassigned first (to the user), then the participant can go.
    let line = json!({ "id": session["lines"][0]["id"], "ammo_type_id": product, "shots": 5,
                       "participant_id": participant(&reply.json, "Ich") });
    let session = edit(&app, &alice, &session, json!({ "lines": [line] })).await;
    session.assert(StatusCode::OK);
    assert_events(&pool).await;
    let reply = put(&app, &alice, &event, json!({ "participants": [me] })).await;
    reply.assert(StatusCode::OK);
    assert_eq!(reply.json["participants"].as_array().unwrap().len(), 1);
    // Lines of a session in the trash keep their participant too.
    let other = create(
        &app,
        &alice,
        json!({ "name": "Demo Zwei", "participants": [{ "name": "Dan" }] }),
    )
    .await;
    let dan = participant(&other, "Dan");
    let trashed = save(&app, &alice, json!({ "event_id": id(&other), "lines": [{ "ammo_type_id": product, "shots": 1, "participant_id": dan }] })).await;
    sessions(
        &app,
        &alice,
        Method::DELETE,
        &format!("/{}", id(&trashed)),
        Value::Null,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    let reply = put(&app, &alice, &other, json!({ "participants": [] })).await;
    assert_eq!(reply.code(), "participant_in_use");
    // The checks of the names.
    for (participants, errors) in [
        (
            json!([{ "name": "Alex" }, { "name": "ALEX" }]),
            vec!["participants[1].name:taken"],
        ),
        (
            json!([{ "name": " " }]),
            vec!["participants[0].name:required"],
        ),
        (
            json!([{ "name": "--" }]),
            vec!["participants[0].name:invalid"],
        ),
        (
            json!([{ "is_self": true, "name": "Ich" }]),
            vec!["participants[0].name:invalid"],
        ),
        (
            json!([{ "is_self": true }, { "is_self": true }]),
            vec!["participants[1].is_self:invalid"],
        ),
    ] {
        let reply = api(
            &app,
            &alice,
            Method::POST,
            "/events",
            json!({ "name": "Demo", "participants": participants }),
        )
        .await;
        assert_eq!(field_errors(&reply), errors, "{participants}");
    }
    // Names of earlier events complete the form, each once, the user never.
    let names = api(
        &app,
        &alice,
        Method::GET,
        "/events/participant-names",
        Value::Null,
    )
    .await;
    names.assert(StatusCode::OK);
    let mut names: Vec<String> = serde_json::from_value(names.json).unwrap();
    names.sort();
    assert_eq!(names, ["Dan"]);
    assert_events(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_price_for_the_event_and_open_points_keep_the_settlement_open(pool: PgPool) {
    let TwoUsers { app, alice, .. } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let Stock { product, boxes } = stock(&app, &alice, &lists, 1, None).await;
    let event = create(
        &app,
        &alice,
        json!({ "name": "Demo Anlass", "participants": [{ "name": "Alex" }] }),
    )
    .await;
    let alex = participant(&event, "Alex");
    let session = save(
        &app,
        &alice,
        json!({ "event_id": id(&event), "lines": [
            { "ammo_type_id": product, "shots": 20 },
            { "foreign_ammo": "Demo Fremd", "shots": 10, "foreign_price_rappen": 700, "participant_id": alex },
        ] }),
    )
    .await;
    let event = get(&app, &alice, &event).await;
    let settlement = &event["settlement"];
    // A box without price costs 0 and is flagged; accepting 0 is allowed.
    assert_eq!(settlement["boxes"][0]["without_price"], true);
    assert_eq!(settlement["boxes"][0]["line"]["total_rappen"], 0);
    assert_eq!(settlement["foreign"][0]["foreign_ammo"], "Demo Fremd");
    assert_eq!(shares(&settlement["foreign"][0]["line"]), [0, 700]);
    assert_eq!(settlement["complete"], true);
    // A price typed for this event; the box keeps none.
    let reply = put(
        &app,
        &alice,
        &event,
        json!({ "box_prices": [{ "box_id": boxes[0], "price_rappen": 3000 }] }),
    )
    .await;
    reply.assert(StatusCode::OK);
    let ammo = &reply.json["settlement"]["boxes"][0];
    assert_eq!(
        (
            ammo["price_rappen"].as_i64(),
            ammo["price_typed"].as_bool(),
            ammo["without_price"].as_bool()
        ),
        (Some(3000), Some(true), Some(false))
    );
    assert_eq!(ammo["line"]["total_rappen"], 1200);
    let b = api(
        &app,
        &alice,
        Method::GET,
        &format!("/ammo/boxes/{}", boxes[0]),
        Value::Null,
    )
    .await
    .json;
    assert_eq!(b["box"]["price_rappen"], Value::Null);
    // A line nobody carries: an equal split with nobody ticked.
    let reply = put(&app, &alice, &event, json!({ "cost_lines": [{ "section": "other", "description": "Demo", "quantity_milli": 1000, "unit_price_rappen": 500, "split": "equal", "included": [false, false] }] })).await;
    reply.assert(StatusCode::OK);
    let settlement = &reply.json["settlement"];
    assert_eq!(settlement["cost_lines"][0]["line"]["error"], "no_weight");
    assert_eq!(settlement["complete"], false);
    assert_eq!(settlement["checksum"], -500);
    let refused = action(&app, &alice, &event, "finalise").await;
    refused.assert(StatusCode::CONFLICT);
    assert_eq!(refused.code(), "settlement_incomplete");
    // Typed amounts instead; then rounds no box gives keep it open.
    put(&app, &alice, &event, json!({ "cost_lines": [{ "section": "other", "description": "Demo", "split": "direct", "amounts": [200, 300] }] }))
        .await
        .assert(StatusCode::OK);
    let lines = json!([
        { "id": session["lines"][0]["id"], "ammo_type_id": product, "shots": 60 },
        { "id": session["lines"][1]["id"], "foreign_ammo": "Demo Fremd", "shots": 10 },
    ]);
    let edited = edit(&app, &alice, &session, json!({ "lines": lines })).await;
    edited.assert(StatusCode::OK);
    assert_eq!(edited.json["lines"][0]["unallocated"], 10);
    // The kept line keeps its participant and price.
    assert_eq!(edited.json["lines"][1]["foreign_price_rappen"], 700);
    assert_eq!(edited.json["lines"][1]["participant_id"], alex.as_str());
    let event = get(&app, &alice, &event).await;
    assert_eq!(event["settlement"]["unallocated"], 10);
    assert_eq!(event["settlement"]["complete"], false);
    assert_eq!(
        action(&app, &alice, &event, "finalise").await.code(),
        "settlement_incomplete"
    );
    let lines = json!([
        { "id": session["lines"][0]["id"], "ammo_type_id": product, "shots": 50 },
        { "id": session["lines"][1]["id"], "foreign_ammo": "Demo Fremd", "shots": 10 },
    ]);
    edit(&app, &alice, &edited.json, json!({ "lines": lines }))
        .await
        .assert(StatusCode::OK);
    let done = action(&app, &alice, &event, "finalise").await;
    done.assert(StatusCode::OK);
    let total = &done.json["settlement"]["total"];
    assert_eq!(total["total_rappen"], 3000 + 700 + 500);
    assert_eq!(total["shares"], json!([3000 + 200, 700 + 300]));
    // Bounds of the body.
    let reply = put(&app, &alice, &done.json, json!({})).await;
    assert_eq!(reply.code(), "event_final");
    let reply = api(
        &app,
        &alice,
        Method::POST,
        "/events",
        json!({ "name": "Demo", "cost_lines": [
        { "section": "service", "description": "", "quantity_milli": 1_000_000_000 },
        { "section": "other", "description": "Demo", "split": "direct" },
        { "section": "other", "description": "Demo", "split": "direct", "amounts": [1, 2] },
    ] }),
    )
    .await;
    // The number of amounts is checked against the participants once they are known.
    assert_eq!(
        field_errors(&reply),
        [
            "cost_lines[0].description:required",
            "cost_lines[0].quantity_milli:invalid",
            "cost_lines[1].amounts:required"
        ]
    );
    assert_events(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_trash_takes_a_draft_without_sessions(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let Stock { product, boxes } = stock(&app, &alice, &lists, 1, Some(2500)).await;
    let event = create(
        &app,
        &alice,
        json!({ "name": "Demo Anlass", "participants": [{ "name": "Alex" }] }),
    )
    .await;
    let session = save(
        &app,
        &alice,
        json!({ "event_id": id(&event), "lines": [{ "ammo_type_id": product, "shots": 5 }] }),
    )
    .await;
    let path = format!("/events/{}", id(&event));
    let reply = api(&app, &alice, Method::DELETE, &path, Value::Null).await;
    reply.assert(StatusCode::CONFLICT);
    assert_eq!(reply.code(), "has_sessions");
    let session_path = format!("/{}", id(&session));
    sessions(&app, &alice, Method::DELETE, &session_path, Value::Null)
        .await
        .assert(StatusCode::NO_CONTENT);
    api(&app, &alice, Method::DELETE, &path, Value::Null)
        .await
        .assert(StatusCode::NO_CONTENT);
    api(&app, &alice, Method::GET, &path, Value::Null)
        .await
        .assert(StatusCode::NOT_FOUND);
    // A session of an event in the trash comes back only after the event; a new one cannot join.
    let reply = sessions(
        &app,
        &alice,
        Method::POST,
        &format!("{session_path}/restore"),
        Value::Null,
    )
    .await;
    reply.assert(StatusCode::CONFLICT);
    assert_eq!(reply.code(), "event_in_trash");
    let reply = sessions(
        &app,
        &alice,
        Method::POST,
        "",
        json!({ "event_id": id(&event), "lines": [{ "ammo_type_id": product, "shots": 1 }] }),
    )
    .await;
    reply.assert(StatusCode::NOT_FOUND);
    let trash = api(&app, &alice, Method::GET, "/trash", Value::Null)
        .await
        .json;
    assert_eq!(trash["events"][0]["id"], id(&event));
    let overview = api(&app, &alice, Method::GET, "/overview", Value::Null)
        .await
        .json;
    assert_eq!(overview["trash"]["events"], 1);
    api(
        &app,
        &alice,
        Method::POST,
        &format!("{path}/restore"),
        Value::Null,
    )
    .await
    .assert(StatusCode::OK);
    sessions(
        &app,
        &alice,
        Method::POST,
        &format!("{session_path}/restore"),
        Value::Null,
    )
    .await
    .assert(StatusCode::OK);
    assert_eq!(remaining(&app, &alice, &boxes[0]).await, 45);
    assert_events(&pool).await;
    // Deleted for good with the sessions in the trash with it; only by its owner.
    sessions(&app, &alice, Method::DELETE, &session_path, Value::Null)
        .await
        .assert(StatusCode::NO_CONTENT);
    api(&app, &alice, Method::DELETE, &path, Value::Null)
        .await
        .assert(StatusCode::NO_CONTENT);
    let one = format!("/trash/events/{}", id(&event));
    api(&app, &bob, Method::DELETE, &one, Value::Null)
        .await
        .assert(StatusCode::NOT_FOUND);
    api(&app, &alice, Method::DELETE, &one, Value::Null)
        .await
        .assert(StatusCode::NO_CONTENT);
    api(&app, &alice, Method::DELETE, &one, Value::Null)
        .await
        .assert(StatusCode::NOT_FOUND);
    for table in ["range_sessions", "events", "event_participants"] {
        let left: i64 =
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(left, 0, "{table}");
    }
    // Emptying the trash counts events too.
    let other = create(&app, &alice, json!({ "name": "Demo Zwei" })).await;
    api(
        &app,
        &alice,
        Method::DELETE,
        &format!("/events/{}", id(&other)),
        Value::Null,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    let emptied = api(&app, &alice, Method::DELETE, "/trash", Value::Null).await;
    emptied.assert(StatusCode::OK);
    assert_eq!(
        emptied.json,
        json!({ "items": 0, "boxes": 0, "sessions": 0, "events": 1 })
    );
    assert_eq!(remaining(&app, &alice, &boxes[0]).await, 50);
    assert_events(&pool).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn merges_and_deleting_the_inventory_take_events_along(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool.clone()).await;
    let lists = Lists::of(&app, &alice).await;
    let Stock { product, boxes } = stock(&app, &alice, &lists, 1, Some(2500)).await;
    let gun = weapon(&app, &alice, &lists, "Demo P", Some(1500)).await;
    let place = list_entry(&app, &alice, "places", json!({ "name": "Demo Stand" })).await;
    let into = list_entry(&app, &alice, "places", json!({ "name": "Demo Anlage" })).await;
    let facility = list_entry(
        &app,
        &alice,
        "facilities",
        json!({ "place_id": place, "name": "Demo 25 m" }),
    )
    .await;
    let event = create(
        &app,
        &alice,
        json!({ "name": "Demo Anlass", "facility_id": facility, "participants": [{ "name": "Alex" }],
                "cost_lines": [{ "section": "service", "description": "Standmiete", "split": "direct", "amounts": [100, 200] }],
                "box_prices": [{ "box_id": boxes[0], "price_rappen": 2000 }] }),
    )
    .await;
    assert_eq!(event["place_id"], place.as_str());
    save(&app, &alice, json!({ "event_id": id(&event), "lines": [{ "item_id": gun, "ammo_type_id": product, "shots": 5, "participant_id": participant(&event, "Alex") }] })).await;
    // A place in use by an event is not deleted; its merge moves the event.
    let reply = api(
        &app,
        &alice,
        Method::DELETE,
        &format!("/lists/entries/places/{place}"),
        Value::Null,
    )
    .await;
    assert_eq!(reply.code(), "in_use");
    let before = get(&app, &alice, &event).await;
    api(
        &app,
        &alice,
        Method::POST,
        &format!("/lists/entries/places/{place}/merge"),
        json!({ "into_id": into }),
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    let after = get(&app, &alice, &event).await;
    assert_eq!(after["place_id"], into.as_str());
    assert_eq!(after["facility_id"], facility.as_str());
    assert!(after["version"].as_i64() > before["version"].as_i64());
    assert_events(&pool).await;
    sqlx::query("DELETE FROM inventories WHERE id = $1")
        .bind(alice.inventory)
        .execute(&pool)
        .await
        .unwrap();
    for table in [
        "events",
        "event_participants",
        "event_prep_rates",
        "cost_lines",
        "cost_shares",
        "event_box_prices",
        "range_sessions",
        "session_lines",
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
    let his = api(&app, &bob, Method::GET, "/events", Value::Null).await;
    assert_eq!(his.json, json!([]));
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn another_inventory_answers_404_on_every_event_route(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool.clone()).await;
    let hers = Lists::of(&app, &alice).await;
    let his = Lists::of(&app, &bob).await;
    let Stock {
        product: her_product,
        boxes: her_boxes,
    } = stock(&app, &alice, &hers, 1, Some(2500)).await;
    let Stock {
        product: his_product,
        ..
    } = stock(&app, &bob, &his, 1, Some(2500)).await;
    let her_gun = weapon(&app, &alice, &hers, "Demo P", Some(1500)).await;
    let her_place = list_entry(&app, &alice, "places", json!({ "name": "Demo Stand" })).await;
    let event = create(&app, &alice, json!({ "name": "Demo Anlass", "participants": [{ "name": "Alex" }], "cost_lines": [{ "section": "other", "description": "Demo", "quantity_milli": 1000, "unit_price_rappen": 100 }] })).await;
    let alex = participant(&event, "Alex");
    save(&app, &alice, json!({ "event_id": id(&event), "lines": [{ "item_id": her_gun, "ammo_type_id": her_product, "shots": 5 }] })).await;
    let trashed = create(&app, &alice, json!({ "name": "Demo Weg" })).await;
    api(
        &app,
        &alice,
        Method::DELETE,
        &format!("/events/{}", id(&trashed)),
        Value::Null,
    )
    .await
    .assert(StatusCode::NO_CONTENT);
    let before = get(&app, &alice, &event).await;
    let at = |what: &str| format!("/events/{}{what}", id(&event));
    let version = json!({ "version": before["version"] });
    for (method, path, body) in [
        (Method::GET, at(""), Value::Null),
        (
            Method::PUT,
            at(""),
            json!({ "name": "Demo", "version": before["version"] }),
        ),
        (Method::DELETE, at(""), Value::Null),
        (
            Method::POST,
            format!("/events/{}/restore", id(&trashed)),
            Value::Null,
        ),
        (Method::POST, at("/finalise"), version.clone()),
        (Method::POST, at("/reopen"), version.clone()),
        (
            Method::PUT,
            at(&format!("/participants/{alex}/paid")),
            json!({ "paid": true, "version": before["version"] }),
        ),
        (
            Method::DELETE,
            format!("/trash/events/{}", id(&trashed)),
            Value::Null,
        ),
    ] {
        let reply = api(&app, &bob, method.clone(), &path, body).await;
        reply.assert(StatusCode::NOT_FOUND);
        assert_eq!(reply.code(), "not_found", "{method} {path}");
    }
    // Her IDs in his event and his sessions.
    let his_event = create(&app, &bob, json!({ "name": "Demo Seins" })).await;
    for body in [
        json!({ "event_id": id(&event), "lines": [{ "ammo_type_id": his_product, "shots": 1 }] }),
        json!({ "event_id": id(&his_event), "lines": [{ "ammo_type_id": his_product, "shots": 1, "participant_id": alex }] }),
    ] {
        let reply = sessions(&app, &bob, Method::POST, "", body.clone()).await;
        reply.assert(StatusCode::NOT_FOUND);
        assert_eq!(reply.code(), "not_found", "{body}");
    }
    for change in [
        json!({ "place_id": her_place }),
        json!({ "participants": [{ "id": alex, "name": "Alex" }] }),
        json!({ "box_prices": [{ "box_id": her_boxes[0], "price_rappen": 1 }] }),
        json!({ "prep_rates": [{ "item_id": her_gun, "rate_rappen": 1 }] }),
        json!({ "cost_lines": [{ "id": before["cost_lines"][0]["id"], "section": "other", "description": "Demo" }] }),
    ] {
        let reply = put(&app, &bob, &his_event, change.clone()).await;
        reply.assert(StatusCode::NOT_FOUND);
        assert_eq!(reply.code(), "not_found", "{change}");
    }
    // His lists show nothing of hers; hers is unchanged.
    for path in ["/events", "/events/participant-names"] {
        let reply = api(&app, &bob, Method::GET, path, Value::Null).await;
        assert_eq!(
            reply.json.as_array().map(Vec::len),
            Some(usize::from(path == "/events")),
            "{path}"
        );
    }
    assert_eq!(
        api(&app, &bob, Method::GET, "/trash", Value::Null)
            .await
            .json["events"],
        json!([])
    );
    assert_eq!(get(&app, &alice, &event).await, before);
    assert_events(&pool).await;
}
