//! Invitations (security-and-privacy 4.1 and 4.4, "Decided in M0.13"), ported
//! from Gefuel: only admins make, list and revoke them; the public invitation
//! page (check, accept); single use, also for two accepts at once; expiry;
//! revocation; and that the token never reaches a log, an answer after its
//! creation, the audit log or the database. Sign-up through the identity
//! provider is in `oidc.rs`; disabling and demoting the inviter in
//! `admin_users.rs`.

use std::time::Duration;

use axum::{
    Router,
    http::{Method, StatusCode},
};
use kalibri::{auth::throttle::LimiterClock, web::router};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::common::{
    self, CLIENT, CapturedLog, Hashing, PASSWORD, PUBLIC_URL, Reply, audit_actions, auth_state,
    burst, create_user, get_as, inventories_of, me, request, try_login,
};

const NEW_PASSWORD: &str = "a fresh long passphrase";

/// The app and the clock of its rate limits (sign-ins and the invitation page
/// share the strict limit: 10 a minute per network, 60 for the instance). The
/// helpers move it on by 6 seconds before each such call, so a test may make
/// many of them.
pub(crate) struct Instance {
    pub app: Router,
    limits: LimiterClock,
}

impl Instance {
    pub fn start(pool: &PgPool) -> Self {
        Self::with(pool, &[])
    }

    pub fn with(pool: &PgPool, extra: &[(&str, &str)]) -> Self {
        let (state, limits) = auth_state(pool.clone(), extra, Hashing::Cheap);
        Self {
            app: router(state),
            limits,
        }
    }

    pub fn tick(&self) {
        self.limits.advance(Duration::from_secs(6));
    }

    pub async fn login(&self, username: &str) -> String {
        self.tick();
        common::login(&self.app, username, PASSWORD).await
    }

    pub async fn invite(&self, session: &str, note: Option<&str>) -> Reply {
        invite_call(session, note).send(&self.app).await
    }

    /// Invites as `session` and returns the token.
    pub async fn new_token(&self, session: &str) -> String {
        token_of(&self.invite(session, None).await)
    }

    pub async fn check(&self, token: &str, ip: &str) -> Reply {
        self.tick();
        check_call(token, ip).send(&self.app).await
    }

    pub async fn accept(&self, token: &str, username: &str, ip: &str) -> Reply {
        self.tick();
        accept_call(token, username, NEW_PASSWORD, ip)
            .send(&self.app)
            .await
    }

    pub async fn list(&self, session: &str) -> Vec<Value> {
        let reply = get_as("/api/v1/admin/invitations", session)
            .send(&self.app)
            .await;
        reply.assert(StatusCode::OK);
        reply.json.as_array().unwrap().clone()
    }

    pub async fn revoke(&self, session: &str, id: &str) -> Reply {
        request(Method::DELETE, &format!("/api/v1/admin/invitations/{id}"))
            .token(session)
            .send(&self.app)
            .await
    }
}

