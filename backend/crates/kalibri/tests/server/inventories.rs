//! Inventory scope (M1.2, security-and-privacy 4.2): one inventory per
//! account, made with it on every path and for the accounts from before the
//! update; the session's inventory is the only one a user reaches; deleting an
//! account never takes its inventory along by itself. The paths that make
//! accounts check their inventory in `first_run.rs`, `invitations.rs` and
//! `oidc.rs`.

use axum::http::StatusCode;
use sqlx::PgPool;
use uuid::Uuid;

use crate::common::{PASSWORD, SignedIn, TwoUsers, create_user, get_as, inventories_of, two_users};

/// The version of the migration that brings `inventories`.
const INVENTORIES_MIGRATION: i64 = 20_270_102_000_000;

fn sqlstate(error: &sqlx::Error) -> Option<String> {
    error
        .as_database_error()
        .and_then(sqlx::error::DatabaseError::code)
        .map(std::borrow::Cow::into_owned)
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn every_account_gets_exactly_one_inventory_named_after_it(pool: PgPool) {
    let carol = create_user(&pool, "Carol", PASSWORD).await;
    assert_eq!(inventories_of(&pool, carol).await, ["Carol"]);

    let second = sqlx::query("INSERT INTO inventories (owner_id, name) VALUES ($1, 'Second')")
        .bind(carol)
        .execute(&pool)
        .await
        .unwrap_err();
    assert_eq!(sqlstate(&second).as_deref(), Some("23505"), "unique owner");
    let nobody = sqlx::query("INSERT INTO inventories (owner_id, name) VALUES ($1, 'Nobody')")
        .bind(Uuid::now_v7())
        .execute(&pool)
        .await
        .unwrap_err();
    assert_eq!(
        sqlstate(&nobody).as_deref(),
        Some("23503"),
        "owner must exist"
    );
    // The account and its inventory are made together: a failed insert of
    // the account leaves no inventory behind.
    let taken = sqlx::query("INSERT INTO users (username, display_name) VALUES ('carol', 'X')")
        .execute(&pool)
        .await
        .unwrap_err();
    assert_eq!(sqlstate(&taken).as_deref(), Some("23505"));
    let all: i64 = sqlx::query_scalar("SELECT count(*) FROM inventories")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(all, 1);
}

/// The sample route of the rule "another inventory's ID answers `404`, like
/// an unknown one", with the two-user helper every later domain route uses.
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_second_user_gets_404_for_the_first_users_inventory(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool.clone()).await;
    let by_id = |user: &SignedIn, id: Uuid| {
        get_as(&format!("/api/v1/inventories/{id}"), &user.token).send(&app)
    };

    for user in [&alice, &bob] {
        let own = get_as("/api/v1/inventory", &user.token).send(&app).await;
        own.assert(StatusCode::OK);
        assert_eq!(own.json["id"], user.inventory.to_string());
        assert_eq!(own.json["name"], user.username);
        assert_eq!(inventories_of(&pool, user.id).await, [user.username]);
        assert!(own.json["created_at"].is_string());
        let again = by_id(user, user.inventory).await;
        again.assert(StatusCode::OK);
        assert_eq!(again.json, own.json);
    }

    let foreign = by_id(&bob, alice.inventory).await;
    foreign.assert(StatusCode::NOT_FOUND);
    let unknown = by_id(&bob, Uuid::now_v7()).await;
    unknown.assert(StatusCode::NOT_FOUND);
    assert_eq!(foreign.code(), "not_found");
    assert_eq!(foreign.code(), unknown.code());
    assert_eq!(foreign.json["title"], unknown.json["title"]);
    assert!(
        !foreign
            .json
            .to_string()
            .contains(&alice.inventory.to_string())
    );
    by_id(&alice, bob.inventory)
        .await
        .assert(StatusCode::NOT_FOUND);
}

/// Data loss: deleting an account must delete its inventory on purpose
/// (`concept/data-model.md` 9), never as a side effect of a row in `users`.
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn deleting_an_account_never_deletes_its_inventory_by_itself(pool: PgPool) {
    let dana = create_user(&pool, "dana", PASSWORD).await;
    let refused = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(dana)
        .execute(&pool)
        .await
        .unwrap_err();
    assert_eq!(
        sqlstate(&refused).as_deref(),
        Some("23001"),
        "restrict_violation"
    );
    assert_eq!(inventories_of(&pool, dana).await, ["dana"]);

    // The explicit way: the inventory first, then the account, together.
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("DELETE FROM inventories WHERE owner_id = $1")
        .bind(dana)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(dana)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let left: (i64, i64) =
        sqlx::query_as("SELECT (SELECT count(*) FROM users), (SELECT count(*) FROM inventories)")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(left, (0, 0));
}

/// An instance updated from 0.1.0: its accounts get their inventory with the
/// migration (`./dev upgrade-check` checks the same from the released image).
#[sqlx::test(migrations = false)]
async fn accounts_from_before_the_update_get_their_inventory(pool: PgPool) {
    let migrator = &*kalibri::db::MIGRATOR;
    // `later`: the migrations from `inventories` on; else the ones before.
    let apply = |later: bool| {
        let pool = pool.clone();
        async move {
            for migration in migrator.iter() {
                let is_later = migration.version >= INVENTORIES_MIGRATION;
                if is_later != later || migration.migration_type.is_down_migration() {
                    continue;
                }
                sqlx::raw_sql(migration.sql.clone())
                    .execute(&pool)
                    .await
                    .unwrap();
            }
        }
    };
    apply(false).await;
    for (username, display_name) in [("old-admin", "Old Admin"), ("old-user", "Old User")] {
        sqlx::query("INSERT INTO users (username, display_name) VALUES ($1, $2)")
            .bind(username)
            .bind(display_name)
            .execute(&pool)
            .await
            .unwrap();
    }
    apply(true).await;

    let found: Vec<(String, String)> = sqlx::query_as(
        "SELECT u.username, i.name FROM users u JOIN inventories i ON i.owner_id = u.id
         ORDER BY u.username",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        found,
        [
            ("old-admin".to_owned(), "Old Admin".to_owned()),
            ("old-user".to_owned(), "Old User".to_owned()),
        ]
    );
}
