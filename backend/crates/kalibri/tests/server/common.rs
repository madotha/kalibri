//! Shared helpers for API tests.
//!
//! Each test gets a fresh PostgreSQL database from `#[sqlx::test]`, created with
//! the same embedded migrator the server runs at startup.

use std::{
    collections::HashMap,
    io::Write,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Router,
    body::{Body, to_bytes},
    extract::ConnectInfo,
    http::{HeaderMap, Method, Request, StatusCode, header},
};
use kalibri::{
    auth::{
        Auth,
        password::{Hasher, MAX_CONCURRENT_HASHES, MAX_WAITING},
        throttle::{LimiterClock, Limiters},
        totp::TotpClock,
    },
    config::Config,
    web::{AppState, router},
};
use serde_json::Value;
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

/// The origin of the sign-in tests: `https://`, so the cookie is `__Host-` and `Secure`.
pub const PUBLIC_URL: &str = "https://kalibri.example.org";
pub const COOKIE: &str = "__Host-kalibri_session";
/// The address requests come from unless a test says otherwise.
pub const CLIENT: &str = "192.0.2.10";
pub const PASSWORD: &str = "correct horse battery";
/// `SECRET_KEY` of the tests: `kalibri-TEST-only-not-a-real-key` in base64.
pub const SECRET_KEY: &str = "a2FsaWJyaS1URVNULW9ubHktbm90LWEtcmVhbC1rZXk=";
/// `DATA_KEY` (the key file of the data key) of the tests:
/// `kalibri-TEST-data-key-not-a-key!` in base64.
pub const DATA_KEY: &str = "a2FsaWJyaS1URVNULWRhdGEta2V5LW5vdC1hLWtleSE=";
/// The same 32 bytes.
pub const DATA_KEY_BYTES: &[u8; 32] = b"kalibri-TEST-data-key-not-a-key!";
/// Where the TOTP clock of the sign-in tests stands (a multiple of 30 s).
pub const TOTP_START: u64 = 1_900_000_020;

pub fn config_with(extra: &[(&str, &str)]) -> Config {
    let mut env: HashMap<&str, &str> = HashMap::from([
        // Never used: tests receive their pool from `#[sqlx::test]`.
        ("DATABASE_URL", "postgres://unused@localhost/unused"),
        ("SECRET_KEY", SECRET_KEY),
        ("DATA_KEY", DATA_KEY),
    ]);
    env.extend(extra.iter().copied());
    Config::from_lookup(|name| env.get(name).map(|v| (*v).to_owned())).unwrap()
}

/// The app with the default configuration (`http://localhost:8080`).
pub fn app(pool: PgPool) -> Router {
    router(AppState::new(config_with(&[]), pool))
}

/// How the tests hash passwords.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Hashing {
    /// The cheapest Argon2id parameters: most tests sign in many times.
    Cheap,
    /// The production parameters, for the tests about the hash and the timing.
    Real,
}

pub fn hasher(hashing: Hashing) -> Hasher {
    // A password check waits for a hashing slot as long as it takes instead of
    // answering `busy` after a few seconds (that limit has its own unit test).
    let hasher = Hasher::with_limits(MAX_CONCURRENT_HASHES, MAX_WAITING, Duration::from_secs(600));
    match hashing {
        Hashing::Cheap => hasher.cheap_for_tests(),
        Hashing::Real => hasher,
    }
}

/// The state of the sign-in tests: `PUBLIC_URL` plus `extra`, the limiters on a
/// manual clock that stands still unless the test moves it (the budgets do not
/// refill while a slow test runs), the TOTP clock at [`TOTP_START`] (moved by
/// `state.auth.totp_clock.advance`), and the given hashing.
///
/// `REQUIRE_SECOND_FACTOR=off` unless `extra` says otherwise: the tests of
/// other things sign in with a password alone. The tests of the forced set-up
/// pass `("REQUIRE_SECOND_FACTOR", "")` (empty counts as unset: the instance
/// setting decides, on by default).
pub fn auth_state(
    pool: PgPool,
    extra: &[(&str, &str)],
    hashing: Hashing,
) -> (AppState, LimiterClock) {
    let mut settings = vec![("PUBLIC_URL", PUBLIC_URL), ("REQUIRE_SECOND_FACTOR", "off")];
    settings.extend_from_slice(extra);
    let config = config_with(&settings);
    let clock = LimiterClock::manual();
    let mut auth = Auth::new(&config.public_origin);
    auth.limiters = Limiters::with_clock(&clock);
    auth.hasher = hasher(hashing);
    auth.totp_clock = TotpClock::manual(TOTP_START);
    (AppState::with_auth(config, pool, auth), clock)
}

/// The app of the sign-in tests (cheap hashing, second factor not required).
pub fn auth_app(pool: PgPool) -> Router {
    router(auth_state(pool, &[], Hashing::Cheap).0)
}

pub fn auth_app_with(pool: PgPool, extra: &[(&str, &str)]) -> Router {
    router(auth_state(pool, extra, Hashing::Cheap).0)
}