/// An instance admin with [`PASSWORD`].
pub(crate) async fn create_admin(pool: &PgPool, name: &str) -> Uuid {
    let id = create_user(pool, name, PASSWORD).await;
    sqlx::query("UPDATE users SET is_admin = true WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    id
}

fn invite_call(session: &str, note: Option<&str>) -> common::Call {
    request(Method::POST, "/api/v1/admin/invitations")
        .token(session)
        .json(&json!({ "note": note }))
}

fn check_call(token: &str, ip: &str) -> common::Call {
    request(Method::POST, "/api/v1/invitations/check")
        .ip(ip)
        .json(&json!({ "token": token }))
}

fn accept_call(token: &str, username: &str, password: &str, ip: &str) -> common::Call {
    request(Method::POST, "/api/v1/invitations/accept")
        .ip(ip)
        .json(&json!({ "token": token, "username": username, "password": password }))
}

/// The token of a created invitation, from its link (`.../invite#<token>`).
pub(crate) fn token_of(reply: &Reply) -> String {
    reply.assert(StatusCode::CREATED);
    let link = reply.json["link"].as_str().unwrap();
    let (base, token) = link.split_once('#').unwrap();
    assert_eq!(base, format!("{PUBLIC_URL}/invite"));
    assert_eq!(token.len(), 43, "32 random bytes, base64url");
    token.to_owned()
}

/// Makes the step-up of every session older than 10 minutes.
async fn age_step_up(pool: &PgPool) {
    sqlx::query("UPDATE sessions SET authenticated_at = now() - interval '11 minutes'")
        .execute(pool)
        .await
        .unwrap();
}

async fn users(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn an_admin_invites_and_the_person_signs_up_with_a_password(pool: PgPool) {
    let admin_id = create_admin(&pool, "admin").await;
    let kalibri = Instance::start(&pool);
    let admin = kalibri.login("admin").await;

    let created = kalibri.invite(&admin, Some("  for Sam ")).await;
    let token = token_of(&created);
    assert_eq!(created.json["note"], "for Sam");
    let id = created.json["id"].as_str().unwrap().to_owned();
    // Valid for seven days, single use; only the hash is stored.
    let (stored, minutes): (Vec<u8>, i64) = sqlx::query_as(
        "SELECT token_hash, round(extract(epoch FROM expires_at - created_at) / 60)::int8
         FROM invitations",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(stored, Sha256::digest(token.as_bytes()).to_vec());
    assert_eq!(minutes, 7 * 24 * 60);

    let open = kalibri.list(&admin).await;
    assert_eq!(open.len(), 1);
    assert_eq!(open[0]["id"], id.as_str());
    assert_eq!(open[0]["note"], "for Sam");
    assert_eq!(open[0]["created_by_username"], "admin");
    assert!(open[0].get("link").is_none(), "the link is shown once only");
    assert!(!open[0].to_string().contains(&token));

    // The invitation page, signed out.
    let preview = kalibri.check(&token, "198.51.100.1").await;
    preview.assert(StatusCode::OK);
    assert_eq!(preview.json["invited_by"], "admin");
    assert!(preview.json["expires_at"].is_string());

    kalibri.tick();
    let reply = request(Method::POST, "/api/v1/invitations/accept")
        .ip("198.51.100.1")
        .json(&json!({
            "token": token,
            "username": " Sam ",
            "display_name": "Sam K.",
            "password": NEW_PASSWORD,
        }))
        .send(&kalibri.app)
        .await;
    reply.assert(StatusCode::OK);
    assert_eq!(reply.json["username"], "sam");
    assert_eq!(reply.json["display_name"], "Sam K.");
    assert_eq!(reply.json["is_admin"], false);
    assert_eq!(reply.json["must_change_password"], false);
    assert!(
        !reply
            .body
            .windows(token.len())
            .any(|w| w == token.as_bytes())
    );
    let session = reply.token().unwrap();
    me(&kalibri.app, &session).await.assert(StatusCode::OK);
    let sam: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE username = 'sam'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let (accepted_by, accepted): (Option<Uuid>, bool) = sqlx::query_as(
        "SELECT accepted_by, accepted_at IS NOT NULL FROM invitations WHERE id = $1::uuid",
    )
    .bind(&id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(accepted_by, Some(sam));
    assert!(accepted);
    // The account came with its inventory, named after it.
    assert_eq!(inventories_of(&pool, sam).await, ["Sam K."]);
    let inventory = get_as("/api/v1/inventory", &session)
        .send(&kalibri.app)
        .await;
    inventory.assert(StatusCode::OK);
    assert_eq!(inventory.json["name"], "Sam K.");
    assert_eq!(kalibri.list(&admin).await, Vec::<Value>::new());
    // A new account sees only its own account: no admin route.
    get_as("/api/v1/admin/invitations", &session)
        .send(&kalibri.app)
        .await
        .assert(StatusCode::FORBIDDEN);

    // The new account signs in like any other.
    kalibri.tick();
    try_login(&kalibri.app, "sam", NEW_PASSWORD, CLIENT)
        .await
        .assert(StatusCode::OK);

    let actions = audit_actions(&pool).await;
    for action in [
        "invitation_created",
        "invitation_accepted",
        "login_succeeded",
    ] {
        assert!(actions.iter().any(|a| a == action), "{action}: {actions:?}");
    }
    let (actor, target, details): (Option<Uuid>, String, Value) = sqlx::query_as(
        "SELECT user_id, target, details FROM audit_log WHERE action = 'invitation_accepted'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(actor, Some(sam));
    assert_eq!(target, format!("invitation:{id}"));
    assert_eq!(
        details,
        json!({ "via": "password", "invited_by": admin_id.to_string() })
    );
    // Used: the link works no more.
    let again = kalibri.check(&token, "198.51.100.2").await;
    again.assert(StatusCode::NOT_FOUND);
    assert_eq!(again.code(), "invitation_invalid");
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_new_password_account_sets_up_its_second_factor_first(pool: PgPool) {
    create_admin(&pool, "admin").await;
    let kalibri = Instance::start(&pool);
    let admin = kalibri.login("admin").await;
    let token = kalibri.new_token(&admin).await;
    // The instance setting decides; it is on by default.
    let required = Instance::with(&pool, &[("REQUIRE_SECOND_FACTOR", "")]);
    let reply = required.accept(&token, "sam", "198.51.100.1").await;
    reply.assert(StatusCode::OK);
    assert_eq!(reply.json["second_factor_setup_required"], true);
    let session = reply.token().unwrap();
    let refused = get_as("/api/v1/me/sessions", &session)
        .send(&required.app)
        .await;
    refused.assert(StatusCode::FORBIDDEN);
    assert_eq!(refused.code(), "second_factor_required");
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn used_expired_revoked_and_made_up_tokens_get_one_answer(pool: PgPool) {
    create_admin(&pool, "admin").await;
    let kalibri = Instance::start(&pool);
    let admin = kalibri.login("admin").await;

    let used = kalibri.new_token(&admin).await;
    kalibri
        .accept(&used, "first", "198.51.100.1")
        .await
        .assert(StatusCode::OK);

    let revoked = kalibri.invite(&admin, None).await;
    let revoked_id = revoked.json["id"].as_str().unwrap().to_owned();
    let revoked = token_of(&revoked);
    kalibri
        .revoke(&admin, &revoked_id)
        .await
        .assert(StatusCode::NO_CONTENT);
    // Revoked once; again, it is not found.
    kalibri
        .revoke(&admin, &revoked_id)
        .await
        .assert(StatusCode::NOT_FOUND);
    let audited: Value =
        sqlx::query_scalar("SELECT details FROM audit_log WHERE action = 'invitation_revoked'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(audited["created_by"].is_string());

    // Expired: the clock of the database is moved, nobody waits.
    let expired = kalibri.new_token(&admin).await;
    sqlx::query(
        "UPDATE invitations SET expires_at = now() - interval '1 second' WHERE token_hash = $1",
    )
    .bind(Sha256::digest(expired.as_bytes()).to_vec())
    .execute(&pool)
    .await
    .unwrap();
    // Still open one second before the end.
    let almost = kalibri.new_token(&admin).await;
    sqlx::query(
        "UPDATE invitations SET expires_at = now() + interval '1 second' WHERE token_hash = $1",
    )
    .bind(Sha256::digest(almost.as_bytes()).to_vec())
    .execute(&pool)
    .await
    .unwrap();
    kalibri
        .check(&almost, "198.51.100.9")
        .await
        .assert(StatusCode::OK);

    // Forged: the right shape, but no invitation; one character changed.
    let made_up = "A".repeat(43);
    let changed = format!(
        "{}{}",
        &almost[..42],
        if almost.ends_with('A') { "B" } else { "A" }
    );
    let malformed = "not a token";
    let mut bodies = Vec::new();
    for (n, token) in [
        used.as_str(),
        revoked.as_str(),
        expired.as_str(),
        made_up.as_str(),
        changed.as_str(),
        malformed,
        "",
    ]
    .into_iter()
    .enumerate()
    {
        let ip = format!("198.51.100.{}", 10 + n);
        let checked = kalibri.check(token, &ip).await;
        checked.assert(StatusCode::NOT_FOUND);
        assert_eq!(checked.code(), "invitation_invalid", "{token}");
        let accepted = kalibri.accept(token, &format!("user{n}"), &ip).await;
        accepted.assert(StatusCode::NOT_FOUND);
        assert!(accepted.token().is_none());
        bodies.push(checked.json.clone());
        bodies.push(accepted.json.clone());
    }
    assert!(
        bodies.windows(2).all(|pair| pair[0] == pair[1]),
        "{bodies:?}"
    );
    // No account came of it.
    assert_eq!(users(&pool).await, 2);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn refusals_are_audited_at_most_once_a_minute_per_network(pool: PgPool) {
    let kalibri = Instance::start(&pool);
    for _ in 0..3 {
        check_call(&"B".repeat(43), "198.51.100.7")
            .send(&kalibri.app)
            .await
            .assert(StatusCode::NOT_FOUND);
    }
    check_call(&"B".repeat(43), "198.51.100.8")
        .send(&kalibri.app)
        .await
        .assert(StatusCode::NOT_FOUND);
    let refused = audit_actions(&pool)
        .await
        .into_iter()
        .filter(|a| a == "invitation_refused")
        .count();
    assert_eq!(refused, 2);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_public_routes_are_strictly_rate_limited(pool: PgPool) {
    let kalibri = Instance::start(&pool);
    for _ in 0..10 {
        check_call(&"C".repeat(43), "198.51.100.9")
            .send(&kalibri.app)
            .await
            .assert(StatusCode::NOT_FOUND);
    }
    let limited = check_call(&"C".repeat(43), "198.51.100.9")
        .send(&kalibri.app)
        .await;
    limited.assert(StatusCode::TOO_MANY_REQUESTS);
    assert!(limited.headers.contains_key("retry-after"));
    accept_call(&"C".repeat(43), "someone", NEW_PASSWORD, "198.51.100.9")
        .send(&kalibri.app)
        .await
        .assert(StatusCode::TOO_MANY_REQUESTS);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn two_accepts_at_once_make_one_account(pool: PgPool) {
    create_admin(&pool, "admin").await;
    let kalibri = Instance::start(&pool);
    let admin = kalibri.login("admin").await;
    let token = kalibri.new_token(&admin).await;
    let replies = burst(
        &kalibri.app,
        vec![
            accept_call(&token, "one", NEW_PASSWORD, "198.51.100.1"),
            accept_call(&token, "two", NEW_PASSWORD, "198.51.100.2"),
        ],
    )
    .await;
    assert_eq!(common::count(&replies, StatusCode::OK), 1);
    assert_eq!(common::count(&replies, StatusCode::NOT_FOUND), 1);
    assert_eq!(users(&pool).await, 2);
    let accepted: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'invitation_accepted'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(accepted, 1);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_new_account_follows_the_rules_and_the_invitation_waits(pool: PgPool) {
    create_admin(&pool, "admin").await;
    let kalibri = Instance::start(&pool);
    let admin = kalibri.login("admin").await;
    let token = kalibri.new_token(&admin).await;
    let ip = "198.51.100.3";

    create_user(&pool, "kim", PASSWORD).await;
    let taken = kalibri.accept(&token, "KIM", ip).await;
    taken.assert(StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        taken.json["errors"],
        json!([{ "field": "username", "code": "taken" }])
    );
    // Official-sounding names are kept back (also when nobody has them).
    for name in ["ADMIN", "support", "kalibri"] {
        let reserved = kalibri.accept(&token, name, ip).await;
        reserved.assert(StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            reserved.json["errors"],
            json!([{ "field": "username", "code": "reserved" }])
        );
    }
    kalibri.tick();
    let invalid = request(Method::POST, "/api/v1/invitations/accept")
        .ip(ip)
        .json(
            &json!({ "token": token, "username": "a b", "display_name": "x".repeat(101),
                       "password": NEW_PASSWORD }),
        )
        .send(&kalibri.app)
        .await;
    invalid.assert(StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        invalid.json["errors"],
        json!([
            { "field": "username", "code": "invalid" },
            { "field": "display_name", "code": "too_long" }
        ])
    );
    kalibri.tick();
    let short = accept_call(&token, "sam", "short", ip)
        .send(&kalibri.app)
        .await;
    short.assert(StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        short.json["errors"],
        json!([{ "field": "password", "code": "too_short" }])
    );
    kalibri.tick();
    let same = accept_call(&token, "samantha.long", "samantha.long", ip)
        .send(&kalibri.app)
        .await;
    same.assert(StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        same.json["errors"],
        json!([{ "field": "password", "code": "same_as_username" }])
    );
    // Unknown fields are refused: nobody makes themselves an admin.
    kalibri.tick();
    request(Method::POST, "/api/v1/invitations/accept")
        .ip(ip)
        .json(
            &json!({ "token": token, "username": "sam", "password": NEW_PASSWORD,
                       "is_admin": true }),
        )
        .send(&kalibri.app)
        .await
        .assert(StatusCode::UNPROCESSABLE_ENTITY);
    // Still open after all that.
    kalibri
        .accept(&token, "sam", ip)
        .await
        .assert(StatusCode::OK);
    let is_admin: bool = sqlx::query_scalar("SELECT is_admin FROM users WHERE username = 'sam'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!is_admin);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn accepting_ends_the_session_the_browser_had(pool: PgPool) {
    create_admin(&pool, "admin").await;
    let kalibri = Instance::start(&pool);
    let admin = kalibri.login("admin").await;
    let token = kalibri.new_token(&admin).await;
    // The admin opens the link in their own browser and signs up someone else.
    let reply = accept_call(&token, "sam", NEW_PASSWORD, CLIENT)
        .token(&admin)
        .send(&kalibri.app)
        .await;
    reply.assert(StatusCode::OK);
    assert_ne!(reply.token().unwrap(), admin);
    me(&kalibri.app, &admin)
        .await
        .assert(StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn only_admins_invite_see_and_revoke_invitations(pool: PgPool) {
    create_admin(&pool, "admin").await;
    create_admin(&pool, "second").await;
    create_user(&pool, "user", PASSWORD).await;
    let kalibri = Instance::start(&pool);
    let admin = kalibri.login("admin").await;
    let second = kalibri.login("second").await;
    let user = kalibri.login("user").await;
    let token = kalibri.new_token(&admin).await;
    let id = kalibri.list(&admin).await[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // A user who is no admin can neither invite, nor see, nor revoke.
    let refused = kalibri.invite(&user, None).await;
    refused.assert(StatusCode::FORBIDDEN);
    assert_eq!(refused.code(), "forbidden");
    let listed = get_as("/api/v1/admin/invitations", &user)
        .send(&kalibri.app)
        .await;
    listed.assert(StatusCode::FORBIDDEN);
    assert!(!listed.body.windows(id.len()).any(|w| w == id.as_bytes()));
    kalibri
        .revoke(&user, &id)
        .await
        .assert(StatusCode::FORBIDDEN);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM invitations")
            .fetch_one(&pool)
            .await
            .unwrap(),
        1
    );
    kalibri
        .check(&token, "198.51.100.4")
        .await
        .assert(StatusCode::OK);

    // Another admin sees every admin's invitations and may revoke them.
    let seen = kalibri.list(&second).await;
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0]["created_by_username"], "admin");
    kalibri
        .revoke(&second, &id)
        .await
        .assert(StatusCode::NO_CONTENT);
    kalibri
        .check(&token, "198.51.100.5")
        .await
        .assert(StatusCode::NOT_FOUND);
    // Unknown IDs: not found.
    kalibri
        .revoke(&admin, &Uuid::now_v7().to_string())
        .await
        .assert(StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn creating_needs_the_step_up_and_has_a_limit(pool: PgPool) {
    create_admin(&pool, "admin").await;
    let kalibri = Instance::start(&pool);
    let admin = kalibri.login("admin").await;
    age_step_up(&pool).await;
    let refused = kalibri.invite(&admin, None).await;
    refused.assert(StatusCode::FORBIDDEN);
    assert_eq!(refused.code(), "step_up_required");
    // The list and revoking need none.
    kalibri.list(&admin).await;
    kalibri.tick();
    request(Method::POST, "/api/v1/me/step-up")
        .token(&admin)
        .json(&json!({ "password": PASSWORD }))
        .send(&kalibri.app)
        .await
        .assert(StatusCode::NO_CONTENT);
    let too_long = kalibri.invite(&admin, Some(&"n".repeat(101))).await;
    too_long.assert(StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        too_long.json["errors"],
        json!([{ "field": "note", "code": "too_long" }])
    );

    let mut first = None;
    for _ in 0..20 {
        let reply = kalibri.invite(&admin, None).await;
        reply.assert(StatusCode::CREATED);
        first.get_or_insert(reply.json["id"].as_str().unwrap().to_owned());
    }
    let full = kalibri.invite(&admin, None).await;
    full.assert(StatusCode::CONFLICT);
    assert_eq!(full.code(), "too_many_open_invitations");
    kalibri
        .revoke(&admin, &first.unwrap())
        .await
        .assert(StatusCode::NO_CONTENT);
    kalibri
        .invite(&admin, None)
        .await
        .assert(StatusCode::CREATED);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_token_never_reaches_a_log_the_audit_log_or_the_database(pool: PgPool) {
    let log = CapturedLog::start();
    create_admin(&pool, "admin").await;
    let kalibri = Instance::start(&pool);
    let admin = kalibri.login("admin").await;
    let token = kalibri.new_token(&admin).await;
    let wrong = format!("{}x", &token[..42]);
    kalibri
        .check(&token, "198.51.100.1")
        .await
        .assert(StatusCode::OK);
    kalibri
        .check(&wrong, "198.51.100.1")
        .await
        .assert(StatusCode::NOT_FOUND);
    let accepted = kalibri.accept(&token, "sam", "198.51.100.1").await;
    accepted.assert(StatusCode::OK);
    kalibri
        .accept(&token, "sam2", "198.51.100.1")
        .await
        .assert(StatusCode::NOT_FOUND);
    kalibri.tick();
    try_login(&kalibri.app, "sam", NEW_PASSWORD, "198.51.100.1")
        .await
        .assert(StatusCode::OK);
    // After its creation no answer holds the token: not the list, not the
    // invitation page, not the new account.
    let listed = get_as("/api/v1/admin/invitations", &admin)
        .send(&kalibri.app)
        .await;
    for reply in [&listed, &accepted] {
        let body = String::from_utf8_lossy(&reply.body);
        assert!(!body.contains(&token[..20]), "{body}");
    }
    assert!(!accepted.set_cookie().unwrap().contains(&token[..20]));

    let logs = log.text();
    drop(log);
    // The refused check is logged (the capture works).
    assert!(logs.contains("invitation refused"), "the capture works");
    for secret in [token.as_str(), wrong.as_str(), &token[..20], NEW_PASSWORD] {
        assert!(!logs.contains(secret), "a secret in the log");
    }
    // Nowhere in the database either (only its hash).
    let dump: String = sqlx::query_scalar(
        "SELECT coalesce(string_agg(t, ' '), '') FROM (
             SELECT row_to_json(i)::text AS t FROM invitations i
             UNION ALL SELECT row_to_json(a)::text FROM audit_log a
             UNION ALL SELECT row_to_json(s)::text FROM sessions s
             UNION ALL SELECT row_to_json(u)::text FROM users u) x",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!dump.contains(&token[..20]));
    assert!(!dump.contains(NEW_PASSWORD));
}
