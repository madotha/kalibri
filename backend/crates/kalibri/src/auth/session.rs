//! Session tokens and the session cookie.
//!
//! The cookie holds 32 random bytes (base64url, 43 characters); the database
//! holds only their SHA-256, so a database dump cannot be used to log in.

use axum::http::{HeaderMap, HeaderValue, header};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use time::Duration;

use crate::{origin::Origin, secret::Secret};

/// Without use, a session ends after this time (each use extends it). Shorter
/// than Gefuel's 30 days on purpose (`concept/security-and-privacy.md` 4.1).
pub const IDLE_LIFETIME: Duration = Duration::days(7);
/// A session ends after this time, used or not (Gefuel: 180 days).
pub const ABSOLUTE_LIFETIME: Duration = Duration::days(30);
/// Step-up: a sign-in (password, and the second factor if the account has one)
/// counts as fresh this long; then routes that take [`crate::access::StepUp`]
/// ask for it again.
pub const STEP_UP_WINDOW: Duration = Duration::minutes(10);
/// A password step waiting for its TOTP code lives this long from its start,
/// never extended.
pub const PENDING_LIFETIME: Duration = Duration::minutes(5);
/// Wrong codes a password step may take; then it ends and the password is
/// needed again.
pub const PENDING_CODE_ATTEMPTS: i32 = 3;
/// `last_seen_at` is written at most this often, not on every request.
pub const TOUCH_INTERVAL: Duration = Duration::minutes(1);

const TOKEN_BYTES: usize = 32;
const TOKEN_CHARS: usize = 43;

/// A session token as it travels in the cookie.
#[derive(Debug, Clone)]
pub struct Token(Secret<String>);

impl Token {
    /// 32 bytes from the operating system's CSPRNG (via `rand`'s thread RNG,
    /// which is seeded from it and cryptographically secure).
    #[must_use]
    pub fn generate() -> Self {
        let mut bytes = [0u8; TOKEN_BYTES];
        rand::fill(&mut bytes);
        Self(Secret::new(URL_SAFE_NO_PAD.encode(bytes)))
    }

    /// Accepts only the exact shape we issue; anything else is not a token.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        let valid = value.len() == TOKEN_CHARS
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        valid.then(|| Self(Secret::new(value.to_owned())))
    }

    /// What the database stores and looks up.
    #[must_use]
    pub fn hash(&self) -> Vec<u8> {
        Sha256::digest(self.0.expose().as_bytes()).to_vec()
    }

    /// The token itself, for the cookie. Never logged or stored.
    #[must_use]
    pub fn expose(&self) -> &str {
        self.0.expose()
    }
}

/// Name and flags of the session cookie, derived from `PUBLIC_URL` (never from
/// the `Host` header).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionCookie {
    pub name: &'static str,
    pub secure: bool,
    /// `SameSite=Lax` instead of `Strict`: only the flow cookie of single
    /// sign-on, which must come along with the provider's redirect back.
    pub lax: bool,
}

impl SessionCookie {
    /// `__Host-kalibri_session` with `Secure` (the prefix makes the browser
    /// insist on `Secure`, `Path=/` and no `Domain`, so a sibling subdomain
    /// cannot set or overwrite it). Only over plain HTTP, that is development on
    /// this machine (`http://` at a loopback address, see
    /// [`Origin::is_local_development`]) or a private address set on purpose
    /// ([`Origin::is_private_network`]): `kalibri_session` without `Secure`,
    /// because browsers drop `Secure` and refuse `__Host-` cookies there. Other
    /// apps on the same host, on any port, then see and can replace it.
    #[must_use]
    pub fn for_origin(origin: &Origin) -> Self {
        if plain_http(origin) {
            Self {
                name: "kalibri_session",
                secure: false,
                lax: false,
            }
        } else {
            Self {
                name: "__Host-kalibri_session",
                secure: true,
                lax: false,
            }
        }
    }