pub struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub json: Value,
    /// The body as it came.
    pub body: Vec<u8>,
}

impl Reply {
    /// The `Set-Cookie` header for the session cookie, if any.
    pub fn set_cookie(&self) -> Option<String> {
        self.headers
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .find(|v| v.starts_with(&format!("{COOKIE}=")))
            .map(str::to_owned)
    }

    /// The session token the response sets (empty when it clears the cookie).
    pub fn token(&self) -> Option<String> {
        let set = self.set_cookie()?;
        let value = set.split(';').next()?.split_once('=')?.1;
        Some(value.to_owned())
    }

    pub fn code(&self) -> &str {
        self.json["code"].as_str().unwrap_or("")
    }

    #[track_caller]
    pub fn assert(&self, status: StatusCode) -> &Self {
        assert_eq!(self.status, status, "body: {}", self.json);
        self
    }

    pub fn retry_after(&self) -> u64 {
        self.headers[header::RETRY_AFTER]
            .to_str()
            .unwrap()
            .parse()
            .unwrap()
    }
}

/// A plain request without a client address (the static and health tests).
pub async fn call(app: &Router, method: Method, uri: &str) -> Reply {
    request(method, uri).without_peer().send(app).await
}

/// A request as a browser on the app's own origin would send it.
pub struct Call {
    method: Method,
    path: String,
    headers: Vec<(String, String)>,
    body: Option<Vec<u8>>,
    ip: Option<IpAddr>,
    same_origin: bool,
}

pub fn request(method: Method, path: &str) -> Call {
    Call {
        method,
        path: path.to_owned(),
        headers: Vec::new(),
        body: None,
        ip: Some(CLIENT.parse().unwrap()),
        same_origin: true,
    }
}

pub fn get_as(path: &str, token: &str) -> Call {
    request(Method::GET, path).token(token)
}

impl Call {
    pub fn json(mut self, value: &Value) -> Self {
        self.body = Some(serde_json::to_vec(value).unwrap());
        self.header("content-type", "application/json")
    }

    pub fn raw_body(mut self, content_type: Option<&str>, body: &str) -> Self {
        self.body = Some(body.as_bytes().to_vec());
        if let Some(kind) = content_type {
            self = self.header("content-type", kind);
        }
        self
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }

    pub fn token(self, token: &str) -> Self {
        let cookie = format!("{COOKIE}={token}");
        self.header("cookie", &cookie)
    }

    pub fn ip(mut self, ip: &str) -> Self {
        self.ip = Some(ip.parse().unwrap());
        self
    }

    /// No connection info, as when the router is called directly.
    pub fn without_peer(mut self) -> Self {
        self.ip = None;
        self
    }

    /// Without the `Sec-Fetch-Site: same-origin` a browser adds by itself.
    pub fn no_fetch_metadata(mut self) -> Self {
        self.same_origin = false;
        self
    }

    pub async fn send(self, app: &Router) -> Reply {
        let mut builder = Request::builder()
            .method(self.method.clone())
            .uri(&self.path);
        if self.same_origin && self.method != Method::GET && self.method != Method::HEAD {
            builder = builder.header("sec-fetch-site", "same-origin");
        }
        for (name, value) in &self.headers {
            builder = builder.header(name, value);
        }
        let mut request = builder
            .body(self.body.map_or_else(Body::empty, Body::from))
            .unwrap();
        if let Some(ip) = self.ip {
            request
                .extensions_mut()
                .insert(ConnectInfo(SocketAddr::new(ip, 40000)));
        }
        let response = app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), 1 << 22).await.unwrap();
        Reply {
            status,
            headers,
            json: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
            body: bytes.to_vec(),
        }
    }
}

