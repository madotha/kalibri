//! Deny by default (security-and-privacy 4.2): every route of the `OpenAPI`
//! document is called without a session, with a forged cookie, as a user, as
//! an admin, with a session that must change its password, one that must set
//! up its second factor, and one waiting for its code. A new route is
//! covered without touching this file; a new public route changes the fixed
//! list below.

use std::collections::BTreeSet;

use axum::{
    Router,
    http::{Method, StatusCode},
};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::common::{
    PASSWORD, Reply, auth_app, auth_app_with, create_user, get_as, login, me, request,
};

/// The only routes that answer without a session. Adding one is a visible,
/// reviewed change to this list.
///
/// - `auth/options`: the sign-in page must know, before anyone is signed in,
///   whether to show the single sign-on button and the password form.
/// - `auth/oidc/start` and `auth/oidc/callback`: single sign-on is how a person
///   without a session gets one. The start only hands out the provider's
///   address (same origin, rate-limited); the callback acts only on a flow this
///   browser started (state, flow cookie, nonce, PKCE).
/// - `invitations/check`, `invitations/accept` and `invitations/accept/oidc`:
///   an invited person has no account yet (M0.13). Each acts only with the
///   secret token of an open invitation (compared as a hash, one answer for
///   every wrong token) and is strictly rate-limited like a sign-in.
const PUBLIC: &[(&str, &str)] = &[
    ("GET", "/api/v1/health"),
    ("GET", "/api/v1/auth/options"),
    ("POST", "/api/v1/auth/login"),
    ("POST", "/api/v1/auth/oidc/start"),
    ("GET", "/api/v1/auth/oidc/callback"),
    ("POST", "/api/v1/invitations/check"),
    ("POST", "/api/v1/invitations/accept"),
    ("POST", "/api/v1/invitations/accept/oidc"),
];

/// What a session that must change its password may still call.
const PASSWORD_CHANGE: &[(&str, &str)] = &[
    ("POST", "/api/v1/me/password"),
    ("POST", "/api/v1/auth/logout"),
];

/// What a password account that must set up its second factor may call.
const SECOND_FACTOR_SETUP: &[(&str, &str)] = &[
    ("GET", "/api/v1/me"),
    ("POST", "/api/v1/me/password"),
    ("POST", "/api/v1/auth/logout"),
    ("POST", "/api/v1/me/step-up"),
    ("GET", "/api/v1/me/totp"),
    ("POST", "/api/v1/me/totp/setup"),
    ("POST", "/api/v1/me/totp/confirm"),
];

/// What a session waiting for its TOTP code may call besides the public routes.
const PENDING: &[(&str, &str)] = &[
    ("POST", "/api/v1/auth/totp"),
    ("POST", "/api/v1/auth/logout"),
];

/// The routes that need a fresh sign-in (`StepUp`, CLAUDE.md "Sign-in-sensitive routes";
/// `concept/security-and-privacy.md` 4.1): export, import, revealing secrets (the recovery
/// kit, new recovery codes), sign-in settings, deleting for good, admin actions on users.
/// Adding or dropping one is a visible, reviewed change to this list.
const STEP_UP: &[(&str, &str)] = &[
    ("PUT", "/api/v1/admin/instance/password-login"),
    ("PUT", "/api/v1/admin/instance/second-factor"),
    ("POST", "/api/v1/admin/invitations"),
    ("POST", "/api/v1/admin/recovery-kit"),
    ("PUT", "/api/v1/admin/users/{id}/admin"),
    ("PUT", "/api/v1/admin/users/{id}/disabled"),
    ("POST", "/api/v1/admin/users/{id}/password-reset"),
    ("DELETE", "/api/v1/admin/users/{id}/totp"),
    ("POST", "/api/v1/export/all"),
    ("POST", "/api/v1/export/ammo-boxes"),
    ("POST", "/api/v1/export/items"),
    ("POST", "/api/v1/export/movements"),
    ("POST", "/api/v1/export/range-sessions"),
    ("POST", "/api/v1/import/batches/{id}/undo"),
    ("POST", "/api/v1/import/uploads"),
    ("POST", "/api/v1/import/uploads/{id}/commit"),
    ("POST", "/api/v1/import/uploads/{id}/preview"),
    ("POST", "/api/v1/me/oidc/link"),
    ("DELETE", "/api/v1/me/oidc/{id}"),
    ("POST", "/api/v1/me/totp/confirm"),
    ("POST", "/api/v1/me/totp/disable"),
    ("POST", "/api/v1/me/totp/recovery-codes"),
    ("POST", "/api/v1/me/totp/setup"),
    ("DELETE", "/api/v1/trash"),
    ("DELETE", "/api/v1/trash/boxes/{id}"),
    ("DELETE", "/api/v1/trash/events/{id}"),
    ("DELETE", "/api/v1/trash/items/{id}"),
    ("DELETE", "/api/v1/trash/sessions/{id}"),
];