    /// The flow cookie of single sign-on (`__Host-kalibri_oidc`, 10 minutes):
    /// binds the provider's redirect back to the browser that started the
    /// flow. `SameSite=Lax`, because that redirect is a top-level navigation
    /// from another site, which `Strict` cookies do not come along with. It
    /// opens no session by itself. Plain HTTP: as for the session cookie
    /// (single sign-on is refused at a private address, so only development
    /// gets there).
    #[must_use]
    pub fn flow_for_origin(origin: &Origin) -> Self {
        if plain_http(origin) {
            Self {
                name: "kalibri_oidc",
                secure: false,
                lax: true,
            }
        } else {
            Self {
                name: "__Host-kalibri_oidc",
                secure: true,
                lax: true,
            }
        }
    }

    /// `Set-Cookie` for a new session that the browser may keep for `max_age`.
    #[must_use]
    pub fn set(&self, token: &Token, max_age: Duration) -> HeaderValue {
        self.header(token.expose(), max_age.whole_seconds().max(0))
    }

    /// `Set-Cookie` that removes the cookie.
    #[must_use]
    pub fn clear(&self) -> HeaderValue {
        self.header("", 0)
    }

    /// `SameSite=Strict` (Gefuel: `Lax`): the app has no page that another site
    /// links to while signed in. The sign-in through the provider returns from
    /// another site with its own flow cookie (`Lax`); the callback can still
    /// set the session cookie, because browsers store `Strict` cookies from the
    /// answer to a top-level navigation.
    fn header(&self, value: &str, max_age: i64) -> HeaderValue {
        let secure = if self.secure { "; Secure" } else { "" };
        let same_site = if self.lax { "Lax" } else { "Strict" };
        HeaderValue::from_str(&format!(
            "{}={value}; Path=/; Max-Age={max_age}; HttpOnly; SameSite={same_site}{secure}",
            self.name
        ))
        .expect("cookie header is ASCII")
    }

    /// Whether the request carries our cookie at all (valid or not).
    #[must_use]
    pub fn present(&self, headers: &HeaderMap) -> bool {
        self.values(headers).next().is_some()
    }

    /// The token from the request. More than one cookie with our name (cookie
    /// tossing) or a value of the wrong shape counts as no token.
    #[must_use]
    pub fn read(&self, headers: &HeaderMap) -> Option<Token> {
        let mut values = self.values(headers);
        let first = values.next()?;
        if values.next().is_some() {
            return None;
        }
        Token::parse(first)
    }

    fn values<'a>(&'a self, headers: &'a HeaderMap) -> impl Iterator<Item = &'a str> + 'a {
        headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(';'))
            .filter_map(|pair| pair.trim().split_once('='))
            .filter(|(name, _)| *name == self.name)
            .map(|(_, value)| value.trim())
    }
}

/// Whether browsers reach `origin` without TLS: the two plain-HTTP origins
/// `PUBLIC_URL` accepts. Anything else keeps the `Secure` cookie, which only
/// fails safe.
fn plain_http(origin: &Origin) -> bool {
    origin.is_local_development() || origin.is_private_network()
}

