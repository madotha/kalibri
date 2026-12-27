//! Plain HTTP at a private address (M0.14b): `PUBLIC_URL=http://<private IP>:<port>`.
//!
//! Browsers there send no `Sec-Fetch-Site`, only `Origin`, and drop a cookie
//! with `Secure` or `__Host-`. The traps of Gefuel's review: the cookie is plain,
//! no HSTS, `X-Forwarded-For` is never believed, single sign-on is refused at
//! the start, the start logs a warning; sign-in, the second factor and the
//! step-up work at exactly that address and nowhere else.

use std::process::Command;

use axum::{
    Router,
    http::{Method, StatusCode, header},
};
use kalibri::{
    auth::totp::{self, STEP_SECONDS, TotpClock},
    web::router,
};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::common::{
    CapturedLog, Hashing, PASSWORD, Reply, SECRET_KEY, auth_state, burst, config_with, count,
    create_user, credentials, request,
};

/// The made-up address of the guide and the tests.
const HOME: &str = "http://192.168.10.20:8080";
const COOKIE: &str = "kalibri_session";

fn app(pool: &PgPool, extra: &[(&str, &str)]) -> (Router, TotpClock) {
    let mut settings = vec![("PUBLIC_URL", HOME)];
    settings.extend_from_slice(extra);
    let (state, _limits) = auth_state(pool.clone(), &settings, Hashing::Cheap);
    let clock = state.auth.totp_clock.clone();
    (router(state), clock)
}

/// A request as a browser at `origin` sends it over plain HTTP: `Origin`, no
/// `Sec-Fetch-Site`, the plain cookie.
fn from(origin: &str, method: Method, path: &str, token: Option<&str>) -> crate::common::Call {
    let mut call = request(method, path)
        .no_fetch_metadata()
        .header("origin", origin);
    if let Some(token) = token {
        call = call.header("cookie", &format!("{COOKIE}={token}"));
    }
    call
}

fn post(path: &str, token: Option<&str>, body: &Value) -> crate::common::Call {
    from(HOME, Method::POST, path, token).json(body)
}

/// The `Set-Cookie` of the session cookie.
fn session_cookie(reply: &Reply) -> String {
    reply
        .headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find(|value| value.contains("kalibri_session="))
        .unwrap_or_else(|| panic!("no session cookie: {:?}", reply.headers))
        .to_owned()
}

