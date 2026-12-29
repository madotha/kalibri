//! `kalibri admin rotate-data-key` (M1.5): every class A value under a new data key, the slots
//! wrapped again, the serial number hashes made again, in one transaction; refused while the app
//! (any other client) is connected; a failure midway changes nothing.

use axum::http::{Method, StatusCode};
use kalibri::admin_cli::{self, Error, Rotated};
use kalibri_crypto::{DataKey, Place, field};
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use uuid::Uuid;

use crate::{
    common::{DATA_KEY_BYTES, TwoUsers, auth_app, get_as, request, two_users},
    first_run_log::database_url,
};

/// Another key file than the tests' `DATA_KEY`.
const OTHER_KEY_FILE: &[u8; 32] = b"kalibri-TEST-another-key-file-1!";

/// The sealed columns of an item, as stored.
type Stored = (
    Option<Vec<u8>>,
    Option<Vec<u8>>,
    Option<Vec<u8>>,
    Option<Vec<u8>>,
);

async fn stored(pool: &PgPool, item: Uuid) -> Stored {
    sqlx::query_as(
        "SELECT serial_number_enc, serial_bidx, notes_enc, lender_enc FROM items WHERE id = $1",
    )
    .bind(item)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn slot(pool: &PgPool, kind: &str) -> Option<Vec<u8>> {
    sqlx::query_scalar("SELECT wrapped_key FROM key_slots WHERE kind = $1")
        .bind(kind)
        .fetch_optional(pool)
        .await
        .unwrap()
}

async fn data_key(pool: &PgPool) -> DataKey {
    field::unwrap_with_key_file(&slot(pool, "file").await.unwrap(), DATA_KEY_BYTES).unwrap()
}

fn same_key(a: &DataKey, b: &DataKey) -> bool {
    let place = Place {
        table: "items",
        column: "notes_enc",
        row: [1; 16],
        inventory: [2; 16],
    };
    b.field_keys()
        .decrypt(&place, &a.field_keys().encrypt(&place, "DEMO"))
        .is_some()
}

/// Two users' items with class A values, one with values that do not open (sealed for another
/// row), and a recovery slot. Returns her item, the broken one, his item.
async fn seed(pool: &PgPool) -> (TwoUsers, Uuid, Uuid, Uuid) {
    let users = two_users(pool.clone()).await;
    let mut created = Vec::new();
    for (user, body) in [
        (
            &users.alice,
            json!({ "model": "Demo P1", "serial_number": "DEMO-ROT-1", "notes": "DEMO note" }),
        ),
        (&users.alice, json!({ "model": "Demo Broken" })),
        (
            &users.bob,
            json!({ "model": "Demo R1", "ownership": "borrowed", "serial_number": "DEMO-ROT-2", "lender": "DEMO Club" }),
        ),
    ] {
        let lists = get_as("/api/v1/lists", &user.token).send(&users.app).await;
        let category = lists.json["categories"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["kind"] == "shooting")
            .unwrap()["id"]
            .clone();
        let mut body = body;
        body["category_id"] = category;
        let reply = request(Method::POST, "/api/v1/items")
            .token(&user.token)
            .json(&body)
            .send(&users.app)
            .await;
        reply.assert(StatusCode::CREATED);
        created.push(reply.json["id"].as_str().unwrap().parse::<Uuid>().unwrap());
    }
    sqlx::query(
        "UPDATE items SET (serial_number_enc, serial_bidx, notes_enc) =
           (SELECT serial_number_enc, serial_bidx, notes_enc FROM items WHERE id = $1)
         WHERE id = $2",
    )
    .bind(created[0])
    .bind(created[1])
    .execute(pool)
    .await
    .unwrap();
    let key = data_key(pool).await;
    sqlx::query("INSERT INTO key_slots (kind, wrapped_key) VALUES ('recovery', $1)")
        .bind(field::wrap_with_key_file(&key, OTHER_KEY_FILE))
        .execute(pool)
        .await
        .unwrap();
    (users, created[0], created[1], created[2])
}

/// The test's database with one connection, after the test's own pool (and the app on it)
/// let go of theirs: offline, as the command runs.
async fn offline(pool: &PgPool) -> PgPool {
    pool.close().await;
    PgPoolOptions::new()
        .max_connections(1)
        .connect(&database_url(pool))
        .await
        .unwrap()
}

async fn sensitive(app: &axum::Router, token: &str, item: Uuid) -> Value {
    let reply = get_as(&format!("/api/v1/items/{item}/sensitive"), token)
        .send(app)
        .await;
    reply.assert(StatusCode::OK);
    reply.json
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn every_value_moves_to_a_new_data_key_and_reads_the_same(pool: PgPool) {
    let (users, hers, broken, his) = seed(&pool).await;
    let before_key = data_key(&pool).await;
    let before = [
        stored(&pool, hers).await,
        stored(&pool, broken).await,
        stored(&pool, his).await,
    ];
    let her_values = sensitive(&users.app, &users.alice.token, hers).await;
    let his_values = sensitive(&users.app, &users.bob.token, his).await;

    let pool = offline(&pool).await;
    let rotated = admin_cli::rotate_data_key(&pool, DATA_KEY_BYTES)
        .await
        .unwrap();
    assert_eq!(
        rotated,
        Rotated {
            values: 4,
            unreadable: 2,
            recovery_kit_removed: true
        }
    );

    // The key file opens a new data key, and the old recovery kit is gone with the old key.
    let after_key = data_key(&pool).await;
    assert!(!same_key(&before_key, &after_key));
    assert!(slot(&pool, "recovery").await.is_none());
    // Every readable value and hash is new; the unreadable ones stay, without a hash.
    let (h, b, s) = (
        stored(&pool, hers).await,
        stored(&pool, broken).await,
        stored(&pool, his).await,
    );
    assert!(h.0 != before[0].0 && h.1 != before[0].1 && h.2 != before[0].2);
    assert!(h.1.is_some());
    assert_eq!(
        (b.0.clone(), b.1.clone(), b.2.clone()),
        (before[1].0.clone(), None, before[1].2.clone())
    );
    assert!(s.0 != before[2].0 && s.1 != before[2].1 && s.3 != before[2].3);

    // The app on the new key: the same values, the duplicate hint still works.
    let app = auth_app(pool.clone());
    assert_eq!(sensitive(&app, &users.alice.token, hers).await, her_values);
    assert_eq!(sensitive(&app, &users.bob.token, his).await, his_values);
    assert_eq!(
        sensitive(&app, &users.alice.token, broken).await["serial_number"],
        json!({ "state": "unreadable" })
    );
    let found = request(Method::POST, "/api/v1/items/serial-search")
        .token(&users.alice.token)
        .json(&json!({ "serial_number": "demo rot 1" }))
        .send(&app)
        .await;
    assert_eq!(found.json["item_ids"], json!([hers.to_string()]));
    let audit: Vec<(String, Value)> =
        sqlx::query_as("SELECT action, details FROM audit_log WHERE action = 'data_key_rotated'")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        audit,
        [(
            "data_key_rotated".to_owned(),
            json!({ "via": "cli", "values": 4, "unreadable": 2, "recovery_kit_removed": true }),
        )]
    );
    // The items keep their time of change.
    let updated_at: Vec<bool> =
        sqlx::query_scalar("SELECT updated_at = created_at FROM items ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(updated_at, [true, true, true], "a rotation is no edit");
    pool.close().await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_rotation_is_refused_while_another_client_is_connected(pool: PgPool) {
    let (_users, hers, ..) = seed(&pool).await;
    let before = (
        stored(&pool, hers).await,
        slot(&pool, "file").await,
        slot(&pool, "recovery").await,
    );
    let url = database_url(&pool);
    let pool = offline(&pool).await;
    let app = PgPoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await
        .unwrap();
    let held = app.acquire().await.unwrap();
    assert!(matches!(
        admin_cli::rotate_data_key(&pool, DATA_KEY_BYTES).await,
        Err(Error::AppRunning(1))
    ));
    drop(held);
    app.close().await;
    assert_eq!(
        before,
        (
            stored(&pool, hers).await,
            slot(&pool, "file").await,
            slot(&pool, "recovery").await
        )
    );
    let audited: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'data_key_rotated'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(audited, 0);
    // A wrong key file: refused, too.
    assert!(matches!(
        admin_cli::rotate_data_key(&pool, OTHER_KEY_FILE).await,
        Err(Error::KeyFileDoesNotOpen)
    ));
    pool.close().await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_failure_midway_changes_nothing(pool: PgPool) {
    let (_users, hers, broken, his) = seed(&pool).await;
    // The serial numbers come first and go through; the first note fails.
    sqlx::raw_sql(
        "CREATE FUNCTION test_fail_on_notes() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
           IF NEW.notes_enc IS DISTINCT FROM OLD.notes_enc THEN
             RAISE EXCEPTION 'test failure';
           END IF;
           RETURN NEW;
         END $$;
         CREATE TRIGGER test_fail_on_notes BEFORE UPDATE ON items
           FOR EACH ROW EXECUTE FUNCTION test_fail_on_notes();",
    )
    .execute(&pool)
    .await
    .unwrap();
    let items = [hers, broken, his];
    let mut before = Vec::new();
    for item in items {
        before.push(stored(&pool, item).await);
    }
    let slots = (slot(&pool, "file").await, slot(&pool, "recovery").await);

    let pool = offline(&pool).await;
    assert!(matches!(
        admin_cli::rotate_data_key(&pool, DATA_KEY_BYTES).await,
        Err(Error::Database(_))
    ));
    for (item, before) in items.into_iter().zip(before) {
        assert_eq!(stored(&pool, item).await, before);
    }
    assert_eq!(
        (slot(&pool, "file").await, slot(&pool, "recovery").await),
        slots
    );
    let audited: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'data_key_rotated'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(audited, 0);
    pool.close().await;
}