/// Every (method, route template) in the generated document. Sign-out comes
/// last, so walking the list with one session does not end it half way.
fn operations() -> Vec<(String, String)> {
    let doc = serde_json::to_value(kalibri::api::openapi()).unwrap();
    let mut found = Vec::new();
    for (path, item) in doc["paths"].as_object().unwrap() {
        for method in item.as_object().unwrap().keys() {
            found.push((method.to_ascii_uppercase(), path.clone()));
        }
    }
    found.sort_by_key(|(method, path)| {
        (path == "/api/v1/auth/logout", method.clone(), path.clone())
    });
    assert!(
        found.len() >= PUBLIC.len() + 5,
        "the document lists the routes: {found:?}"
    );
    found
}

fn listed(list: &[(&str, &str)], method: &str, path: &str) -> bool {
    list.iter().any(|(m, p)| *m == method && *p == path)
}

fn set(list: &[(&str, &str)]) -> BTreeSet<(String, String)> {
    list.iter()
        .map(|(m, p)| ((*m).to_owned(), (*p).to_owned()))
        .collect()
}

/// Calls a route like a browser on the app's origin would: path parameters
/// filled with a fresh ID, a JSON body `{}` for methods that take one.
async fn hit(app: &Router, method: &str, template: &str, token: Option<&str>) -> Reply {
    let id = Uuid::now_v7().to_string();
    let mut path = String::new();
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        let end = rest[start..].find('}').unwrap() + start;
        path.push_str(&rest[..start]);
        path.push_str(&id);
        rest = &rest[end + 1..];
    }
    path.push_str(rest);
    let method = Method::from_bytes(method.as_bytes()).unwrap();
    let takes_body = matches!(method, Method::POST | Method::PUT | Method::PATCH);
    let mut call = request(method, &path);
    if takes_body {
        call = call.json(&json!({}));
    }
    if let Some(token) = token {
        call = call.token(token);
    }
    call.send(app).await
}

async fn make_admin(pool: &PgPool, username: &str) {
    sqlx::query("UPDATE users SET is_admin = true WHERE username = $1")
        .bind(username)
        .execute(pool)
        .await
        .unwrap();
}

#[test]
fn the_public_list_is_exactly_this() {
    let policy: BTreeSet<(String, String)> = kalibri::api::policy()
        .public()
        .map(|(m, p)| (m.to_owned(), p.to_owned()))
        .collect();
    assert_eq!(
        policy,
        set(PUBLIC),
        "the public router changed: update PUBLIC on purpose"
    );
    let documented: BTreeSet<(String, String)> = operations().into_iter().collect();
    assert!(set(PUBLIC).is_subset(&documented));
}

#[test]
fn the_password_change_list_is_exactly_this() {
    assert_eq!(kalibri::access::PASSWORD_CHANGE_ROUTES, PASSWORD_CHANGE);
}

