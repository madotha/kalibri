//! Single sign-on (security-and-privacy 4.1, "Decided in M0.12"), ported from
//! Gefuel, against a small identity provider that runs inside the test
//! (discovery, keys, token endpoint with PKCE and client authentication; ID
//! tokens signed with RS256). The test plays the browser and the person at the
//! provider: it starts the flow, "signs in" at the provider (which hands out a
//! code), and follows the redirect back to the callback. Like a browser, the
//! redirect back carries the flow cookie (`SameSite=Lax`) but not the session
//! cookie (`SameSite=Strict`).
//!
//! No network outside the test: the provider listens on 127.0.0.1. Token
//! times are relative to now, so nothing waits.

use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

use axum::{
    Json, Router,
    extract::{Form, State},
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use kalibri::{
    admin_cli,
    auth::{throttle::LimiterClock, totp::TotpClock},
    web::{AppState, router},
};
use openidconnect::{
    Audience, ClientId, EmptyAdditionalClaims, EndUserEmail, EndUserName, EndUserUsername,
    IssuerUrl, JsonWebKeyId, LocalizedClaim, Nonce, PrivateSigningKey, StandardClaims,
    SubjectIdentifier,
    core::{
        CoreHmacKey, CoreIdToken, CoreIdTokenClaims, CoreJsonWebKeySet, CoreJwsSigningAlgorithm,
        CoreRsaPrivateSigningKey,
    },
    url::Url,
};
use rsa::{
    RsaPrivateKey,
    pkcs1::{EncodeRsaPrivateKey, LineEnding},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    common::{
        CLIENT, COOKIE, CapturedLog, Hashing, PASSWORD, PUBLIC_URL, Reply, auth_state, create_user,
        get_as, hasher, inventories_of, login, me, request, try_login,
    },
    invitations::{create_admin, token_of},
    second_factor::{enrol, password_step},
};

const CLIENT_ID: &str = "kalibri-test";
const CLIENT_SECRET: &str = "test-client-secret"; // repo-check: allow (test provider)
const FLOW_COOKIE: &str = "__Host-kalibri_oidc";

// --- The test identity provider ---------------------------------------------

/// Two RSA keys (PEM), made once per test run: the second one is for key rotation.
fn key_pems() -> &'static [String; 2] {
    static KEYS: OnceLock<[String; 2]> = OnceLock::new();
    KEYS.get_or_init(|| {
        let make = || {
            RsaPrivateKey::new(&mut rsa::rand_core::OsRng, 2048)
                .unwrap()
                .to_pkcs1_pem(LineEnding::LF)
                .unwrap()
                .to_string()
        };
        [make(), make()]
    })
}

fn signing_key(index: usize) -> CoreRsaPrivateSigningKey {
    CoreRsaPrivateSigningKey::from_pem(
        &key_pems()[index],
        Some(JsonWebKeyId::new(format!("key-{index}"))),
    )
    .unwrap()
}

/// How the provider bends the ID token for a test.
#[derive(Clone, Default)]
struct Tweak {
    nonce: Option<String>,
    expired: bool,
    /// Instead of just our client ID.
    audiences: Option<Vec<String>>,
    azp: Option<String>,
    /// Instead of the provider's issuer.
    issuer: Option<String>,
    email: Option<String>,
    username: Option<String>,
    /// The person's name (`name`).
    name: Option<String>,
    auth_time: AuthTime,
    alg: Alg,
}

/// The ID token's `auth_time`.
#[derive(Clone, Copy, Default)]
enum AuthTime {
    /// The person signed in at the provider just now.
    #[default]
    Now,
    /// A silent sign-in: the provider's session is this many seconds old
    /// (negative: in the future).
    Ago(i64),
    Missing,
}

#[derive(Clone, Copy, Default)]
enum Alg {
    #[default]
    Rs256,
    /// Signed with the client secret.
    Hs256,
    /// Not signed at all.
    None,
}

struct Grant {
    subject: String,
    nonce: String,
    challenge: String,
    redirect_uri: String,
    tweak: Tweak,
}

#[allow(clippy::struct_excessive_bools)] // switches of the test provider
struct ProviderState {
    issuer: String,
    /// Index of the key that signs; the keys published in the JWKS.
    signing: usize,
    published: Vec<usize>,
    grants: HashMap<String, Grant>,
    /// Discovery and keys answer.
    up: bool,
    /// The token endpoint answers.
    token_up: bool,
    discoveries: usize,
    /// Says in its discovery document that it always sends `iss` (RFC 9207).
    iss_parameter: bool,
    /// Answers with keys larger than the app reads.
    huge_jwks: bool,
    /// Every code, verifier and token it handed out or received: none of them
    /// may show up in a log line, an answer or the database.
    secrets: Vec<String>,
}

#[derive(Clone)]
struct Provider {
    url: String,
    state: Arc<Mutex<ProviderState>>,
}

impl Provider {
    async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr: SocketAddr = listener.local_addr().unwrap();
        let url = format!("http://127.0.0.1:{}", addr.port());
        let state = Arc::new(Mutex::new(ProviderState {
            issuer: url.clone(),
            signing: 0,
            published: vec![0],
            grants: HashMap::new(),
            up: true,
            token_up: true,
            discoveries: 0,
            iss_parameter: false,
            huge_jwks: false,
            secrets: Vec::new(),
        }));
        let router = Router::new()
            .route("/.well-known/openid-configuration", get(discovery))
            .route("/jwks", get(jwks))
            .route("/token", post(token))
            .with_state(state.clone());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        Self { url, state }
    }

    fn set_up(&self, up: bool) {
        self.state.lock().unwrap().up = up;
    }

    /// The person signs in at the provider as `subject`: the provider checks
    /// the authorization request and hands out a code for the redirect back.
    fn authorize(&self, request: &Authorization, subject: &str, tweak: Tweak) -> String {
        assert_eq!(request.param("response_type"), "code");
        assert_eq!(request.param("client_id"), CLIENT_ID);
        assert_eq!(request.param("code_challenge_method"), "S256");
        let scope = request.param("scope");
        let scopes: Vec<&str> = scope.split(' ').collect();
        assert!(scopes.contains(&"openid"), "{scopes:?}");
        assert_eq!(
            request.param("redirect_uri"),
            format!("{PUBLIC_URL}/api/v1/auth/oidc/callback")
        );
        let code = Uuid::now_v7().to_string();
        let mut state = self.state.lock().unwrap();
        state.secrets.push(code.clone());
        state.secrets.push(request.param("state"));
        state.secrets.push(request.param("nonce"));
        state.grants.insert(
            code.clone(),
            Grant {
                subject: subject.to_owned(),
                nonce: request.param("nonce"),
                challenge: request.param("code_challenge"),
                redirect_uri: request.param("redirect_uri"),
                tweak,
            },
        );
        code
    }

    fn discoveries(&self) -> usize {
        self.state.lock().unwrap().discoveries
    }

    fn secrets(&self) -> Vec<String> {
        self.state.lock().unwrap().secrets.clone()
    }
}

type Shared = State<Arc<Mutex<ProviderState>>>;

async fn discovery(State(state): Shared) -> Response {
    let mut state = state.lock().unwrap();
    if !state.up {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    state.discoveries += 1;
    let issuer = state.issuer.clone();
    Json(json!({
        "authorization_response_iss_parameter_supported": state.iss_parameter,
        "issuer": issuer,
        "authorization_endpoint": format!("{issuer}/authorize"),
        "token_endpoint": format!("{issuer}/token"),
        "jwks_uri": format!("{issuer}/jwks"),
        "response_types_supported": ["code"],
        "subject_types_supported": ["public"],
        "id_token_signing_alg_values_supported": ["RS256"],
        "token_endpoint_auth_methods_supported": ["client_secret_basic"],
        "code_challenge_methods_supported": ["S256"],
        "scopes_supported": ["openid", "profile", "email"],
    }))
    .into_response()
}

async fn jwks(State(state): Shared) -> Response {
    let state = state.lock().unwrap();
    if !state.up {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    if state.huge_jwks {
        return "x".repeat(2 * 1024 * 1024).into_response();
    }
    let keys = state
        .published
        .iter()
        .map(|index| signing_key(*index).as_verification_key())
        .collect();
    Json(CoreJsonWebKeySet::new(keys)).into_response()
}

#[derive(Deserialize)]
struct TokenRequest {
    grant_type: String,
    code: String,
    redirect_uri: String,
    code_verifier: String,
}

async fn token(
    State(state): Shared,
    headers: HeaderMap,
    Form(form): Form<TokenRequest>,
) -> Response {
    let mut state = state.lock().unwrap();
    state.secrets.push(form.code_verifier.clone());
    if !state.token_up {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    // client_secret_basic: "Basic base64(client_id:client_secret)".
    let expected = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("{CLIENT_ID}:{CLIENT_SECRET}"))
    );
    if headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        != Some(&expected)
    {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "invalid_client" })),
        )
            .into_response();
    }
    let invalid_grant = || {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid_grant" })),
        )
            .into_response()
    };
    if form.grant_type != "authorization_code" {
        return invalid_grant();
    }
    // A code works once.
    let Some(grant) = state.grants.remove(&form.code) else {
        return invalid_grant();
    };
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(form.code_verifier.as_bytes()));
    if challenge != grant.challenge || form.redirect_uri != grant.redirect_uri {
        return invalid_grant();
    }
    let id_token = id_token(&state.issuer, state.signing, &grant);
    let access_token = Uuid::now_v7().to_string();
    state.secrets.push(id_token.clone());
    state.secrets.push(access_token.clone());
    Json(json!({
        "access_token": access_token,
        "token_type": "Bearer",
        "expires_in": 300,
        "id_token": id_token,
    }))
    .into_response()
}