/// The `User-Agent` as shown in the session list: printable ASCII only, at most
/// 200 characters. *Why: it is shown to people and must not carry markup or
/// control characters.*
#[must_use]
pub fn short_user_agent(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(header::USER_AGENT)?.as_bytes();
    let text: String = value
        .iter()
        .filter(|b| (0x20..0x7f).contains(*b) && !matches!(b, b'<' | b'>' | b'"' | b'\\'))
        .take(200)
        .map(|b| char::from(*b))
        .collect();
    let text = text.trim().to_owned();
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cookie_headers(values: &[&str]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for value in values {
            headers.append(header::COOKIE, HeaderValue::from_str(value).unwrap());
        }
        headers
    }

    #[test]
    fn tokens_are_random_and_well_formed() {
        let a = Token::generate();
        let b = Token::generate();
        assert_ne!(a.expose(), b.expose());
        assert_eq!(a.expose().len(), TOKEN_CHARS);
        assert_eq!(a.hash().len(), 32);
        assert!(Token::parse(a.expose()).is_some());
        assert_eq!(format!("{a:?}"), "Token([redacted])");
    }

    #[test]
    fn cookie_flags_follow_the_public_url() {
        let https =
            SessionCookie::for_origin(&Origin::parse("https://kalibri.example.org").unwrap());
        let token = Token::generate();
        let set = https.set(&token, ABSOLUTE_LIFETIME);
        assert_eq!(
            set.to_str().unwrap(),
            format!(
                "__Host-kalibri_session={}; Path=/; Max-Age=2592000; HttpOnly; SameSite=Strict; Secure",
                token.expose()
            )
        );
        assert_eq!(
            https.clear().to_str().unwrap(),
            "__Host-kalibri_session=; Path=/; Max-Age=0; HttpOnly; SameSite=Strict; Secure"
        );
        let dev = SessionCookie::for_origin(&Origin::parse("http://localhost:8080").unwrap());
        assert_eq!(
            dev.clear().to_str().unwrap(),
            "kalibri_session=; Path=/; Max-Age=0; HttpOnly; SameSite=Strict"
        );
        let flow =
            SessionCookie::flow_for_origin(&Origin::parse("https://kalibri.example.org").unwrap());
        assert_eq!(
            flow.set(&token, Duration::minutes(10)).to_str().unwrap(),
            format!(
                "__Host-kalibri_oidc={}; Path=/; Max-Age=600; HttpOnly; SameSite=Lax; Secure",
                token.expose()
            )
        );
        let dev_flow =
            SessionCookie::flow_for_origin(&Origin::parse("http://localhost:8080").unwrap());
        assert_eq!(
            dev_flow.clear().to_str().unwrap(),
            "kalibri_oidc=; Path=/; Max-Age=0; HttpOnly; SameSite=Lax"
        );
        // Plain HTTP at a private address: no `Secure`, no `__Host-` (browsers would drop it).
        let home = Origin::parse("http://192.168.10.20:8080")
            .unwrap()
            .private_network()
            .unwrap();
        assert_eq!(
            SessionCookie::for_origin(&home)
                .set(&token, ABSOLUTE_LIFETIME)
                .to_str()
                .unwrap(),
            format!(
                "kalibri_session={}; Path=/; Max-Age=2592000; HttpOnly; SameSite=Strict",
                token.expose()
            )
        );
        assert_eq!(
            SessionCookie::flow_for_origin(&home)
                .clear()
                .to_str()
                .unwrap(),
            "kalibri_oidc=; Path=/; Max-Age=0; HttpOnly; SameSite=Lax"
        );
        // Any other http:// origin (config refuses it) keeps the strict cookie.
        for other in ["http://kalibri.example.org", "http://8.8.8.8"] {
            let cookie = SessionCookie::for_origin(&Origin::parse(other).unwrap());
            assert_eq!(cookie.name, "__Host-kalibri_session", "{other}");
            assert!(cookie.secure, "{other}");
        }
    }

    #[test]
    fn reading_the_cookie() {
        let cookie =
            SessionCookie::for_origin(&Origin::parse("https://kalibri.example.org").unwrap());
        let token = Token::generate();
        let good = format!("a=b; __Host-kalibri_session={}; c=d", token.expose());
        assert_eq!(
            cookie.read(&cookie_headers(&[&good])).unwrap().hash(),
            token.hash()
        );
        // Two cookies with our name (one tossed in by someone else): neither counts.
        let other = Token::generate();
        let tossed = format!("__Host-kalibri_session={}", other.expose());
        assert!(cookie.read(&cookie_headers(&[&good, &tossed])).is_none());
        // Wrong shape, wrong name, the dev name on https.
        assert!(
            cookie
                .read(&cookie_headers(&["__Host-kalibri_session=short"]))
                .is_none()
        );
        let dev_name = format!("kalibri_session={}", token.expose());
        assert!(cookie.read(&cookie_headers(&[&dev_name])).is_none());
        assert!(cookie.present(&cookie_headers(&["__Host-kalibri_session=x"])));
        assert!(!cookie.present(&cookie_headers(&[&dev_name])));
    }

    #[test]
    fn user_agent_is_cleaned_and_shortened() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::USER_AGENT,
            HeaderValue::from_bytes(b"Mozilla/5.0 <script>\xff\"x\"").unwrap(),
        );
        assert_eq!(
            short_user_agent(&headers).as_deref(),
            Some("Mozilla/5.0 scriptx")
        );
        headers.insert(
            header::USER_AGENT,
            HeaderValue::from_str(&"a".repeat(500)).unwrap(),
        );
        assert_eq!(short_user_agent(&headers).unwrap().len(), 200);
        assert!(short_user_agent(&HeaderMap::new()).is_none());
    }
}