#[test]
fn the_second_factor_lists_are_exactly_this() {
    assert_eq!(
        kalibri::access::SECOND_FACTOR_SETUP_ROUTES,
        SECOND_FACTOR_SETUP
    );
    assert_eq!(kalibri::access::PENDING_SESSION_ROUTES, PENDING);
    let documented: BTreeSet<(String, String)> = operations().into_iter().collect();
    assert!(set(SECOND_FACTOR_SETUP).is_subset(&documented));
    assert!(set(PENDING).is_subset(&documented));
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn every_route_outside_the_public_list_answers_401_without_a_session(pool: PgPool) {
    let app = auth_app(pool);
    let mut open = BTreeSet::new();
    for (method, path) in operations() {
        let reply = hit(&app, &method, &path, None).await;
        if reply.status == StatusCode::UNAUTHORIZED {
            assert_eq!(reply.code(), "unauthorized", "{method} {path}");
        } else {
            open.insert((method, path));
        }
    }
    assert_eq!(open, set(PUBLIC), "routes that answered without a session");
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_stale_or_forged_cookie_is_no_session_anywhere(pool: PgPool) {
    let app = auth_app(pool);
    for (method, path) in operations() {
        if listed(PUBLIC, &method, &path) {
            continue;
        }
        let reply = hit(
            &app,
            &method,
            &path,
            Some("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"),
        )
        .await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{method} {path}");
    }
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn admin_routes_answer_403_to_everyone_but_admins(pool: PgPool) {
    create_user(&pool, "user", PASSWORD).await;
    create_user(&pool, "admin", PASSWORD).await;
    make_admin(&pool, "admin").await;
    let app = auth_app(pool);
    let user = login(&app, "user", PASSWORD).await;
    let admin = login(&app, "admin", PASSWORD).await;
    // The guard's prefix check is also tested on its own below.
    for (method, path) in operations() {
        if listed(PUBLIC, &method, &path) {
            continue;
        }
        let as_user = hit(&app, &method, &path, Some(&user)).await;
        let as_admin = hit(&app, &method, &path, Some(&admin)).await;
        if path.starts_with("/api/v1/admin/") {
            assert_eq!(as_user.status, StatusCode::FORBIDDEN, "{method} {path}");
            assert_eq!(as_user.code(), "forbidden");
        } else {
            assert!(
                ![StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN].contains(&as_user.status),
                "{method} {path}: {}",
                as_user.status
            );
        }
        assert!(
            ![StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN].contains(&as_admin.status),
            "{method} {path}: {}",
            as_admin.status
        );
    }
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_session_that_must_change_its_password_can_do_nothing_else(pool: PgPool) {
    create_user(&pool, "admin", PASSWORD).await;
    make_admin(&pool, "admin").await;
    sqlx::query("UPDATE users SET must_change_password = true")
        .execute(&pool)
        .await
        .unwrap();
    let app = auth_app(pool);
    let token = login(&app, "admin", PASSWORD).await;
    for (method, path) in operations() {
        if listed(PUBLIC, &method, &path) {
            continue;
        }
        let reply = hit(&app, &method, &path, Some(&token)).await;
        if listed(PASSWORD_CHANGE, &method, &path) {
            assert_ne!(reply.status, StatusCode::FORBIDDEN, "{method} {path}");
            assert_ne!(reply.status, StatusCode::UNAUTHORIZED, "{method} {path}");
        } else {
            assert_eq!(reply.status, StatusCode::FORBIDDEN, "{method} {path}");
            assert_eq!(reply.code(), "password_change_required", "{method} {path}");
        }
    }
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_session_that_must_set_up_its_second_factor_can_do_nothing_else(pool: PgPool) {
    create_user(&pool, "admin", PASSWORD).await;
    make_admin(&pool, "admin").await;
    // The instance setting decides; it is on by default.
    let app = auth_app_with(pool, &[("REQUIRE_SECOND_FACTOR", "")]);
    let token = login(&app, "admin", PASSWORD).await;
    for (method, path) in operations() {
        if listed(PUBLIC, &method, &path) {
            continue;
        }
        let reply = hit(&app, &method, &path, Some(&token)).await;
        if listed(SECOND_FACTOR_SETUP, &method, &path) {
            assert_ne!(reply.status, StatusCode::FORBIDDEN, "{method} {path}");
            assert_ne!(reply.status, StatusCode::UNAUTHORIZED, "{method} {path}");
        } else {
            assert_eq!(reply.status, StatusCode::FORBIDDEN, "{method} {path}");
            assert_eq!(reply.code(), "second_factor_required", "{method} {path}");
        }
    }
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_password_step_waiting_for_its_code_can_reach_nothing_else(pool: PgPool) {
    use crate::second_factor::{app_with, enrol, password_step};

    create_user(&pool, "admin", PASSWORD).await;
    make_admin(&pool, "admin").await;
    let (app, clock) = app_with(&pool, &[]);
    let token = login(&app, "admin", PASSWORD).await;
    enrol(&app, &clock, &token).await;
    let pending = password_step(&app, "admin").await;
    for (method, path) in operations() {
        if listed(PUBLIC, &method, &path) {
            continue;
        }
        let reply = hit(&app, &method, &path, Some(&pending)).await;
        if listed(PENDING, &method, &path) {
            assert_ne!(reply.status, StatusCode::FORBIDDEN, "{method} {path}");
            assert_ne!(reply.status, StatusCode::UNAUTHORIZED, "{method} {path}");
        } else {
            assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{method} {path}");
            assert_eq!(reply.code(), "unauthorized", "{method} {path}");
        }
    }
}

/// The account route answers with the caller's own account only; the session
/// routes are tested with a second user in `sessions.rs`.
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn each_user_sees_only_their_own_account(pool: PgPool) {
    let alice_id = create_user(&pool, "alice", PASSWORD).await;
    let bob_id = create_user(&pool, "bob", PASSWORD).await;
    let app = auth_app(pool);
    let alice = login(&app, "alice", PASSWORD).await;
    let bob = login(&app, "bob", PASSWORD).await;
    let reply = me(&app, &alice).await;
    reply.assert(StatusCode::OK);
    assert_eq!(reply.json["id"], alice_id.to_string());
    assert_eq!(reply.json["username"], "alice");
    let reply = me(&app, &bob).await;
    assert_eq!(reply.json["id"], bob_id.to_string());
    assert!(!reply.json.to_string().contains("alice"));
}

/// The admin check lives in the guard, not only in the `AdminUser` extractor:
/// a route below `/api/v1/admin/` whose handler forgets the extractor is still
/// closed to non-admins. Breaking the guard's prefix check fails this test.
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_guard_closes_admin_routes_without_the_extractor(pool: PgPool) {
    use std::sync::Arc;

    use axum::{middleware, routing};
    use kalibri::access::{self, GuardState};

    use crate::common::{Hashing, auth_state};

    create_user(&pool, "user", PASSWORD).await;
    create_user(&pool, "admin", PASSWORD).await;
    make_admin(&pool, "admin").await;
    let real = auth_app(pool.clone());
    let user = login(&real, "user", PASSWORD).await;
    let admin = login(&real, "admin", PASSWORD).await;

    let (state, _clock) = auth_state(pool, &[], Hashing::Cheap);
    let guard = GuardState {
        app: state.clone(),
        policy: Arc::new(kalibri::api::policy()),
    };
    // A handler that takes no principal at all.
    let probe = Router::new()
        .nest(
            "/api/v1",
            Router::new()
                .route("/admin/probe", routing::get(|| async { "probe" }))
                .layer(middleware::from_fn_with_state(guard, access::guard)),
        )
        .with_state(state);

    let anonymous = request(Method::GET, "/api/v1/admin/probe")
        .send(&probe)
        .await;
    anonymous.assert(StatusCode::UNAUTHORIZED);
    let as_user = get_as("/api/v1/admin/probe", &user).send(&probe).await;
    as_user.assert(StatusCode::FORBIDDEN);
    assert_eq!(as_user.code(), "forbidden");
    get_as("/api/v1/admin/probe", &admin)
        .send(&probe)
        .await
        .assert(StatusCode::OK);
}

/// Exactly the routes of [`STEP_UP`] refuse a sign-in older than 10 minutes with
/// `403 step_up_required`, before they look at anything else; every other route does not ask.
#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn exactly_the_sign_in_sensitive_routes_need_a_fresh_sign_in(pool: PgPool) {
    create_user(&pool, "admin", PASSWORD).await;
    make_admin(&pool, "admin").await;
    let app = auth_app(pool.clone());
    let token = login(&app, "admin", PASSWORD).await;
    sqlx::query("UPDATE sessions SET authenticated_at = now() - interval '11 minutes'")
        .execute(&pool)
        .await
        .unwrap();
    let mut asking = BTreeSet::new();
    for (method, path) in operations() {
        if listed(PUBLIC, &method, &path) {
            continue;
        }
        let reply = hit(&app, &method, &path, Some(&token)).await;
        assert_ne!(reply.status, StatusCode::UNAUTHORIZED, "{method} {path}");
        if reply.code() == "step_up_required" {
            assert_eq!(reply.status, StatusCode::FORBIDDEN, "{method} {path}");
            asking.insert((method, path));
        }
    }
    assert_eq!(
        asking,
        set(STEP_UP),
        "routes that asked for a fresh sign-in"
    );
}