/// The ID token for a grant, bent as the test asked.
fn id_token(provider_issuer: &str, signing: usize, grant: &Grant) -> String {
    let now = chrono::Utc::now();
    let (issued, expires) = if grant.tweak.expired {
        (
            now - chrono::Duration::hours(2),
            now - chrono::Duration::hours(1),
        )
    } else {
        (now, now + chrono::Duration::minutes(5))
    };
    let tweak = &grant.tweak;
    let mut standard = StandardClaims::new(SubjectIdentifier::new(grant.subject.clone()));
    if let Some(email) = &tweak.email {
        standard = standard.set_email(Some(EndUserEmail::new(email.clone())));
    }
    if let Some(username) = &tweak.username {
        standard = standard.set_preferred_username(Some(EndUserUsername::new(username.clone())));
    }
    if let Some(name) = &tweak.name {
        let mut claim = LocalizedClaim::new();
        claim.insert(None, EndUserName::new(name.clone()));
        standard = standard.set_name(Some(claim));
    }
    let audiences = tweak
        .audiences
        .clone()
        .unwrap_or_else(|| vec![CLIENT_ID.to_owned()]);
    let claims = CoreIdTokenClaims::new(
        IssuerUrl::new(
            tweak
                .issuer
                .clone()
                .unwrap_or_else(|| provider_issuer.to_owned()),
        )
        .unwrap(),
        audiences.into_iter().map(Audience::new).collect(),
        expires,
        issued,
        standard,
        EmptyAdditionalClaims {},
    )
    .set_nonce(Some(Nonce::new(
        tweak.nonce.clone().unwrap_or_else(|| grant.nonce.clone()),
    )))
    .set_authorized_party(tweak.azp.clone().map(ClientId::new))
    .set_auth_time(match tweak.auth_time {
        AuthTime::Now => Some(now),
        AuthTime::Ago(seconds) => Some(now - chrono::Duration::seconds(seconds)),
        AuthTime::Missing => None,
    });
    match tweak.alg {
        Alg::Rs256 => CoreIdToken::new(
            claims,
            &signing_key(signing),
            CoreJwsSigningAlgorithm::RsaSsaPkcs1V15Sha256,
            None,
            None,
        )
        .unwrap()
        .to_string(),
        Alg::Hs256 => CoreIdToken::new(
            claims,
            &CoreHmacKey::new(CLIENT_SECRET.as_bytes()),
            CoreJwsSigningAlgorithm::HmacSha256,
            None,
            None,
        )
        .unwrap()
        .to_string(),
        Alg::None => format!(
            "{}.{}.",
            URL_SAFE_NO_PAD.encode(br#"{"alg":"none","typ":"JWT"}"#),
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims).unwrap())
        ),
    }
}

// --- The browser's side -------------------------------------------------------

/// The authorization request the app sent the browser to.
struct Authorization {
    url: Url,
    /// The flow cookie the answer set.
    flow_cookie: String,
}

impl Authorization {
    fn param(&self, name: &str) -> String {
        self.url
            .query_pairs()
            .find(|(key, _)| key == name)
            .map_or_else(String::new, |(_, value)| value.into_owned())
    }
}

fn cookie_value(reply: &Reply, name: &str) -> Option<String> {
    reply
        .headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|v| v.starts_with(&format!("{name}=")))
        .and_then(|v| v.split(';').next())
        .and_then(|pair| pair.split_once('='))
        .map(|(_, value)| value.to_owned())
}

/// The app with single sign-on, its provider, and the clock of the rate
/// limits (a start counts like a sign-in: 10 a minute per network). Every
/// helper below moves that clock on by 6 seconds before it starts a flow or
/// signs in with a password, so a test may run many flows.
struct Sso {
    app: Router,
    provider: Provider,
    limits: LimiterClock,
    totp: TotpClock,
}

fn oidc_settings(provider: &Provider) -> Vec<(&'static str, String)> {
    vec![
        ("OIDC_ISSUER", provider.url.clone()),
        ("OIDC_CLIENT_ID", CLIENT_ID.to_owned()),
        ("OIDC_CLIENT_SECRET", CLIENT_SECRET.to_owned()),
        ("OIDC_NAME", "Test-ID".to_owned()),
        ("OIDC_SIGNUP", "invited".to_owned()),
    ]
}

impl Sso {
    async fn start(pool: &PgPool) -> Self {
        Self::start_with(pool, &[]).await
    }

    async fn start_with(pool: &PgPool, extra: &[(&str, &str)]) -> Self {
        let provider = Provider::start().await;
        Self::for_provider(pool, provider, extra)
    }

    /// Another app (another instance, a fresh discovery cache) for the same provider.
    fn for_provider(pool: &PgPool, provider: Provider, extra: &[(&str, &str)]) -> Self {
        let settings = oidc_settings(&provider);
        let mut pairs: Vec<(&str, &str)> = settings.iter().map(|(k, v)| (*k, v.as_str())).collect();
        pairs.extend_from_slice(extra);
        let (state, limits): (AppState, _) = auth_state(pool.clone(), &pairs, Hashing::Cheap);
        let totp = state.auth.totp_clock.clone();
        Self {
            app: router(state),
            provider,
            limits,
            totp,
        }
    }

    fn tick(&self) {
        self.limits.advance(Duration::from_secs(6));
    }

    async fn login(&self, username: &str) -> String {
        self.tick();
        login(&self.app, username, PASSWORD).await
    }

    async fn try_login(&self, username: &str, password: &str) -> Reply {
        self.tick();
        try_login(&self.app, username, password, CLIENT).await
    }

    /// Reads the answer of a start.
    fn authorization(&self, reply: &Reply) -> Authorization {
        reply.assert(StatusCode::OK);
        let url = Url::parse(reply.json["authorization_url"].as_str().unwrap()).unwrap();
        assert!(
            url.as_str()
                .starts_with(&format!("{}/authorize?", self.provider.url))
        );
        let set = reply
            .headers
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .find(|v| v.starts_with(FLOW_COOKIE))
            .unwrap()
            .to_owned();
        assert!(set.contains("HttpOnly") && set.contains("SameSite=Lax") && set.contains("Secure"));
        assert!(set.contains("Max-Age=600"));
        Authorization {
            url,
            flow_cookie: cookie_value(reply, FLOW_COOKIE).unwrap(),
        }
    }

    /// `POST /auth/oidc/start`, from a browser with the session `session`, if any.
    async fn start_login_from(&self, session: Option<&str>) -> Authorization {
        self.tick();
        let mut call = request(Method::POST, "/api/v1/auth/oidc/start");
        if let Some(token) = session {
            call = call.token(token);
        }
        let reply = call.send(&self.app).await;
        self.authorization(&reply)
    }

    async fn start_login(&self) -> Authorization {
        self.start_login_from(None).await
    }

    async fn start_flow(&self, path: &str, session: &str, body: &Value) -> Reply {
        self.tick();
        request(Method::POST, path)
            .token(session)
            .json(body)
            .send(&self.app)
            .await
    }

    async fn start_link(&self, session: &str) -> Authorization {
        let reply = self
            .start_flow("/api/v1/me/oidc/link", session, &json!({}))
            .await;
        self.authorization(&reply)
    }

    async fn start_step_up(&self, session: &str) -> Authorization {
        let reply = self
            .start_flow("/api/v1/me/oidc/step-up", session, &json!({}))
            .await;
        self.authorization(&reply)
    }

    /// The provider's redirect back, as the browser follows it: a cross-site
    /// top-level navigation with the flow cookie and without the session
    /// cookie (`SameSite=Strict` does not come along).
    async fn callback(&self, query: &str, flow_cookie: Option<&str>) -> Reply {
        let mut call = request(Method::GET, &format!("/api/v1/auth/oidc/callback?{query}"))
            .header("sec-fetch-site", "cross-site")
            .header("sec-fetch-mode", "navigate");
        if let Some(flow) = flow_cookie {
            call = call.header("cookie", &format!("{FLOW_COOKIE}={flow}"));
        }
        call.send(&self.app).await
    }

    /// Signs in at the provider as `subject` and follows the redirect back.
    async fn finish(&self, auth: &Authorization, subject: &str, tweak: Tweak) -> Reply {
        let code = self.provider.authorize(auth, subject, tweak);
        self.callback(&query(&code, &auth.param("state")), Some(&auth.flow_cookie))
            .await
    }

