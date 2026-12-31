//! The schema as the migrations create it.

use sqlx::PgPool;

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn migrations_create_exactly_these_tables(pool: PgPool) {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.tables
         WHERE table_schema = 'public' AND table_type = 'BASE TABLE'
           AND table_name <> '_sqlx_migrations'
         ORDER BY table_name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        tables,
        [
            "ammo_box_numbers",
            "ammo_boxes",
            "ammo_movements",
            "ammo_types",
            "audit_log",
            "auth_identities",
            "calibre_accepts",
            "calibre_aliases",
            "calibres",
            "categories",
            "cost_lines",
            "cost_shares",
            "event_box_prices",
            "event_participants",
            "event_prep_rates",
            "events",
            "facilities",
            "import_batches",
            "import_rows",
            "instance_settings",
            "inventories",
            "invitations",
            "item_calibres",
            "items",
            "key_slots",
            "login_failures",
            "login_flows",
            "login_known_networks",
            "manufacturers",
            "mounts",
            "places",
            "purchases",
            "range_sessions",
            "session_line_boxes",
            "session_lines",
            "sessions",
            "subcategories",
            "totp_credentials",
            "totp_recovery_codes",
            "users",
            "vendors"
        ]
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn instance_settings_is_a_single_row_with_defaults(pool: PgPool) {
    let row: (String, String, String, String) = sqlx::query_as(
        "SELECT instance_name, default_language, password_login, invite_new_users
         FROM instance_settings",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        (
            row.0.as_str(),
            row.1.as_str(),
            row.2.as_str(),
            row.3.as_str()
        ),
        ("Kalibri", "de", "all", "admins")
    );

    let second = sqlx::query("INSERT INTO instance_settings (id) VALUES (false)")
        .execute(&pool)
        .await;
    assert!(second.is_err(), "a second settings row must be impossible");
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn usernames_are_lower_case_ascii_and_unique(pool: PgPool) {
    sqlx::query("INSERT INTO users (username, display_name) VALUES ('admin', 'Admin')")
        .execute(&pool)
        .await
        .unwrap();
    let duplicate =
        sqlx::query("INSERT INTO users (username, display_name) VALUES ('admin', 'Other')")
            .execute(&pool)
            .await;
    assert!(duplicate.is_err());

    let long = "a".repeat(65);
    for refused in ["Admin", "", "al ice", "\u{e4}nna", "a/b", long.as_str()] {
        let insert = sqlx::query("INSERT INTO users (username, display_name) VALUES ($1, 'X')")
            .bind(refused)
            .execute(&pool)
            .await;
        assert!(insert.is_err(), "{refused:?} must be refused");
    }
    for accepted in ["anna.m", "b_2", "c-3", &"z".repeat(64)] {
        sqlx::query("INSERT INTO users (username, display_name) VALUES ($1, 'X')")
            .bind(accepted)
            .execute(&pool)
            .await
            .unwrap();
    }
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn deleting_a_user_ends_their_sessions_but_keeps_the_audit_log(pool: PgPool) {
    let user: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO users (username, display_name) VALUES ('u', 'U') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sessions (token_hash, user_id, state, auth_method, authenticated_at,
                               last_seen_at, idle_expires_at, absolute_expires_at)
         VALUES (sha256('t'), $1, 'active', 'password', now(), now(), now(), now())",
    )
    .bind(user)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO audit_log (user_id, action) VALUES ($1, 'login_succeeded')")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();

    // Its inventory goes first, on purpose (`inventories.rs`).
    sqlx::query("DELETE FROM inventories WHERE owner_id = $1")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();

    let (sessions, entries, named): (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM sessions), count(*), count(user_id) FROM audit_log",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((sessions, entries, named), (0, 1, 0));
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_database_with_newer_migrations_is_accepted(pool: PgPool) {
    kalibri::db::migrate(&pool).await.unwrap();
    let none: [i64; 0] = [];
    assert_eq!(kalibri::db::unknown_migrations(&pool).await.unwrap(), none);

    let newer = 99_990_101_000_000_i64;
    sqlx::query(
        "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
         VALUES ($1, 'from a later release', true, '\\x00', 0)",
    )
    .bind(newer)
    .execute(&pool)
    .await
    .unwrap();
    kalibri::db::migrate(&pool).await.unwrap();
    assert_eq!(
        kalibri::db::unknown_migrations(&pool).await.unwrap(),
        [newer]
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_known_migration_with_other_content_is_refused(pool: PgPool) {
    sqlx::query("UPDATE _sqlx_migrations SET checksum = '\\x00'")
        .execute(&pool)
        .await
        .unwrap();
    let error = kalibri::db::migrate(&pool).await.unwrap_err();
    assert!(
        matches!(error, sqlx::migrate::MigrateError::VersionMismatch(_)),
        "{error}"
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_database_error_for_the_log_quotes_no_values(pool: PgPool) {
    let error = sqlx::query("INSERT INTO users (username, display_name) VALUES ('Secret', 'X')")
        .execute(&pool)
        .await
        .unwrap_err();
    assert_eq!(
        kalibri::db::error_for_log(&error),
        "database error 23514 users_username_check"
    );
}

/// Only the two kinds, a wrapped key of the right length, `confirmed_at` only
/// for the recovery slot, one slot per kind.
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn key_slots_take_only_wrapped_keys_of_the_two_kinds(pool: PgPool) {
    let insert = |kind: &'static str, length: usize, confirmed: bool| {
        let pool = pool.clone();
        async move {
            sqlx::query(
                "INSERT INTO key_slots (kind, wrapped_key, confirmed_at)
                 VALUES ($1, $2, CASE WHEN $3 THEN now() END)",
            )
            .bind(kind)
            .bind(vec![1_u8; length])
            .bind(confirmed)
            .execute(&pool)
            .await
        }
    };
    assert!(insert("passphrase", 73, false).await.is_err());
    assert!(insert("file", 72, false).await.is_err());
    assert!(insert("file", 73, true).await.is_err());
    insert("file", 73, false).await.unwrap();
    assert!(insert("file", 73, false).await.is_err());
    insert("recovery", 73, true).await.unwrap();
    assert!(
        sqlx::query("UPDATE key_slots SET params = '[]'")
            .execute(&pool)
            .await
            .is_err()
    );
}
