//! The audit log as the users see it, and its retention (`concept/security-and-privacy.md`
//! 9, T4): each user their own entries, an admin the account and instance entries of
//! everyone but never inventory actions of others; entries go after 400 days.

use axum::http::StatusCode;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::common::{
    PASSWORD, TwoUsers, auth_app, create_user, get_as, login, try_login, two_users,
};

fn actions(reply: &Value) -> Vec<String> {
    reply["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["action"].as_str().unwrap().to_owned())
        .collect()
}

async fn add(pool: &PgPool, user: Option<Uuid>, action: &str, target: Option<String>) {
    sqlx::query(
        "INSERT INTO audit_log (user_id, action, target, ip) VALUES ($1, $2, $3, '198.51.100.20')",
    )
    .bind(user)
    .bind(action)
    .bind(target)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn each_user_sees_their_own_entries_only(pool: PgPool) {
    let TwoUsers { app, alice, bob } = two_users(pool.clone()).await;
    // A wrong password on Alice's account, from another address.
    try_login(&app, "alice", "wrong password!", "203.0.113.7").await;
    // Bob's export and an admin's reset of Alice's password (the target is her account).
    add(&pool, Some(bob.id), "data_exported", None).await;
    add(
        &pool,
        Some(bob.id),
        "password_reset",
        Some(format!("user:{}", alice.id)),
    )
    .await;

    let hers = get_as("/api/v1/me/audit", &alice.token).send(&app).await;
    hers.assert(StatusCode::OK);
    assert_eq!(
        actions(&hers.json),
        ["password_reset", "login_failed", "login_succeeded"]
    );
    let entries = hers.json["entries"].as_array().unwrap();
    assert_eq!(entries[1]["ip"], "203.0.113.7");
    // Never who else acted, a target, or details.
    for entry in entries {
        assert_eq!(entry["username"], Value::Null);
        assert_eq!(
            entry.as_object().unwrap().keys().collect::<Vec<_>>(),
            ["action", "at", "id", "ip", "username"]
        );
    }
    let his = get_as("/api/v1/me/audit", &bob.token).send(&app).await;
    assert_eq!(
        actions(&his.json),
        ["password_reset", "data_exported", "login_succeeded"]
    );
    assert_eq!(hers.json["next_cursor"], Value::Null);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_list_comes_in_pages_of_fifty(pool: PgPool) {
    let id = create_user(&pool, "alice", PASSWORD).await;
    for _ in 0..60 {
        add(&pool, Some(id), "step_up", None).await;
    }
    let app = auth_app(pool);
    let token = login(&app, "alice", PASSWORD).await;
    let first = get_as("/api/v1/me/audit", &token).send(&app).await;
    assert_eq!(actions(&first.json).len(), 50);
    assert_eq!(actions(&first.json)[0], "login_succeeded");
    let cursor = first.json["next_cursor"].as_str().unwrap();
    let second = get_as(&format!("/api/v1/me/audit?before={cursor}"), &token)
        .send(&app)
        .await;
    second.assert(StatusCode::OK);
    assert_eq!(actions(&second.json).len(), 11);
    assert_eq!(second.json["next_cursor"], Value::Null);
    let bad = get_as("/api/v1/me/audit?before=yesterday", &token)
        .send(&app)
        .await;
    bad.assert(StatusCode::UNPROCESSABLE_ENTITY);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn an_admin_sees_account_entries_of_everyone_but_no_inventory_actions_of_others(
    pool: PgPool,
) {
    let TwoUsers { app, alice, bob } = two_users(pool.clone()).await;
    sqlx::query("UPDATE users SET is_admin = true WHERE id = $1")
        .bind(alice.id)
        .execute(&pool)
        .await
        .unwrap();
    for action in [
        "data_exported",
        "data_imported",
        "import_uploaded",
        "import_undone",
        "item_disposed",
        "item_disposal_undone",
        "trash_emptied",
        "sensitive_rate_limited",
    ] {
        add(&pool, Some(bob.id), action, None).await;
    }
    add(&pool, Some(alice.id), "data_exported", None).await;
    try_login(&app, "nobody", "wrong password!", "203.0.113.8").await;

    let reply = get_as("/api/v1/admin/audit", &alice.token).send(&app).await;
    reply.assert(StatusCode::OK);
    let entries = reply.json["entries"].as_array().unwrap();
    let seen: Vec<(String, Value)> = entries
        .iter()
        .map(|e| {
            (
                e["action"].as_str().unwrap().to_owned(),
                e["username"].clone(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("login_failed".to_owned(), Value::Null),
            ("data_exported".to_owned(), "alice".into()),
            ("login_succeeded".to_owned(), "bob".into()),
            ("login_succeeded".to_owned(), "alice".into()),
        ]
    );
    get_as("/api/v1/admin/audit", &bob.token)
        .send(&app)
        .await
        .assert(StatusCode::FORBIDDEN);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn entries_are_deleted_after_400_days(pool: PgPool) {
    let id = create_user(&pool, "alice", PASSWORD).await;
    add(&pool, Some(id), "old", None).await;
    add(&pool, Some(id), "kept", None).await;
    sqlx::query(
        "UPDATE audit_log SET at = now() - interval '400 days 1 second' WHERE action = 'old'",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE audit_log SET at = now() - interval '399 days' WHERE action = 'kept'")
        .execute(&pool)
        .await
        .unwrap();
    // The next entry deletes what has crossed the line.
    let app = auth_app(pool.clone());
    login(&app, "alice", PASSWORD).await;
    let left: Vec<String> = sqlx::query_scalar("SELECT action FROM audit_log ORDER BY at")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(left, ["kept", "login_succeeded"]);

    // And the start deletes it without a new entry.
    add(&pool, Some(id), "old", None).await;
    sqlx::query("UPDATE audit_log SET at = now() - interval '401 days' WHERE action = 'old'")
        .execute(&pool)
        .await
        .unwrap();
    kalibri::db::audit::delete_expired(&pool).await.unwrap();
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'old'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
}