    async fn sign_in_as(&self, subject: &str, tweak: Tweak) -> Reply {
        let auth = self.start_login().await;
        self.finish(&auth, subject, tweak).await
    }

    /// Links `subject` to the session's account (its step-up must be fresh);
    /// returns the token of the session that replaced it.
    async fn link(&self, session: &str, subject: &str) -> String {
        let auth = self.start_link(session).await;
        let reply = self.finish(&auth, subject, Tweak::default()).await;
        assert_redirect(&reply, "/security?oidc=linked");
        reply.token().expect("linking replaces the session")
    }
}

fn query(code: &str, state: &str) -> String {
    let mut url = Url::parse("https://x.invalid/").unwrap();
    url.query_pairs_mut()
        .append_pair("code", code)
        .append_pair("state", state);
    url.query().unwrap().to_owned()
}

fn url_encode(value: &str) -> String {
    let mut url = Url::parse("https://x.invalid/").unwrap();
    url.query_pairs_mut().append_pair("v", value);
    url.query().unwrap().trim_start_matches("v=").to_owned()
}

#[track_caller]
fn assert_redirect(reply: &Reply, path: &str) {
    reply.assert(StatusCode::SEE_OTHER);
    assert_eq!(
        reply
            .headers
            .get(header::LOCATION)
            .unwrap()
            .to_str()
            .unwrap(),
        format!("{PUBLIC_URL}{path}")
    );
    assert_eq!(
        reply.headers.get(header::CACHE_CONTROL).unwrap(),
        "no-store"
    );
    // The flow cookie is always removed.
    assert_eq!(cookie_value(reply, FLOW_COOKIE).as_deref(), Some(""));
}

async fn sessions_of(pool: &PgPool, user: Uuid) -> Vec<(String, String)> {
    sqlx::query_as("SELECT state, auth_method FROM sessions WHERE user_id = $1 ORDER BY created_at")
        .bind(user)
        .fetch_all(pool)
        .await
        .unwrap()
}

/// Makes the step-up of every session older than 10 minutes.
async fn age_step_up(pool: &PgPool) {
    sqlx::query("UPDATE sessions SET authenticated_at = now() - interval '11 minutes'")
        .execute(pool)
        .await
        .unwrap();
}

async fn fresh_step_up(pool: &PgPool) {
    sqlx::query("UPDATE sessions SET authenticated_at = now()")
        .execute(pool)
        .await
        .unwrap();
}

async fn make_admin(pool: &PgPool, user: Uuid) {
    sqlx::query("UPDATE users SET is_admin = true WHERE id = $1")
        .bind(user)
        .execute(pool)
        .await
        .unwrap();
}