/// Creates a user with a hash of `password` made with `hashing`.
pub async fn create_user_with(
    pool: &PgPool,
    username: &str,
    password: &str,
    hashing: Hashing,
) -> Uuid {
    let hash = hasher(hashing).hash(password).await.unwrap();
    sqlx::query_scalar(
        "INSERT INTO users (username, display_name, password_hash) VALUES ($1, $2, $3)
         RETURNING id",
    )
    .bind(username.to_ascii_lowercase())
    .bind(username)
    .bind(hash)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Creates a user with a cheap hash of `password`.
pub async fn create_user(pool: &PgPool, username: &str, password: &str) -> Uuid {
    create_user_with(pool, username, password, Hashing::Cheap).await
}

pub fn credentials(username: &str, password: &str) -> Value {
    serde_json::json!({ "username": username, "password": password })
}

pub fn login_call(username: &str, password: &str, ip: &str) -> Call {
    request(Method::POST, "/api/v1/auth/login")
        .ip(ip)
        .json(&credentials(username, password))
}

pub async fn try_login(app: &Router, username: &str, password: &str, ip: &str) -> Reply {
    login_call(username, password, ip).send(app).await
}

/// Signs in and returns the session token.
pub async fn login(app: &Router, username: &str, password: &str) -> String {
    let reply = try_login(app, username, password, CLIENT).await;
    reply.assert(StatusCode::OK);
    reply.token().expect("sign-in sets the session cookie")
}

pub async fn me(app: &Router, token: &str) -> Reply {
    get_as("/api/v1/me", token).send(app).await
}

/// The names of the inventories `user` owns (exactly one, by the rules).
pub async fn inventories_of(pool: &PgPool, user: Uuid) -> Vec<String> {
    sqlx::query_scalar("SELECT name FROM inventories WHERE owner_id = $1 ORDER BY id")
        .bind(user)
        .fetch_all(pool)
        .await
        .unwrap()
}

/// A signed-in user of [`TwoUsers`].
pub struct SignedIn {
    pub id: Uuid,
    pub username: &'static str,
    /// The session token.
    pub token: String,
    /// The user's own inventory.
    pub inventory: Uuid,
}

/// Two signed-in users, each with an inventory, on one app: for the test every
/// domain route gets, that the second user's IDs answer `404` to the first
/// (`concept/security-and-privacy.md` 4.2). The app is [`auth_app`] (cheap
/// hashing, second factor not required).
///
/// ```ignore
/// let TwoUsers { app, alice, bob, .. } = two_users(pool).await;
/// // ... alice creates a row through the API, then:
/// get_as(&format!("/api/v1/items/{id}"), &bob.token).send(&app).await.assert(StatusCode::NOT_FOUND);
/// ```
pub struct TwoUsers {
    pub app: Router,
    pub alice: SignedIn,
    pub bob: SignedIn,
}

pub async fn two_users(pool: PgPool) -> TwoUsers {
    let app = auth_app(pool.clone());
    let mut users = Vec::new();
    for username in ["alice", "bob"] {
        let id = create_user(&pool, username, PASSWORD).await;
        let token = login(&app, username, PASSWORD).await;
        let inventory = sqlx::query_scalar("SELECT id FROM inventories WHERE owner_id = $1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
        users.push(SignedIn {
            id,
            username,
            token,
            inventory,
        });
    }
    let bob = users.pop().unwrap();
    let alice = users.pop().unwrap();
    assert_ne!(alice.inventory, bob.inventory);
    TwoUsers { app, alice, bob }
}

pub async fn audit_actions(pool: &PgPool) -> Vec<String> {
    sqlx::query_scalar("SELECT action FROM audit_log ORDER BY at, id")
        .fetch_all(pool)
        .await
        .unwrap()
}

/// Sends all calls at once and returns the replies in order (concurrent
/// requests, as an attacker would send them).
pub async fn burst(app: &Router, calls: Vec<Call>) -> Vec<Reply> {
    let mut set = tokio::task::JoinSet::new();
    for (index, call) in calls.into_iter().enumerate() {
        let app = app.clone();
        set.spawn(async move { (index, call.send(&app).await) });
    }
    let mut replies: Vec<(usize, Reply)> = set.join_all().await;
    replies.sort_by_key(|(index, _)| *index);
    replies.into_iter().map(|(_, reply)| reply).collect()
}

/// How many replies have this status.
pub fn count(replies: &[Reply], status: StatusCode) -> usize {
    replies.iter().filter(|r| r.status == status).count()
}

thread_local! {
    /// Where the log lines of this thread go while a [`CapturedLog`] is alive.
    static CAPTURE: std::cell::RefCell<Option<Arc<Mutex<Vec<u8>>>>> =
        const { std::cell::RefCell::new(None) };
}

/// Writes to the capture of the current thread, if any; else nowhere.
struct ThreadWriter;

impl Write for ThreadWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        CAPTURE.with(|capture| {
            if let Some(buffer) = capture.borrow().as_ref() {
                buffer.lock().unwrap().extend_from_slice(buf);
            }
        });
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The log lines written on this thread while it is alive (the tests run the app
/// on the test's own thread; the hashing threads log nothing).
///
/// One global subscriber for the whole test program, at every level, installed
/// by the first capture: tracing caches per log statement whether anybody
/// listens, and a subscriber that comes and goes per test (with other tests
/// running at the same time) leaves that cache unreliable.
pub struct CapturedLog(Arc<Mutex<Vec<u8>>>);

impl CapturedLog {
    pub fn start() -> Self {
        static INSTALLED: std::sync::Once = std::sync::Once::new();
        INSTALLED.call_once(|| {
            let subscriber = tracing_subscriber::fmt()
                .with_max_level(tracing::Level::TRACE)
                .json()
                .with_writer(|| ThreadWriter)
                .finish();
            tracing::subscriber::set_global_default(subscriber).unwrap();
        });
        let buffer = Arc::new(Mutex::new(Vec::new()));
        CAPTURE.with(|capture| *capture.borrow_mut() = Some(Arc::clone(&buffer)));
        Self(buffer)
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

impl Drop for CapturedLog {
    fn drop(&mut self) {
        CAPTURE.with(|capture| *capture.borrow_mut() = None);
    }
}