fn token_in(reply: &Reply) -> String {
    let set = session_cookie(reply);
    let value = set.split(';').next().unwrap().split_once('=').unwrap().1;
    value.to_owned()
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_private_address_signs_in_at_exactly_that_address_with_a_plain_cookie(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let (app, _clock) = app(&pool, &[]);
    let sign_in = |origin: &'static str| {
        from(origin, Method::POST, "/api/v1/auth/login", None)
            .json(&credentials("alice", PASSWORD))
            .send(&app)
    };

    let reply = sign_in(HOME).await;
    reply.assert(StatusCode::OK);
    let token = token_in(&reply);
    assert_eq!(
        session_cookie(&reply),
        format!("{COOKIE}={token}; Path=/; Max-Age=2592000; HttpOnly; SameSite=Strict"),
        "no Secure, no __Host-: browsers would drop it over http://"
    );
    assert!(
        !reply
            .headers
            .contains_key(header::STRICT_TRANSPORT_SECURITY)
    );
    let me = from(HOME, Method::GET, "/api/v1/me", Some(&token))
        .send(&app)
        .await;
    me.assert(StatusCode::OK);
    assert!(!me.headers.contains_key(header::STRICT_TRANSPORT_SECURITY));

    // Any other address, port or scheme: refused with the code the page turns into
    // "not set up for this address".
    for other in [
        "http://192.168.10.21:8080",
        "http://192.168.10.20",
        "http://192.168.10.20:3000",
        "https://192.168.10.20:8080",
        "http://localhost:8080",
        "null",
    ] {
        let refused = sign_in(other).await;
        refused.assert(StatusCode::FORBIDDEN);
        assert_eq!(refused.code(), "cross_site", "{other}");
        assert!(refused.headers.get(header::SET_COOKIE).is_none(), "{other}");
    }
    // Neither header with the cookie: refused as everywhere.
    request(Method::POST, "/api/v1/auth/logout")
        .no_fetch_metadata()
        .header("cookie", &format!("{COOKIE}={token}"))
        .send(&app)
        .await
        .assert(StatusCode::FORBIDDEN);
    // The `__Host-` name of an https:// install is no session here.
    request(Method::GET, "/api/v1/me")
        .header("cookie", &format!("__Host-kalibri_session={token}"))
        .send(&app)
        .await
        .assert(StatusCode::UNAUTHORIZED);

    let out = post("/api/v1/auth/logout", Some(&token), &json!({}))
        .send(&app)
        .await;
    out.assert(StatusCode::NO_CONTENT);
    assert_eq!(
        session_cookie(&out),
        format!("{COOKIE}=; Path=/; Max-Age=0; HttpOnly; SameSite=Strict")
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_second_factor_and_the_step_up_work_at_a_private_address(pool: PgPool) {
    create_user(&pool, "alice", PASSWORD).await;
    let (app, clock) = app(&pool, &[]);
    let code = |secret: &str| totp::code_for_base32(secret, clock.step()).unwrap();
    let reply = post("/api/v1/auth/login", None, &credentials("alice", PASSWORD))
        .send(&app)
        .await;
    reply.assert(StatusCode::OK);
    let token = token_in(&reply);

    let setup = post("/api/v1/me/totp/setup", Some(&token), &json!({}))
        .send(&app)
        .await;
    setup.assert(StatusCode::OK);
    let secret = setup.json["secret"].as_str().unwrap().to_owned();
    let confirmed = post(
        "/api/v1/me/totp/confirm",
        Some(&token),
        &json!({ "code": code(&secret) }),
    )
    .send(&app)
    .await;
    confirmed.assert(StatusCode::OK);
    clock.advance(STEP_SECONDS);

    // Password, then code: both steps carry the plain cookie.
    let pending = post("/api/v1/auth/login", None, &credentials("alice", PASSWORD))
        .send(&app)
        .await;
    pending.assert(StatusCode::ACCEPTED);
    assert!(
        !session_cookie(&pending).contains("Secure"),
        "{}",
        session_cookie(&pending)
    );
    let signed_in = post(
        "/api/v1/auth/totp",
        Some(&token_in(&pending)),
        &json!({ "code": code(&secret) }),
    )
    .send(&app)
    .await;
    signed_in.assert(StatusCode::OK);
    clock.advance(STEP_SECONDS);
    let session = token_in(&signed_in);

    let step_up = post(
        "/api/v1/me/step-up",
        Some(&session),
        &json!({ "password": PASSWORD, "code": code(&secret) }),
    )
    .send(&app)
    .await;
    assert!(step_up.status.is_success(), "{}", step_up.json);
    // From another address the same step-up is refused before anything is checked.
    from(
        "http://192.168.10.21:8080",
        Method::POST,
        "/api/v1/me/step-up",
        Some(&session),
    )
    .json(&json!({ "password": PASSWORD, "code": "000000" }))
    .send(&app)
    .await
    .assert(StatusCode::FORBIDDEN);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn x_forwarded_for_is_ignored_even_from_a_trusted_proxy(pool: PgPool) {
    // compose.yaml trusts its `web` network by default, which is where Docker may
    // show every browser from: here that must not let a client choose its address.
    let (app, _clock) = app(&pool, &[("TRUSTED_PROXIES", "203.0.113.0/24")]);
    let calls = (0..11)
        .map(|n| {
            from(HOME, Method::POST, "/api/v1/auth/login", None)
                .json(&credentials(&format!("nobody{n}"), "x"))
                .ip("203.0.113.9")
                .header("x-forwarded-for", &format!("198.51.100.{n}"))
        })
        .collect();
    let replies = burst(&app, calls).await;
    assert_eq!(count(&replies, StatusCode::UNAUTHORIZED), 10);
    assert_eq!(count(&replies, StatusCode::TOO_MANY_REQUESTS), 1);
    let forwarded: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE ip << '198.51.100.0/24'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(forwarded, 0, "the audit log has the peer, never the header");
}

#[test]
fn the_start_warns_what_plain_http_gives_up() {
    let log = CapturedLog::start();
    config_with(&[("PUBLIC_URL", HOME), ("TRUSTED_PROXIES", "203.0.113.0/24")]).log_hints();
    let text = log.text();
    for part in [
        "PUBLIC_URL is http:// at a private address",
        "unencrypted",
        "TRUSTED_PROXIES has no effect",
        "single sign-on is off",
        HOME,
    ] {
        assert!(text.contains(part), "{part} missing in: {text}");
    }
    // Not on an https:// install.
    let log = CapturedLog::start();
    config_with(&[("PUBLIC_URL", "https://kalibri.example.org")]).log_hints();
    assert!(!log.text().contains("private address"), "{}", log.text());
}

#[test]
fn single_sign_on_is_refused_at_the_start() {
    let output = Command::new(env!("CARGO_BIN_EXE_kalibri"))
        .env_clear()
        .env("PUBLIC_URL", HOME)
        .env("DATABASE_URL", "postgres://unused@localhost/unused")
        .env("SECRET_KEY", SECRET_KEY)
        .env("OIDC_ISSUER", "https://id.example.org")
        .env("OIDC_CLIENT_ID", "kalibri")
        .env("OIDC_CLIENT_SECRET", "not-a-real-secret")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("OIDC_ISSUER"), "{stderr}");
    assert!(stderr.contains("https://"), "{stderr}");
    assert!(!stderr.contains("not-a-real-secret"), "{stderr}");
}