async fn count(pool: &PgPool, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

async fn audit_details(pool: &PgPool, action: &str) -> Vec<Value> {
    sqlx::query_scalar("SELECT details FROM audit_log WHERE action = $1 ORDER BY at, id")
        .bind(action)
        .fetch_all(pool)
        .await
        .unwrap()
}

/// Whether the session's step-up is fresh: starting a link needs it (and
/// changes nothing by itself).
async fn has_step_up(sso: &Sso, token: &str) -> bool {
    let reply = sso
        .start_flow("/api/v1/me/oidc/link", token, &json!({}))
        .await;
    match reply.status {
        StatusCode::OK => true,
        StatusCode::FORBIDDEN => {
            assert_eq!(reply.code(), "step_up_required");
            false
        }
        other => panic!("unexpected {other}"),
    }
}

async fn set_password_login(sso: &Sso, token: &str, body: &Value) -> Reply {
    request(Method::PUT, "/api/v1/admin/instance/password-login")
        .token(token)
        .json(body)
        .send(&sso.app)
        .await
}

// --- Tests ------------------------------------------------------------------

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn without_the_settings_single_sign_on_is_off(pool: PgPool) {
    let (state, _) = auth_state(pool.clone(), &[], Hashing::Cheap);
    let app = router(state);
    let options = request(Method::GET, "/api/v1/auth/options")
        .send(&app)
        .await;
    options.assert(StatusCode::OK);
    assert_eq!(
        options.json,
        json!({ "oidc_enabled": false, "oidc_name": null, "password_login": "all" })
    );
    request(Method::POST, "/api/v1/auth/oidc/start")
        .send(&app)
        .await
        .assert(StatusCode::NOT_FOUND);
    request(Method::GET, "/api/v1/auth/oidc/callback?code=x&state=y")
        .header("cookie", &format!("{FLOW_COOKIE}=z"))
        .send(&app)
        .await
        .assert(StatusCode::NOT_FOUND);
    create_user(&pool, "ada", PASSWORD).await;
    let session = login(&app, "ada", PASSWORD).await;
    let status = get_as("/api/v1/me/oidc", &session).send(&app).await;
    status.assert(StatusCode::OK);
    assert_eq!(status.json["enabled"], json!(false));
    for path in ["/api/v1/me/oidc/link", "/api/v1/me/oidc/step-up"] {
        request(Method::POST, path)
            .token(&session)
            .json(&json!({}))
            .send(&app)
            .await
            .assert(StatusCode::NOT_FOUND);
    }
    // No sign-up through a provider either (M0.13).
    let reply = request(Method::POST, "/api/v1/invitations/accept/oidc")
        .json(&json!({ "token": "x", "username": "nina" }))
        .send(&app)
        .await;
    reply.assert(StatusCode::NOT_FOUND);
    assert_eq!(reply.code(), "not_found");
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_whole_flow_signs_in_without_the_second_factor_and_ends_the_old_session(pool: PgPool) {
    // The instance requires a second factor (the default).
    let sso = Sso::start_with(&pool, &[("REQUIRE_SECOND_FACTOR", "")]).await;
    let options = request(Method::GET, "/api/v1/auth/options")
        .send(&sso.app)
        .await;
    assert_eq!(
        options.json,
        json!({ "oidc_enabled": true, "oidc_name": "Test-ID", "password_login": "all" })
    );
    // Discovery on first use, not at the start.
    assert_eq!(sso.provider.discoveries(), 0);

    let user = create_user(&pool, "dana", PASSWORD).await;
    let session = sso.login("dana").await;
    // A password account sets up its second factor before it can link.
    let reply = sso
        .start_flow("/api/v1/me/oidc/link", &session, &json!({}))
        .await;
    assert_eq!(reply.code(), "second_factor_required");
    enrol(&sso.app, &sso.totp, &session).await;
    let session = sso.link(&session, "subject-dana").await;
    me(&sso.app, &session).await.assert(StatusCode::OK);

    // A session already in the browser (here a password step waiting for its
    // code) does not carry over: the sign-in ends it.
    sso.tick();
    let planted = password_step(&sso.app, "dana").await;
    let auth = sso.start_login_from(Some(&planted)).await;
    let reply = sso.finish(&auth, "subject-dana", Tweak::default()).await;
    assert_redirect(&reply, "/");
    let token = reply.token().unwrap();
    assert!(
        reply
            .set_cookie()
            .unwrap()
            .contains("HttpOnly; SameSite=Strict; Secure")
    );
    // No code step: the session is signed in at once.
    let account = me(&sso.app, &token).await;
    account.assert(StatusCode::OK);
    assert_eq!(account.json["username"], json!("dana"));
    let sessions = get_as("/api/v1/me/sessions", &token).send(&sso.app).await;
    assert_eq!(sessions.json[0]["auth_method"], json!("oidc"));
    assert_eq!(
        sessions_of(&pool, user).await,
        [
            ("active".to_owned(), "password".to_owned()),
            ("active".to_owned(), "oidc".to_owned())
        ]
    );
    assert_eq!(
        audit_details(&pool, "login_succeeded").await.last(),
        Some(&json!({ "method": "oidc" }))
    );
    let last_login: Option<time::OffsetDateTime> =
        sqlx::query_scalar("SELECT last_login_at FROM auth_identities WHERE user_id = $1")
            .bind(user)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(last_login.is_some());
    // A fresh sign-in at the provider counts as step-up.
    assert!(has_step_up(&sso, &token).await);
    // The discovery document is cached; nothing is left of the flows.
    assert_eq!(sso.provider.discoveries(), 1);

    // The provider owns the second factor of its sign-ins: an account without
    // Kalibri's second factor is not sent to set it up.
    let erin = create_user(&pool, "erin", PASSWORD).await;
    sqlx::query(
        "INSERT INTO auth_identities (user_id, issuer, subject) VALUES ($1, $2, 'subject-erin')",
    )
    .bind(erin)
    .bind(&sso.provider.url)
    .execute(&pool)
    .await
    .unwrap();
    let reply = sso.sign_in_as("subject-erin", Tweak::default()).await;
    let token = reply.token().unwrap();
    let account = me(&sso.app, &token).await;
    assert_eq!(account.json["second_factor_setup_required"], json!(false));
    get_as("/api/v1/me/sessions", &token)
        .send(&sso.app)
        .await
        .assert(StatusCode::OK);
    // Its password sign-in still must set it up.
    let password = sso.login("erin").await;
    assert_eq!(
        me(&sso.app, &password).await.json["second_factor_setup_required"],
        json!(true)
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn an_identity_never_signs_in_by_email_or_name(pool: PgPool) {
    let sso = Sso::start(&pool).await;
    let user = create_user(&pool, "erin", PASSWORD).await;
    sqlx::query("UPDATE users SET email = 'erin@example.org' WHERE id = $1")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    // The provider vouches for the same e-mail and username, and the subject
    // is the username: still nobody's identity.
    let tweak = Tweak {
        email: Some("erin@example.org".to_owned()),
        username: Some("erin".to_owned()),
        ..Tweak::default()
    };
    let reply = sso.sign_in_as("erin", tweak).await;
    assert_redirect(&reply, "/login?oidc_error=not_linked");
    assert!(reply.token().is_none());
    assert_eq!(sessions_of(&pool, user).await, []);
    assert_eq!(
        audit_details(&pool, "oidc_login_failed").await,
        [json!({ "reason": "not_linked" })]
    );

    // A linked identity shows its label; another subject with the same label
    // is still nobody's.
    let session = sso.login("erin").await;
    let auth = sso.start_link(&session).await;
    let reply = sso
        .finish(
            &auth,
            "subject-erin",
            Tweak {
                username: Some("erin@id".to_owned()),
                ..Tweak::default()
            },
        )
        .await;
    let session = reply.token().unwrap();
    let status = get_as("/api/v1/me/oidc", &session).send(&sso.app).await;
    assert_eq!(
        status.json["identities"][0]["display_label"],
        json!("erin@id")
    );
    let reply = sso
        .sign_in_as(
            "another-subject",
            Tweak {
                username: Some("erin@id".to_owned()),
                email: Some("erin@example.org".to_owned()),
                ..Tweak::default()
            },
        )
        .await;
    assert_redirect(&reply, "/login?oidc_error=not_linked");
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn without_an_invitation_the_provider_signs_nobody_up(pool: PgPool) {
    // OIDC_SIGNUP=invited (the only mode): an identity linked to nobody gets
    // no account; invitations (M0.13) are the only way in.
    let sso = Sso::start(&pool).await;
    for subject in ["new-person", "admin"] {
        let reply = sso
            .sign_in_as(
                subject,
                Tweak {
                    username: Some(subject.to_owned()),
                    ..Tweak::default()
                },
            )
            .await;
        assert_redirect(&reply, "/login?oidc_error=not_linked");
        assert!(reply.token().is_none());
    }
    assert_eq!(count(&pool, "SELECT count(*) FROM users").await, 0);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM auth_identities").await,
        0
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM sessions").await, 0);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_state_must_belong_to_this_browser_and_works_once(pool: PgPool) {
    let sso = Sso::start(&pool).await;
    let user = create_user(&pool, "finn", PASSWORD).await;
    let session = sso.login("finn").await;
    sso.link(&session, "subject-finn").await;

    let auth = sso.start_login().await;
    let code = sso
        .provider
        .authorize(&auth, "subject-finn", Tweak::default());
    let state = auth.param("state");
    // A wrong state.
    let reply = sso
        .callback(&query(&code, "not-the-state"), Some(&auth.flow_cookie))
        .await;
    assert_redirect(&reply, "/login?oidc_error=invalid_state");
    // No flow cookie (a callback link sent to someone else's browser).
    let reply = sso.callback(&query(&code, &state), None).await;
    assert_redirect(&reply, "/login?oidc_error=invalid_state");
    // The flow cookie of another browser.
    let other = sso.start_login().await;
    let reply = sso
        .callback(&query(&code, &state), Some(&other.flow_cookie))
        .await;
    assert_redirect(&reply, "/login?oidc_error=invalid_state");
    // None of these used the flow up: the right browser still signs in.
    let reply = sso
        .callback(&query(&code, &state), Some(&auth.flow_cookie))
        .await;
    assert_redirect(&reply, "/");
    // Once.
    let replay = sso
        .callback(&query(&code, &state), Some(&auth.flow_cookie))
        .await;
    assert_redirect(&replay, "/login?oidc_error=invalid_state");
    assert!(replay.token().is_none());
    // An error from the provider (the person cancelled).
    let auth = sso.start_login().await;
    let reply = sso
        .callback(
            &format!("error=access_denied&state={}", auth.param("state")),
            Some(&auth.flow_cookie),
        )
        .await;
    assert_redirect(&reply, "/login?oidc_error=denied");
    // Nothing to sign in with at all.
    let reply = sso.callback("", None).await;
    assert_redirect(&reply, "/login?oidc_error=invalid_state");
    // A flow is over after its 10 minutes.
    let auth = sso.start_login().await;
    sqlx::query("UPDATE login_flows SET expires_at = now() - interval '1 second'")
        .execute(&pool)
        .await
        .unwrap();
    let reply = sso.finish(&auth, "subject-finn", Tweak::default()).await;
    assert_redirect(&reply, "/login?oidc_error=invalid_state");
    assert_eq!(sessions_of(&pool, user).await.len(), 2);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_id_token_is_checked(pool: PgPool) {
    let sso = Sso::start(&pool).await;
    let user = create_user(&pool, "gail", PASSWORD).await;
    let session = sso.login("gail").await;
    sso.link(&session, "subject-gail").await;
    let sessions_before = sessions_of(&pool, user).await.len();
    for (case, tweak) in [
        (
            "wrong nonce",
            Tweak {
                nonce: Some("a-nonce-from-another-sign-in".to_owned()),
                ..Tweak::default()
            },
        ),
        (
            "expired",
            Tweak {
                expired: true,
                ..Tweak::default()
            },
        ),
        (
            "wrong audience",
            Tweak {
                audiences: Some(vec!["another-client".to_owned()]),
                ..Tweak::default()
            },
        ),
        (
            "another audience next to ours",
            Tweak {
                audiences: Some(vec![CLIENT_ID.to_owned(), "another-client".to_owned()]),
                azp: Some(CLIENT_ID.to_owned()),
                ..Tweak::default()
            },
        ),
        (
            "wrong authorized party",
            Tweak {
                azp: Some("another-client".to_owned()),
                ..Tweak::default()
            },
        ),
        (
            "wrong issuer claim",
            Tweak {
                issuer: Some("https://id.example.org".to_owned()),
                ..Tweak::default()
            },
        ),
        (
            "not signed (alg none)",
            Tweak {
                alg: Alg::None,
                ..Tweak::default()
            },
        ),
        (
            "signed with the client secret (HS256)",
            Tweak {
                alg: Alg::Hs256,
                ..Tweak::default()
            },
        ),
    ] {
        let reply = sso.sign_in_as("subject-gail", tweak).await;
        assert_eq!(
            reply
                .headers
                .get(header::LOCATION)
                .unwrap()
                .to_str()
                .unwrap(),
            format!("{PUBLIC_URL}/login?oidc_error=failed"),
            "{case}"
        );
        assert!(reply.token().is_none(), "{case}");
    }
    // A wrong PKCE verifier: the provider refuses the code.
    let auth = sso.start_login().await;
    let code = sso
        .provider
        .authorize(&auth, "subject-gail", Tweak::default());
    sso.provider
        .state
        .lock()
        .unwrap()
        .grants
        .get_mut(&code)
        .unwrap()
        .challenge = "not-the-challenge".to_owned();
    let reply = sso
        .callback(&query(&code, &auth.param("state")), Some(&auth.flow_cookie))
        .await;
    assert_redirect(&reply, "/login?oidc_error=failed");
    // A token signed with a key the provider never published.
    {
        let mut state = sso.provider.state.lock().unwrap();
        state.signing = 1;
        state.published = vec![0];
    }
    let reply = sso.sign_in_as("subject-gail", Tweak::default()).await;
    assert_redirect(&reply, "/login?oidc_error=failed");
    assert_eq!(sessions_of(&pool, user).await.len(), sessions_before);
    // Every refusal is audited with its reason only.
    assert!(
        audit_details(&pool, "oidc_login_failed")
            .await
            .iter()
            .all(|detail| *detail == json!({ "reason": "failed" }))
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn rotated_keys_are_fetched_again(pool: PgPool) {
    let sso = Sso::start(&pool).await;
    create_user(&pool, "hana", PASSWORD).await;
    let session = sso.login("hana").await;
    sso.link(&session, "subject-hana").await;
    assert_eq!(sso.provider.discoveries(), 1);
    // The provider moves to a new key (the old one is gone from its JWKS).
    {
        let mut state = sso.provider.state.lock().unwrap();
        state.signing = 1;
        state.published = vec![1];
    }
    let reply = sso.sign_in_as("subject-hana", Tweak::default()).await;
    assert_redirect(&reply, "/");
    assert_eq!(sso.provider.discoveries(), 2);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_answer_and_the_account_are_checked(pool: PgPool) {
    let sso = Sso::start(&pool).await;
    let user = create_user(&pool, "tess", PASSWORD).await;
    let session = sso.login("tess").await;
    sso.link(&session, "subject-tess").await;

    // RFC 9207: an iss in the answer that is not the provider's.
    let auth = sso.start_login().await;
    let code = sso
        .provider
        .authorize(&auth, "subject-tess", Tweak::default());
    let reply = sso
        .callback(
            &format!(
                "{}&iss=https%3A%2F%2Fid.example.org",
                query(&code, &auth.param("state"))
            ),
            Some(&auth.flow_cookie),
        )
        .await;
    assert_redirect(&reply, "/login?oidc_error=failed");
    // A provider that says it always sends iss must send it.
    sso.provider.state.lock().unwrap().iss_parameter = true;
    let sso = Sso::for_provider(&pool, sso.provider.clone(), &[]);
    let reply = sso.sign_in_as("subject-tess", Tweak::default()).await;
    assert_redirect(&reply, "/login?oidc_error=failed");
    let iss = url_encode(&sso.provider.url);
    let auth = sso.start_login().await;
    let code = sso
        .provider
        .authorize(&auth, "subject-tess", Tweak::default());
    let reply = sso
        .callback(
            &format!("{}&iss={iss}", query(&code, &auth.param("state"))),
            Some(&auth.flow_cookie),
        )
        .await;
    assert_redirect(&reply, "/");

    // A disabled user does not sign in (the same answer as an unknown identity).
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    let auth = sso.start_login().await;
    let code = sso
        .provider
        .authorize(&auth, "subject-tess", Tweak::default());
    let reply = sso
        .callback(
            &format!("{}&iss={iss}", query(&code, &auth.param("state"))),
            Some(&auth.flow_cookie),
        )
        .await;
    assert_redirect(&reply, "/login?oidc_error=not_linked");
    assert!(reply.token().is_none());
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_provider_that_is_down_gives_a_clear_error_and_break_glass_still_works(pool: PgPool) {
    let sso = Sso::start(&pool).await;
    let admin = create_user(&pool, "root", PASSWORD).await;
    make_admin(&pool, admin).await;
    let nora = create_user(&pool, "nora", PASSWORD).await;
    sqlx::query(
        "INSERT INTO auth_identities (user_id, issuer, subject) VALUES ($1, $2, 'subject-nora')",
    )
    .bind(nora)
    .bind(&sso.provider.url)
    .execute(&pool)
    .await
    .unwrap();
    let root = sso.login("root").await;
    set_password_login(&sso, &root, &json!({ "password_login": "break_glass" }))
        .await
        .assert(StatusCode::OK);

    // Discovery fails: a clear answer, before the browser leaves the app.
    sso.provider.set_up(false);
    sso.tick();
    let reply = request(Method::POST, "/api/v1/auth/oidc/start")
        .send(&sso.app)
        .await;
    reply.assert(StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(reply.code(), "oidc_unavailable");
    assert!(cookie_value(&reply, FLOW_COOKIE).is_none());
    // Break-glass: the admin still signs in with the password; others may not.
    sso.login("root").await;
    let refused = sso.try_login("nora", PASSWORD).await;
    refused.assert(StatusCode::FORBIDDEN);
    assert_eq!(refused.code(), "password_login_disabled");
    // The failure is remembered for a moment: the next start does not wait
    // for the provider again (that it is tried again later has a unit test).
    sso.provider.set_up(true);
    sso.tick();
    let reply = request(Method::POST, "/api/v1/auth/oidc/start")
        .send(&sso.app)
        .await;
    assert_eq!(reply.code(), "oidc_unavailable");
    assert_eq!(sso.provider.discoveries(), 0);

    // The token endpoint fails after the person signed in at the provider
    // (another instance: its discovery is fresh).
    let sso = Sso::for_provider(&pool, sso.provider.clone(), &[]);
    let auth = sso.start_login().await;
    sso.provider.state.lock().unwrap().token_up = false;
    let reply = sso.finish(&auth, "subject-nora", Tweak::default()).await;
    assert_redirect(&reply, "/login?oidc_error=unavailable");
    assert!(reply.token().is_none());
    assert_eq!(
        audit_details(&pool, "oidc_login_failed").await.last(),
        Some(&json!({ "reason": "unavailable" }))
    );
    sso.login("root").await;
    // Back up: the provider signs Nora in again.
    sso.provider.state.lock().unwrap().token_up = true;
    let reply = sso.sign_in_as("subject-nora", Tweak::default()).await;
    assert_redirect(&reply, "/");
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn linking_needs_the_step_up_and_replaces_the_session(pool: PgPool) {
    let sso = Sso::start(&pool).await;
    let user = create_user(&pool, "jo", PASSWORD).await;
    let session = sso.login("jo").await;
    age_step_up(&pool).await;
    let reply = sso
        .start_flow("/api/v1/me/oidc/link", &session, &json!({}))
        .await;
    reply.assert(StatusCode::FORBIDDEN);
    assert_eq!(reply.code(), "step_up_required");
    assert!(cookie_value(&reply, FLOW_COOKIE).is_none());
    request(Method::POST, "/api/v1/me/step-up")
        .token(&session)
        .json(&json!({ "password": PASSWORD }))
        .send(&sso.app)
        .await
        .assert(StatusCode::NO_CONTENT);

    let auth = sso.start_link(&session).await;
    // Linking asks the provider for a new sign-in.
    assert_eq!(auth.param("prompt"), "login");
    assert_eq!(auth.param("max_age"), "0");
    let reply = sso.finish(&auth, "subject-jo", Tweak::default()).await;
    assert_redirect(&reply, "/security?oidc=linked");
    // A new session ID; the old one is gone.
    let fresh = reply.token().unwrap();
    assert_ne!(fresh, session);
    me(&sso.app, &session)
        .await
        .assert(StatusCode::UNAUTHORIZED);
    let status = get_as("/api/v1/me/oidc", &fresh).send(&sso.app).await;
    status.assert(StatusCode::OK);
    assert_eq!(status.json["enabled"], json!(true));
    assert_eq!(status.json["provider_name"], json!("Test-ID"));
    assert_eq!(status.json["has_password"], json!(true));
    assert_eq!(
        status.json["identities"][0]["issuer"],
        json!(sso.provider.url)
    );
    // The password session stays a password session.
    assert_eq!(
        sessions_of(&pool, user).await,
        [("active".to_owned(), "password".to_owned())]
    );
    assert_eq!(
        audit_details(&pool, "oidc_linked").await,
        [json!({ "issuer": sso.provider.url })]
    );

    // The wizard returns to itself; the same identity again changes nothing.
    let reply = sso
        .start_flow(
            "/api/v1/me/oidc/link",
            &fresh,
            &json!({ "return_to": "setup" }),
        )
        .await;
    let auth = sso.authorization(&reply);
    let reply = sso.finish(&auth, "subject-jo", Tweak::default()).await;
    assert_redirect(&reply, "/setup?oidc=linked");
    assert!(reply.token().is_none());
    me(&sso.app, &fresh).await.assert(StatusCode::OK);
    assert_eq!(audit_details(&pool, "oidc_linked").await.len(), 1);
    // Anything else is refused.
    sso.start_flow(
        "/api/v1/me/oidc/link",
        &fresh,
        &json!({ "return_to": "https://evil.example.org" }),
    )
    .await
    .assert(StatusCode::UNPROCESSABLE_ENTITY);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_second_user_cannot_link_see_or_remove_the_first_users_identity(pool: PgPool) {
    let sso = Sso::start(&pool).await;
    create_user(&pool, "kim", PASSWORD).await;
    create_user(&pool, "lou", PASSWORD).await;
    let kim = sso.login("kim").await;
    let kim = sso.link(&kim, "subject-kim").await;
    let kims_identity = get_as("/api/v1/me/oidc", &kim).send(&sso.app).await.json["identities"][0]
        ["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let lou = sso.login("lou").await;
    // Lou sees none of Kim's identities and cannot remove one.
    let status = get_as("/api/v1/me/oidc", &lou).send(&sso.app).await;
    assert_eq!(status.json["identities"], json!([]));
    request(Method::DELETE, &format!("/api/v1/me/oidc/{kims_identity}"))
        .token(&lou)
        .send(&sso.app)
        .await
        .assert(StatusCode::NOT_FOUND);
    // Nor take it over by signing in at the provider as Kim.
    let auth = sso.start_link(&lou).await;
    let reply = sso.finish(&auth, "subject-kim", Tweak::default()).await;
    assert_redirect(&reply, "/security?oidc_error=already_linked");
    assert!(reply.token().is_none());
    // Lou's session is untouched, Kim's identity too.
    me(&sso.app, &lou).await.assert(StatusCode::OK);
    let status = get_as("/api/v1/me/oidc", &kim).send(&sso.app).await;
    assert_eq!(status.json["identities"][0]["id"], json!(kims_identity));
    // Nor confirm a step-up with Kim's identity (Lou has none: nothing to confirm with).
    let reply = sso
        .start_flow("/api/v1/me/oidc/step-up", &lou, &json!({}))
        .await;
    reply.assert(StatusCode::CONFLICT);
    assert_eq!(reply.code(), "no_linked_identity");

    // The session that started linking signed out before the provider answered.
    let auth = sso.start_link(&lou).await;
    request(Method::POST, "/api/v1/auth/logout")
        .token(&lou)
        .send(&sso.app)
        .await
        .assert(StatusCode::NO_CONTENT);
    let reply = sso.finish(&auth, "subject-lou", Tweak::default()).await;
    assert_redirect(&reply, "/security?oidc_error=signed_out");
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM auth_identities WHERE subject = 'subject-lou'"
        )
        .await,
        0
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn unlinking_needs_the_step_up_and_keeps_a_way_in(pool: PgPool) {
    let sso = Sso::start(&pool).await;
    let user = create_user(&pool, "max", PASSWORD).await;
    let session = sso.login("max").await;
    let session = sso.link(&session, "subject-max").await;
    let id = get_as("/api/v1/me/oidc", &session)
        .send(&sso.app)
        .await
        .json["identities"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    // A session opened through the provider on another device.
    let phone = sso
        .sign_in_as("subject-max", Tweak::default())
        .await
        .token()
        .unwrap();
    // Without a password, single sign-on is the only way in.
    sqlx::query("UPDATE users SET password_hash = NULL WHERE id = $1")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    let reply = request(Method::DELETE, &format!("/api/v1/me/oidc/{id}"))
        .token(&session)
        .send(&sso.app)
        .await;
    reply.assert(StatusCode::CONFLICT);
    assert_eq!(reply.code(), "last_sign_in_method");
    // An unknown ID: not found.
    request(
        Method::DELETE,
        &format!("/api/v1/me/oidc/{}", Uuid::now_v7()),
    )
    .token(&session)
    .send(&sso.app)
    .await
    .assert(StatusCode::NOT_FOUND);
    // With a password it can go, after the step-up.
    let hash = hasher(Hashing::Cheap).hash(PASSWORD).await.unwrap();
    sqlx::query("UPDATE users SET password_hash = $2 WHERE id = $1")
        .bind(user)
        .bind(hash)
        .execute(&pool)
        .await
        .unwrap();
    age_step_up(&pool).await;
    let reply = request(Method::DELETE, &format!("/api/v1/me/oidc/{id}"))
        .token(&session)
        .send(&sso.app)
        .await;
    assert_eq!(reply.code(), "step_up_required");
    fresh_step_up(&pool).await;
    request(Method::DELETE, &format!("/api/v1/me/oidc/{id}"))
        .token(&session)
        .send(&sso.app)
        .await
        .assert(StatusCode::NO_CONTENT);
    assert_eq!(
        audit_details(&pool, "oidc_unlinked").await,
        [json!({ "other_sessions_ended": 1 })]
    );
    // The session opened through the provider ended; this one stays.
    me(&sso.app, &phone).await.assert(StatusCode::UNAUTHORIZED);
    me(&sso.app, &session).await.assert(StatusCode::OK);
    // The identity signs nobody in any more.
    let reply = sso.sign_in_as("subject-max", Tweak::default()).await;
    assert_redirect(&reply, "/login?oidc_error=not_linked");
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn break_glass_limits_the_password_form_to_admins(pool: PgPool) {
    let sso = Sso::start(&pool).await;
    let admin = create_user(&pool, "root", PASSWORD).await;
    make_admin(&pool, admin).await;
    create_user(&pool, "nora", PASSWORD).await;
    let nora = sso.login("nora").await;
    let nora = sso.link(&nora, "subject-nora").await;
    let root = sso.login("root").await;
    let break_glass = json!({ "password_login": "break_glass" });

    // Admins only, with the step-up.
    set_password_login(&sso, &nora, &break_glass)
        .await
        .assert(StatusCode::FORBIDDEN);
    age_step_up(&pool).await;
    let reply = set_password_login(&sso, &root, &break_glass).await;
    assert_eq!(reply.code(), "step_up_required");
    fresh_step_up(&pool).await;
    set_password_login(&sso, &root, &json!({ "password_login": "anything" }))
        .await
        .assert(StatusCode::UNPROCESSABLE_ENTITY);
    let reply = set_password_login(&sso, &root, &break_glass).await;
    reply.assert(StatusCode::OK);
    assert_eq!(reply.json["password_login"], json!("break_glass"));
    assert_eq!(reply.json["oidc_enabled"], json!(true));
    let options = request(Method::GET, "/api/v1/auth/options")
        .send(&sso.app)
        .await;
    assert_eq!(options.json["password_login"], json!("break_glass"));

    // Nora's password is right, but the password form is for admins now (a
    // wrong password still gets the usual answer).
    let reply = sso.try_login("nora", PASSWORD).await;
    reply.assert(StatusCode::FORBIDDEN);
    assert_eq!(reply.code(), "password_login_disabled");
    assert!(reply.token().is_none());
    let reply = sso.try_login("nora", "a wrong password").await;
    assert_eq!(reply.code(), "invalid_credentials");
    // Single sign-on works, and the admin keeps the password form.
    assert_redirect(&sso.sign_in_as("subject-nora", Tweak::default()).await, "/");
    sso.login("root").await;

    // No admin with a password left: break-glass would lock everyone out
    // while the provider is down, so it is refused.
    set_password_login(&sso, &root, &json!({ "password_login": "all" }))
        .await
        .assert(StatusCode::OK);
    sqlx::query("UPDATE users SET password_hash = NULL WHERE id = $1")
        .bind(admin)
        .execute(&pool)
        .await
        .unwrap();
    let reply = set_password_login(&sso, &root, &break_glass).await;
    reply.assert(StatusCode::CONFLICT);
    assert_eq!(reply.code(), "no_break_glass_admin");
    assert_eq!(
        audit_details(&pool, "password_login_changed").await,
        [
            json!({ "to": "break_glass", "via": "admin" }),
            json!({ "to": "all", "via": "admin" })
        ]
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn break_glass_needs_single_sign_on(pool: PgPool) {
    // Without single sign-on configured, break-glass cannot be switched on, and
    // a stored break-glass mode is not in force (nobody is locked out).
    let (state, _) = auth_state(pool.clone(), &[], Hashing::Cheap);
    let app = router(state);
    let admin = create_user(&pool, "root", PASSWORD).await;
    make_admin(&pool, admin).await;
    create_user(&pool, "olga", PASSWORD).await;
    let root = login(&app, "root", PASSWORD).await;
    let reply = request(Method::PUT, "/api/v1/admin/instance/password-login")
        .token(&root)
        .json(&json!({ "password_login": "break_glass" }))
        .send(&app)
        .await;
    reply.assert(StatusCode::CONFLICT);
    assert_eq!(reply.code(), "oidc_not_configured");
    sqlx::query("UPDATE instance_settings SET password_login = 'break_glass'")
        .execute(&pool)
        .await
        .unwrap();
    let options = request(Method::GET, "/api/v1/auth/options")
        .send(&app)
        .await;
    assert_eq!(options.json["password_login"], json!("all"));
    login(&app, "olga", PASSWORD).await;
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn break_glass_asks_before_it_locks_users_out(pool: PgPool) {
    let sso = Sso::start(&pool).await;
    let admin = create_user(&pool, "root", PASSWORD).await;
    make_admin(&pool, admin).await;
    create_user(&pool, "vic", PASSWORD).await;
    let vic = sso.login("vic").await;
    let root = sso.login("root").await;
    // Vic has no linked identity: break-glass would lock him out.
    let reply = set_password_login(&sso, &root, &json!({ "password_login": "break_glass" })).await;
    reply.assert(StatusCode::CONFLICT);
    assert_eq!(reply.code(), "users_without_single_sign_on");
    assert_eq!(reply.json["affected_users"], json!(1));
    set_password_login(
        &sso,
        &root,
        &json!({ "password_login": "break_glass", "confirm": true }),
    )
    .await
    .assert(StatusCode::OK);
    // His open session stays open; a new password sign-in is refused, and that
    // is audited (at most once a minute).
    me(&sso.app, &vic).await.assert(StatusCode::OK);
    for _ in 0..2 {
        assert_eq!(
            sso.try_login("vic", PASSWORD).await.code(),
            "password_login_disabled"
        );
    }
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM audit_log WHERE action = 'password_login_refused'"
        )
        .await,
        1
    );
    // A refusal is no failure: it starts no pause.
    assert_eq!(count(&pool, "SELECT count(*) FROM login_failures").await, 0);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_command_line_opens_password_login_again(pool: PgPool) {
    let sso = Sso::start(&pool).await;
    create_user(&pool, "pia", PASSWORD).await;
    sqlx::query("UPDATE instance_settings SET password_login = 'break_glass'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        sso.try_login("pia", PASSWORD).await.code(),
        "password_login_disabled"
    );

    let mut out = Vec::new();
    admin_cli::run(
        &pool,
        &hasher(Hashing::Cheap),
        &admin_cli::Command::parse(&["enable-password-login".to_owned()]).unwrap(),
        &mut "".as_bytes(),
        &mut out,
    )
    .await
    .unwrap();
    assert!(
        String::from_utf8(out)
            .unwrap()
            .contains("open to everyone again")
    );
    sso.login("pia").await;
    assert_eq!(
        audit_details(&pool, "password_login_changed").await,
        [json!({ "to": "all", "via": "cli" })]
    );
    // Again: nothing to do, nothing audited.
    assert!(!admin_cli::enable_password_login(&pool).await.unwrap());
    assert_eq!(
        audit_details(&pool, "password_login_changed").await.len(),
        1
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn starting_needs_a_same_origin_request(pool: PgPool) {
    let sso = Sso::start(&pool).await;
    // Another site cannot start a sign-in in the user's browser.
    let reply = request(Method::POST, "/api/v1/auth/oidc/start")
        .no_fetch_metadata()
        .header("sec-fetch-site", "cross-site")
        .send(&sso.app)
        .await;
    reply.assert(StatusCode::FORBIDDEN);
    assert_eq!(reply.code(), "cross_site");
    assert!(cookie_value(&reply, FLOW_COOKIE).is_none());
    // The session cookie name is untouched by the flow.
    assert_ne!(COOKIE, FLOW_COOKIE);
}

/// The step-up time of the user's newest session.
async fn authenticated_at(pool: &PgPool, user: Uuid) -> time::OffsetDateTime {
    sqlx::query_scalar(
        "SELECT authenticated_at FROM sessions WHERE user_id = $1 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(user)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn only_a_new_sign_in_at_the_provider_is_a_step_up(pool: PgPool) {
    let sso = Sso::start(&pool).await;
    let user = create_user(&pool, "quinn", PASSWORD).await;
    let session = sso.login("quinn").await;

    // A silent sign-in (an old session at the provider) or none at all: refused
    // for linking, which asked for a new sign-in.
    for auth_time in [AuthTime::Ago(600), AuthTime::Missing] {
        let auth = sso.start_link(&session).await;
        let reply = sso
            .finish(
                &auth,
                "subject-quinn",
                Tweak {
                    auth_time,
                    ..Tweak::default()
                },
            )
            .await;
        assert_redirect(&reply, "/security?oidc_error=failed");
    }
    // A plain sign-in does not ask for one.
    let auth = sso.start_login().await;
    assert_eq!(auth.param("prompt"), "");
    assert_eq!(auth.param("max_age"), "");

    // Linking keeps the session's step-up time (it is no step-up itself).
    let before = authenticated_at(&pool, user).await;
    let session = sso.link(&session, "subject-quinn").await;
    assert_eq!(authenticated_at(&pool, user).await, before);

    // A sign-in through the provider is a step-up only with a fresh auth_time.
    for (auth_time, step_up) in [
        (AuthTime::Now, true),
        (AuthTime::Ago(3600), false),
        (AuthTime::Missing, false),
    ] {
        let reply = sso
            .sign_in_as(
                "subject-quinn",
                Tweak {
                    auth_time,
                    ..Tweak::default()
                },
            )
            .await;
        assert_redirect(&reply, "/");
        assert_eq!(has_step_up(&sso, &reply.token().unwrap()).await, step_up);
    }
    me(&sso.app, &session).await.assert(StatusCode::OK);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_provider_stands_in_for_the_password_at_the_step_up(pool: PgPool) {
    let sso = Sso::start(&pool).await;
    let user = create_user(&pool, "rosa", PASSWORD).await;
    create_user(&pool, "sam", PASSWORD).await;
    let session = sso.login("rosa").await;
    // Without a linked identity there is nothing to confirm with.
    let reply = sso
        .start_flow("/api/v1/me/oidc/step-up", &session, &json!({}))
        .await;
    reply.assert(StatusCode::CONFLICT);
    assert_eq!(reply.code(), "no_linked_identity");
    let session = sso.link(&session, "subject-rosa").await;
    let sam = sso.login("sam").await;
    sso.link(&sam, "subject-sam").await;
    // Rosa has no password any more: single sign-on is her only way in.
    sqlx::query("UPDATE users SET password_hash = NULL WHERE id = $1")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    age_step_up(&pool).await;
    assert!(!has_step_up(&sso, &session).await);

    let step_up = |tweak: Tweak, subject: &'static str| {
        let (sso, session) = (&sso, session.clone());
        async move {
            let auth = sso.start_step_up(&session).await;
            assert_eq!(auth.param("prompt"), "login");
            assert_eq!(auth.param("max_age"), "0");
            sso.finish(&auth, subject, tweak).await
        }
    };
    // Someone else's identity, a silent sign-in, none, or one "in the future":
    // no step-up.
    let reply = step_up(Tweak::default(), "subject-sam").await;
    assert_redirect(&reply, "/security?oidc_error=other_identity");
    for auth_time in [AuthTime::Ago(600), AuthTime::Missing, AuthTime::Ago(-600)] {
        let reply = step_up(
            Tweak {
                auth_time,
                ..Tweak::default()
            },
            "subject-rosa",
        )
        .await;
        assert_redirect(&reply, "/security?oidc_error=failed");
    }
    assert!(!has_step_up(&sso, &session).await);
    // Her own identity, signed in just now: step-up, same session.
    let reply = step_up(Tweak::default(), "subject-rosa").await;
    assert_redirect(&reply, "/security?oidc=step_up");
    assert!(reply.token().is_none());
    assert!(has_step_up(&sso, &session).await);
    assert_eq!(
        audit_details(&pool, "step_up").await,
        [json!({ "via": "oidc" })]
    );
    // A step-up route takes it like a password step-up.
    request(Method::POST, "/api/v1/me/totp/setup")
        .token(&session)
        .json(&json!({}))
        .send(&sso.app)
        .await
        .assert(StatusCode::OK);

    // The session that started it signed out meanwhile: nothing is confirmed.
    let auth = sso.start_step_up(&session).await;
    request(Method::POST, "/api/v1/auth/logout")
        .token(&session)
        .send(&sso.app)
        .await
        .assert(StatusCode::NO_CONTENT);
    let reply = sso.finish(&auth, "subject-rosa", Tweak::default()).await;
    assert_redirect(&reply, "/security?oidc_error=signed_out");
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn callbacks_without_a_flow_are_audited_at_most_once_a_minute(pool: PgPool) {
    let sso = Sso::start(&pool).await;
    for _ in 0..20 {
        let reply = sso.callback("code=x&state=y", Some("z")).await;
        assert_redirect(&reply, "/login?oidc_error=invalid_state");
    }
    assert_eq!(
        audit_details(&pool, "oidc_login_failed").await,
        [json!({ "reason": "invalid_state" })]
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn an_oversized_answer_from_the_provider_is_refused(pool: PgPool) {
    let sso = Sso::start(&pool).await;
    sso.provider.state.lock().unwrap().huge_jwks = true;
    let reply = request(Method::POST, "/api/v1/auth/oidc/start")
        .send(&sso.app)
        .await;
    reply.assert(StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(reply.code(), "oidc_unavailable");
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn no_code_token_or_secret_reaches_a_log_line_an_answer_or_the_database(pool: PgPool) {
    let sso = Sso::start(&pool).await;
    let user = create_user(&pool, "uma", PASSWORD).await;
    let log = CapturedLog::start();
    let session = sso.login("uma").await;
    let session = sso.link(&session, "subject-uma").await;
    let mut answers = Vec::new();
    let reply = sso.sign_in_as("subject-uma", Tweak::default()).await;
    answers.push(format!("{:?} {}", reply.headers, reply.json));
    let failed = sso
        .sign_in_as(
            "subject-uma",
            Tweak {
                nonce: Some("a-nonce-from-another-sign-in".to_owned()),
                ..Tweak::default()
            },
        )
        .await;
    answers.push(format!("{:?} {}", failed.headers, failed.json));
    let auth = sso.start_step_up(&session).await;
    let reply = sso.finish(&auth, "subject-uma", Tweak::default()).await;
    answers.push(format!("{:?} {}", reply.headers, reply.json));
    let text = log.text();
    drop(log);
    assert!(
        text.contains("single sign-on"),
        "the log was captured: {text}"
    );
    for path in ["/api/v1/me", "/api/v1/me/oidc", "/api/v1/me/sessions"] {
        let reply = get_as(path, &session).send(&sso.app).await;
        reply.assert(StatusCode::OK);
        answers.push(reply.json.to_string());
    }
    let audit: String = sqlx::query_scalar("SELECT string_agg(details::text, ' ') FROM audit_log")
        .fetch_one(&pool)
        .await
        .unwrap();
    let stored: String = sqlx::query_scalar(
        "SELECT coalesce(string_agg(t::text, ' '), '') FROM (
             SELECT row_to_json(i)::text AS t FROM auth_identities i
             UNION ALL SELECT row_to_json(s)::text FROM sessions s
             UNION ALL SELECT row_to_json(f)::text FROM login_flows f) rows",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let mut secrets = sso.provider.secrets();
    assert!(secrets.len() > 10, "{secrets:?}");
    secrets.push(CLIENT_SECRET.to_owned());
    secrets.push(
        base64::engine::general_purpose::STANDARD.encode(format!("{CLIENT_ID}:{CLIENT_SECRET}")),
    );
    let answers = answers.join(" ");
    for secret in &secrets {
        assert!(!text.contains(secret.as_str()), "{secret} in the log");
        assert!(!answers.contains(secret.as_str()), "{secret} in an answer");
        assert!(
            !audit.contains(secret.as_str()),
            "{secret} in the audit log"
        );
        assert!(
            !stored.contains(secret.as_str()),
            "{secret} in the database"
        );
    }
    // The flows are used up: nothing of them is left.
    assert_eq!(count(&pool, "SELECT count(*) FROM login_flows").await, 0);
    assert_eq!(sessions_of(&pool, user).await.len(), 2);
}

// --- Sign-up through the provider with an invitation (M0.13) -----------------

impl Sso {
    /// An invitation by the admin session `admin`; returns its token.
    async fn invite(&self, admin: &str) -> String {
        let reply = request(Method::POST, "/api/v1/admin/invitations")
            .token(admin)
            .json(&json!({}))
            .send(&self.app)
            .await;
        token_of(&reply)
    }

    /// `POST /invitations/accept/oidc`.
    async fn start_signup(&self, token: &str, username: &str) -> Reply {
        self.tick();
        request(Method::POST, "/api/v1/invitations/accept/oidc")
            .json(&json!({ "token": token, "username": username }))
            .send(&self.app)
            .await
    }

    async fn check(&self, token: &str) -> StatusCode {
        self.tick();
        request(Method::POST, "/api/v1/invitations/check")
            .json(&json!({ "token": token }))
            .send(&self.app)
            .await
            .status
    }
}

async fn account(pool: &PgPool, username: &str) -> Option<(Uuid, String, bool, bool)> {
    sqlx::query_as(
        "SELECT id, display_name, password_hash IS NULL, is_admin FROM users WHERE username = $1",
    )
    .bind(username)
    .fetch_optional(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn an_invitation_signs_a_person_up_through_the_provider(pool: PgPool) {
    let sso = Sso::start(&pool).await;
    let admin = create_admin(&pool, "root").await;
    let root = sso.login("root").await;
    let token = sso.invite(&root).await;
    assert_eq!(sso.check(&token).await, StatusCode::OK);

    let reply = sso.start_signup(&token, "Nina").await;
    let auth = sso.authorization(&reply);
    // A sign-up proves a new sign-in at the provider, like linking.
    assert_eq!(auth.param("prompt"), "login");
    let reply = sso
        .finish(
            &auth,
            "subject-nina",
            Tweak {
                name: Some("Nina Example".to_owned()),
                ..Tweak::default()
            },
        )
        .await;
    assert_redirect(&reply, "/");
    let session = reply.token().expect("signed in");
    // No password, no admin; the provider's name is the display name.
    let (nina, display_name, no_password, is_admin) = account(&pool, "nina").await.unwrap();
    assert_eq!(display_name, "Nina Example");
    assert!(no_password && !is_admin);
    assert_eq!(inventories_of(&pool, nina).await, ["Nina Example"]);
    assert_eq!(
        sessions_of(&pool, nina).await,
        [("active".to_owned(), "oidc".to_owned())]
    );
    me(&sso.app, &session).await.assert(StatusCode::OK);
    // The new sign-in counts as the step-up.
    assert!(has_step_up(&sso, &session).await);
    assert_eq!(
        audit_details(&pool, "invitation_accepted").await,
        [json!({ "via": "oidc", "invited_by": admin })]
    );
    // Used up.
    assert_eq!(sso.check(&token).await, StatusCode::NOT_FOUND);
    let again = sso.start_signup(&token, "nina2").await;
    again.assert(StatusCode::NOT_FOUND);
    assert_eq!(again.code(), "invitation_invalid");

    // Later, an ordinary sign-in with the provider.
    let reply = sso.sign_in_as("subject-nina", Tweak::default()).await;
    assert_redirect(&reply, "/");
    assert!(reply.token().is_some());
    assert_eq!(count(&pool, "SELECT count(*) FROM users").await, 2);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn the_callback_checks_the_invitation_and_the_username_again(pool: PgPool) {
    let sso = Sso::start(&pool).await;
    create_admin(&pool, "root").await;
    let root = sso.login("root").await;
    let token = sso.invite(&root).await;

    // The username was taken while the person was at the provider.
    let auth = sso.authorization(&sso.start_signup(&token, "nina").await);
    create_user(&pool, "nina", PASSWORD).await;
    let reply = sso.finish(&auth, "subject-nina", Tweak::default()).await;
    assert_redirect(&reply, "/invite?oidc_error=username_taken");
    assert!(reply.token().is_none());
    assert_eq!(sso.check(&token).await, StatusCode::OK);

    // An identity that has an account already: refused, the invitation stays open.
    let erin = create_user(&pool, "erin", PASSWORD).await;
    sqlx::query(
        "INSERT INTO auth_identities (user_id, issuer, subject) VALUES ($1, $2, 'subject-erin')",
    )
    .bind(erin)
    .bind(&sso.provider.url)
    .execute(&pool)
    .await
    .unwrap();
    let auth = sso.authorization(&sso.start_signup(&token, "erin2").await);
    let reply = sso.finish(&auth, "subject-erin", Tweak::default()).await;
    assert_redirect(&reply, "/invite?oidc_error=already_linked");
    assert!(reply.token().is_none());
    assert!(account(&pool, "erin2").await.is_none());
    assert_eq!(sso.check(&token).await, StatusCode::OK);

    // The invitation was revoked while the person was at the provider.
    let auth = sso.authorization(&sso.start_signup(&token, "nora").await);
    sqlx::query("UPDATE invitations SET revoked_at = now()")
        .execute(&pool)
        .await
        .unwrap();
    let reply = sso.finish(&auth, "subject-nora", Tweak::default()).await;
    assert_redirect(&reply, "/invite?oidc_error=invitation_invalid");
    assert!(reply.token().is_none());
    assert!(account(&pool, "nora").await.is_none());
    assert_eq!(
        count(&pool, "SELECT count(*) FROM auth_identities").await,
        1
    );
    assert_eq!(
        audit_details(&pool, "oidc_login_failed").await,
        [
            json!({ "reason": "username_taken" }),
            json!({ "reason": "already_linked" }),
            json!({ "reason": "invitation_invalid" }),
        ]
    );
    assert_eq!(
        audit_details(&pool, "invitation_accepted").await,
        [] as [Value; 0]
    );
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn during_break_glass_new_accounts_come_only_through_the_provider(pool: PgPool) {
    let sso = Sso::start(&pool).await;
    create_admin(&pool, "root").await;
    let root = sso.login("root").await;
    set_password_login(&sso, &root, &json!({ "password_login": "break_glass" }))
        .await
        .assert(StatusCode::OK);
    let token = sso.invite(&root).await;
    sso.tick();
    let refused = request(Method::POST, "/api/v1/invitations/accept")
        .json(&json!({ "token": token, "username": "nina", "password": "a long and new password" }))
        .send(&sso.app)
        .await;
    refused.assert(StatusCode::FORBIDDEN);
    assert_eq!(refused.code(), "password_login_disabled");
    assert_eq!(sso.check(&token).await, StatusCode::OK);

    let auth = sso.authorization(&sso.start_signup(&token, "nina").await);
    let reply = sso.finish(&auth, "subject-nina", Tweak::default()).await;
    assert_redirect(&reply, "/");
    // Without a name from the provider, the display name is the username.
    let (_, display_name, no_password, _) = account(&pool, "nina").await.unwrap();
    assert_eq!(display_name, "nina");
    assert!(no_password);
}

#[sqlx::test(migrator = "kalibri::db::MIGRATOR")]
async fn a_user_an_admin_disabled_signs_in_with_the_provider_no_more(pool: PgPool) {
    let sso = Sso::start(&pool).await;
    create_admin(&pool, "root").await;
    let dana = create_user(&pool, "dana", PASSWORD).await;
    sqlx::query(
        "INSERT INTO auth_identities (user_id, issuer, subject) VALUES ($1, $2, 'subject-dana')",
    )
    .bind(dana)
    .bind(&sso.provider.url)
    .execute(&pool)
    .await
    .unwrap();
    let session = sso
        .sign_in_as("subject-dana", Tweak::default())
        .await
        .token()
        .unwrap();
    let root = sso.login("root").await;
    let disable = |disabled: bool| {
        request(Method::PUT, &format!("/api/v1/admin/users/{dana}/disabled"))
            .token(&root)
            .json(&json!({ "disabled": disabled }))
    };
    disable(true)
        .send(&sso.app)
        .await
        .assert(StatusCode::NO_CONTENT);
    me(&sso.app, &session)
        .await
        .assert(StatusCode::UNAUTHORIZED);
    assert_eq!(sessions_of(&pool, dana).await, []);
    let reply = sso.sign_in_as("subject-dana", Tweak::default()).await;
    assert_redirect(&reply, "/login?oidc_error=not_linked");
    assert!(reply.token().is_none());

    disable(false)
        .send(&sso.app)
        .await
        .assert(StatusCode::NO_CONTENT);
    let reply = sso.sign_in_as("subject-dana", Tweak::default()).await;
    assert_redirect(&reply, "/");
}
