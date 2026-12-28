//! Settings from environment variables, read once at startup.
//!
//! Every problem is collected and reported together, so an operator fixes the
//! whole file in one go instead of one error per restart.

use std::{
    fmt,
    net::SocketAddr,
    path::{Path, PathBuf},
};

use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE},
};
use ipnet::IpNet;
use tracing::level_filters::LevelFilter;

use crate::{
    auth::password::{self, Rejected},
    first_run,
    origin::{self, Origin, Scheme},
    secret::Secret,
    secrets_dir::{self, DATA_KEY_FILE, DB_PASSWORD_FILE, SECRET_KEY_FILE, Source},
};

const DEFAULT_BIND_ADDR: &str = "0.0.0.0:8080";

/// `PUBLIC_URL` when it is not set: the quick start on this machine.
pub const DEFAULT_PUBLIC_URL: &str = "http://localhost:8080";

/// `SECRETS_DIR` when it is not set: the folder the install mounts.
pub const DEFAULT_SECRETS_DIR: &str = "/secrets";

/// Length of `SECRET_KEY` in bytes.
pub const SECRET_KEY_BYTES: usize = 32;

/// The public development key (`kalibri-dev-only-not-a-secret-01` as bytes;
/// base64 `a2FsaWJyaS1kZXYtb25seS1ub3QtYS1zZWNyZXQtMDE=`). Used when
/// `SECRET_KEY` is unset, there is no `SECRETS_DIR` folder and `PUBLIC_URL` is
/// on this machine (loopback); refused, however it is encoded, for any other
/// `PUBLIC_URL`, plain HTTP at a private address included.
pub const DEV_SECRET_KEY: &[u8; SECRET_KEY_BYTES] = b"kalibri-dev-only-not-a-secret-01";

/// The public development key file of the data key (`kalibri-dev-only-data-key-not-01`
/// as bytes), under the same rule as [`DEV_SECRET_KEY`].
pub const DEV_DATA_KEY: &[u8; SECRET_KEY_BYTES] = b"kalibri-dev-only-data-key-not-01";

/// Longest `OIDC_NAME`, in characters.
pub const OIDC_NAME_MAX: usize = 40;

/// Languages the app ships texts for; the first is the default.
pub const LANGUAGES: [&str; 2] = ["de", "en"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    Json,
    Text,
}

#[derive(Debug, Clone)]
pub struct Config {
    /// The one public origin, without a trailing slash, e.g. `https://example.org`.
    pub public_url: String,
    /// The same, parsed: what the cookie and the cross-site check go by.
    pub public_origin: Origin,
    /// `PUBLIC_URL` was not set and [`DEFAULT_PUBLIC_URL`] is used.
    pub public_url_is_default: bool,
    /// `postgres://...`, usually with the password.
    pub database_url: Secret<String>,
    /// Where the database password came from, for the startup log (never the
    /// value); `None`: there is none.
    pub database_password_source: Option<Source>,
    /// 32 random bytes; protects the second factors (sub-keys seal the TOTP
    /// secrets and key the recovery code hashes). Changing it makes every
    /// enrolled second factor unusable (users then need
    /// `kalibri admin reset-totp`).
    pub secret_key: Secret<[u8; SECRET_KEY_BYTES]>,
    /// Where `SECRET_KEY` came from, for the startup log (never the value).
    pub secret_key_source: Source,
    /// The key file of the data key (`DATA_KEY`, else `secrets/data_key`): 32
    /// random bytes that open the `file` slot. Another one leaves the class A
    /// fields unreadable until the recovery code opens the data key again
    /// (`kalibri admin recover-data-key`).
    pub data_key: Secret<[u8; SECRET_KEY_BYTES]>,
    /// Where the key file came from, for the startup log (never the value).
    pub data_key_source: Source,
    /// `SECRETS_DIR`: generated keys, `db_password`, and the backup key pair of
    /// the install (the recovery kit reads `backup_identity` from it).
    pub secrets_dir: PathBuf,
    /// `REQUIRE_SECOND_FACTOR=off`: no account must set up a second factor,
    /// whatever the instance setting says (an instance reachable only at home).
    pub second_factor_off: bool,
    pub bind_addr: SocketAddr,
    /// Peers allowed to set `X-Forwarded-For`. Empty means the header is ignored;
    /// always empty for plain HTTP at a private address.
    pub trusted_proxies: Vec<IpNet>,
    pub log_level: LevelFilter,
    pub log_format: LogFormat,
    /// The built web app (`SvelteKit` static build with `index.html`). `None`:
    /// the server answers the API only.
    pub static_dir: Option<PathBuf>,
    /// The first admin's password at the first start (`INITIAL_ADMIN_PASSWORD`).
    /// `None`: a generated one is printed once.
    pub initial_admin_password: Option<Secret<String>>,
    /// The instance's language at the first start (`DEFAULT_LANGUAGE`); later
    /// the instance setting decides.
    pub default_language: String,
    /// Single sign-on (`OIDC_*`); `None`: off.
    pub oidc: Option<OidcSettings>,
}

/// The identity provider (`OpenID` Connect), from `OIDC_ISSUER`, `OIDC_CLIENT_ID`,
/// `OIDC_CLIENT_SECRET` and `OIDC_NAME`. `OIDC_SIGNUP` may only say `invited`:
/// accounts through the provider come with an invitation (M0.13), never by
/// themselves.
#[derive(Debug, Clone)]
pub struct OidcSettings {
    /// Exactly as the provider names itself in its discovery document.
    pub issuer: String,
    pub client_id: String,
    /// Never logged or echoed.
    pub client_secret: Secret<String>,
    /// Shown on the sign-in button; `None`: the app's generic label.
    pub name: Option<String>,
}

/// One invalid or missing setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub variable: &'static str,
    pub message: String,
}

/// All problems found in the configuration (never empty).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError(pub Vec<Problem>);

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "invalid configuration ({} problems):", self.0.len())?;
        for (index, problem) in self.0.iter().enumerate() {
            if index > 0 {
                writeln!(f)?;
            }
            write!(f, "  {}: {}", problem.variable, problem.message)?;
        }
        Ok(())
    }
}

impl std::error::Error for ConfigError {}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Reads settings through `lookup`; tests pass a map instead of the environment.
    /// An empty value counts as not set (compose files often pass empty strings).
    #[allow(clippy::too_many_lines)] // one flat list of settings reads best
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let get = |name: &str| lookup(name).filter(|value| !value.trim().is_empty());
        let mut problems = Vec::new();
        let mut fail = |variable: &'static str, message: &str| {
            problems.push(Problem {
                variable,
                message: message.to_owned(),
            });
        };

        let public_url_is_default = get("PUBLIC_URL").is_none();
        let public_url = match get("PUBLIC_URL") {
            None => Some(Origin::parse(DEFAULT_PUBLIC_URL).expect("valid default")),
            Some(value) => parse_public_url(value.trim())
                .map_err(|message| fail("PUBLIC_URL", message))
                .ok(),
        };

        let secrets_dir = PathBuf::from(get("SECRETS_DIR").map_or_else(
            || DEFAULT_SECRETS_DIR.to_owned(),
            |dir| dir.trim().to_owned(),
        ));

        let database_url = read_database_url(&get, &secrets_dir)
            .map_err(|message| fail("DATABASE_URL", &message))
            .ok();
        let local = public_url
            .as_ref()
            .is_some_and(Origin::is_local_development);
        let secret_key = read_key(
            &SECRET_KEY_SPEC,
            get("SECRET_KEY"),
            &secrets_dir,
            local,
            true,
        )
        .map_err(|message| fail("SECRET_KEY", &message))
        .ok();
        let data_key = read_key(&DATA_KEY_SPEC, get("DATA_KEY"), &secrets_dir, local, true)
            .map_err(|message| fail("DATA_KEY", &message))
            .ok();
        // One key for both would tie the data key to the second factors (3.2).
        let data_key = match (&secret_key, data_key) {
            (Some((secret, _)), Some((data, _))) if secret.expose() == data.expose() => {
                fail(
                    "DATA_KEY",
                    "must differ from SECRET_KEY: openssl rand -base64 32 makes another one",
                );
                None
            }
            (_, data_key) => data_key,
        };

        let second_factor_off = match get("REQUIRE_SECOND_FACTOR") {
            None => Some(false),
            Some(value) if value.trim().eq_ignore_ascii_case("off") => Some(true),
            Some(_) => {
                fail(
                    "REQUIRE_SECOND_FACTOR",
                    "must be off (or unset: the instance setting decides)",
                );
                None
            }
        };

        let bind_addr = match get("BIND_ADDR") {
            None => Some(DEFAULT_BIND_ADDR.parse().expect("valid default")),
            Some(value) => value
                .trim()
                .parse()
                .map_err(|_| {
                    fail(
                        "BIND_ADDR",
                        "must be an address with port, e.g. 0.0.0.0:8080",
                    );
                })
                .ok(),
        };

        let trusted_proxies = match get("TRUSTED_PROXIES") {
            None => Some(Vec::new()),
            Some(value) => parse_networks(&value)
                .map_err(|entry| {
                    fail(
                        "TRUSTED_PROXIES",
                        &format!(
                            "not a CIDR range or address: {entry:?} (comma-separated list expected)"
                        ),
                    );
                })
                .ok(),
        };

        let log_level = match get("LOG_LEVEL") {
            None => Some(LevelFilter::INFO),
            Some(value) => match value.trim().to_ascii_lowercase().as_str() {
                "error" => Some(LevelFilter::ERROR),
                "warn" => Some(LevelFilter::WARN),
                "info" => Some(LevelFilter::INFO),
                "debug" => Some(LevelFilter::DEBUG),
                "trace" => Some(LevelFilter::TRACE),
                _ => {
                    fail(
                        "LOG_LEVEL",
                        "must be one of error, warn, info, debug, trace",
                    );
                    None
                }
            },
        };

        let log_format = match get("LOG_FORMAT") {
            None => Some(LogFormat::Json),
            Some(value) => match value.trim().to_ascii_lowercase().as_str() {
                "json" => Some(LogFormat::Json),
                "text" => Some(LogFormat::Text),
                _ => {
                    fail("LOG_FORMAT", "must be json or text");
                    None
                }
            },
        };

        let static_dir = parse_static_dir(get("STATIC_DIR").as_deref())
            .map_err(|message| fail("STATIC_DIR", message))
            .ok();

        // Never echoed. The same rules as any new password, so the first sign-in
        // is not refused for a password the app itself accepted.
        let initial_admin_password = match get("INITIAL_ADMIN_PASSWORD") {
            None => Some(None),
            Some(value) => match password::check_new(&value, first_run::ADMIN_USERNAME) {
                Ok(()) => Some(Some(Secret::new(value))),
                Err(rejected) => {
                    fail(
                        "INITIAL_ADMIN_PASSWORD",
                        match rejected {
                            Rejected::TooShort => {
                                "must have at least 12 characters (or leave it empty to get a generated one)"
                            }
                            Rejected::TooLong => "must have at most 128 characters",
                            Rejected::TooCommon => "is a common password; choose another one",
                            Rejected::SameAsUsername => "must not be the username",
                        },
                    );
                    None
                }
            },
        };

        let default_language = match get("DEFAULT_LANGUAGE") {
            None => Some(LANGUAGES[0].to_owned()),
            Some(value) => {
                let value = value.trim().to_ascii_lowercase();
                if LANGUAGES.contains(&value.as_str()) {
                    Some(value)
                } else {
                    fail("DEFAULT_LANGUAGE", "must be de or en");
                    None
                }
            }
        };

        let oidc = read_oidc(&get, public_url.as_ref(), &mut fail).ok();
        // Without HTTPS browsers talk to the app directly, and Docker may show them all with
        // an address of its `web` network, which `TRUSTED_PROXIES` covers by default: then
        // anybody could name any address in `X-Forwarded-For` and get around the sign-in limits.
        let trusted_proxies = trusted_proxies.map(|networks| {
            if public_url.as_ref().is_some_and(Origin::is_unencrypted) {
                Vec::new()
            } else {
                networks
            }
        });

        match (
            public_url,
            database_url,
            secret_key,
            data_key,
            second_factor_off,
            bind_addr,
            trusted_proxies,
            log_level,
            log_format,
            static_dir,
            initial_admin_password,
            default_language,
            oidc,
        ) {
            (
                Some(public_url),
                Some((database_url, database_password_source)),
                Some((secret_key, secret_key_source)),
                Some((data_key, data_key_source)),
                Some(second_factor_off),
                Some(bind_addr),
                Some(trusted_proxies),
                Some(log_level),
                Some(log_format),
                Some(static_dir),
                Some(initial_admin_password),
                Some(default_language),
                Some(oidc),
            ) => Ok(Self {
                public_url: public_url.to_string(),
                public_origin: public_url,
                public_url_is_default,
                database_url,
                database_password_source,
                secret_key,
                secret_key_source,
                data_key,
                data_key_source,
                secrets_dir,
                second_factor_off,
                bind_addr,
                trusted_proxies,
                log_level,
                log_format,
                static_dir,
                initial_admin_password,
                default_language,
                oidc,
            }),
            _ => Err(ConfigError(problems)),
        }
    }

    /// Logs the hints for settings left at their defaults, and the warning for
    /// plain HTTP at a private address. Call once logging is set up.
    pub fn log_hints(&self) {
        if self.public_url_is_default {
            tracing::warn!(
                public_url = DEFAULT_PUBLIC_URL,
                "PUBLIC_URL is not set, so the app works only when opened as {DEFAULT_PUBLIC_URL}; \
                 set PUBLIC_URL to the https:// address users open"
            );
        }
        if self.public_origin.is_unencrypted() {
            tracing::warn!(
                public_url = self.public_url,
                "PUBLIC_URL is http:// at a private address: passwords and everything else cross the \
                 network unencrypted, other apps on the same IP address can read and replace the \
                 session cookie, and browsers allow no installed app and no offline use. \
                 X-Forwarded-For is ignored (TRUSTED_PROXIES has no effect) and single sign-on is \
                 off. For everyday use put a reverse proxy with HTTPS in front"
            );
        }
        match &self.secret_key_source {
            Source::Generated(path) => tracing::warn!(
                file = %path.display(),
                "SECRET_KEY was not set: generated a new one and saved it to the file. Back up this \
                 file together with the database dumps; without it no TOTP code and no recovery \
                 code works any more"
            ),
            Source::Development => tracing::warn!(
                "SECRET_KEY is the public development key; it is accepted only while PUBLIC_URL is on \
                 this machine"
            ),
            source => tracing::info!(source = %source, "SECRET_KEY loaded"),
        }
        match &self.data_key_source {
            Source::Generated(path) => tracing::warn!(
                file = %path.display(),
                "DATA_KEY was not set: generated a new key file and saved it. Keep it with the \
                 backups; without it (or the recovery code of the recovery kit) the sensitive \
                 fields cannot be read after a restore"
            ),
            Source::Development => tracing::warn!(
                "DATA_KEY is the public development key; it is accepted only while PUBLIC_URL is on \
                 this machine"
            ),
            source => tracing::info!(source = %source, "DATA_KEY loaded"),
        }
        if let Some(source) = &self.database_password_source {
            tracing::info!(source = %source, "database password loaded");
        } else {
            tracing::info!("no database password set; connecting without one");
        }
        if self.second_factor_off {
            tracing::warn!(
                "REQUIRE_SECOND_FACTOR=off: no account has to set up a second factor, whatever the \
                 instance setting says"
            );
        }
    }
}

/// `DATABASE_URL` (required), with the password filled in when the URL has
/// none: from `DATABASE_PASSWORD`, else from the file `db_password` in
/// `SECRETS_DIR` (written by the install's `init` step). Also used by
/// `kalibri admin`. Messages never contain the URL or the password.
pub fn read_database_url(
    get: &impl Fn(&str) -> Option<String>,
    secrets_dir: &Path,
) -> Result<(Secret<String>, Option<Source>), String> {
    let Some(value) = get("DATABASE_URL").map(|url| url.trim().to_owned()) else {
        return Err("required, e.g. postgres://user:password@host:5432/dbname".to_owned());
    };
    if !(value.starts_with("postgres://") || value.starts_with("postgresql://")) {
        return Err("must start with postgres:// or postgresql://".to_owned());
    }
    let parsed = openidconnect::url::Url::parse(&value).ok();
    if parsed.as_ref().is_some_and(|url| url.password().is_some()) {
        return Ok((Secret::new(value), Some(Source::Env("DATABASE_URL"))));
    }
    let password = match get("DATABASE_PASSWORD") {
        Some(password) => Some((password, Source::Env("DATABASE_PASSWORD"))),
        None => secrets_dir::read(secrets_dir, DB_PASSWORD_FILE)?,
    };
    let Some((password, source)) = password else {
        return Ok((Secret::new(value), None));
    };
    let mut url = parsed.ok_or("is not a valid URL")?;
    if url.username().is_empty() || url.set_password(Some(&password)).is_err() {
        return Err(format!(
            "needs a user name and host to add the password from the {source} \
             (e.g. postgres://kalibri@db:5432/kalibri)"
        ));
    }
    Ok((Secret::new(url.into()), Some(source)))
}

/// A 32-byte key read like `SECRET_KEY`: its variable, its file in
/// `SECRETS_DIR` (made at the first start) and its public development key.
struct KeySpec {
    variable: &'static str,
    file: &'static str,
    development: &'static [u8; SECRET_KEY_BYTES],
}

const SECRET_KEY_SPEC: KeySpec = KeySpec {
    variable: "SECRET_KEY",
    file: SECRET_KEY_FILE,
    development: DEV_SECRET_KEY,
};

const DATA_KEY_SPEC: KeySpec = KeySpec {
    variable: "DATA_KEY",
    file: DATA_KEY_FILE,
    development: DEV_DATA_KEY,
};

/// `SECRET_KEY` or `DATA_KEY` (never echoed): the environment wins; else the
/// file in `SECRETS_DIR`, generated at the first start; without that folder
/// the public development key, but only for a `PUBLIC_URL` on this machine
/// (`local`).
fn read_key(
    spec: &KeySpec,
    value: Option<String>,
    secrets_dir: &Path,
    local: bool,
    create: bool,
) -> Result<(Secret<[u8; SECRET_KEY_BYTES]>, Source), String> {
    let (value, source) = match value {
        Some(value) => (value, Source::Env(spec.variable)),
        None if secrets_dir.is_dir() && create => {
            secrets_dir::read_or_create(secrets_dir, spec.file, generate_secret_key)?
        }
        None if secrets_dir.is_dir() => {
            secrets_dir::read(secrets_dir, spec.file)?.ok_or_else(|| {
                format!(
                    "the file {} does not exist; the app makes it at its first start",
                    secrets_dir.join(spec.file).display()
                )
            })?
        }
        None if local => return Ok((Secret::new(*spec.development), Source::Development)),
        None => {
            return Err(format!(
                "required: 32 random bytes in base64 (openssl rand -base64 32), or a folder {} \
                 (SECRETS_DIR) where the app keeps a generated one",
                secrets_dir.display()
            ));
        }
    };
    let Some(key) = parse_secret_key(value.trim()) else {
        return Err(match &source {
            Source::Env(_) => {
                "must be 32 random bytes in base64, e.g. the output of: openssl rand -base64 32"
                    .to_owned()
            }
            _ => format!(
                "the {source} must hold 32 random bytes in base64; restore it from a backup"
            ),
        });
    };
    if (&key == DEV_SECRET_KEY || &key == DEV_DATA_KEY) && !local {
        return Err(
            "is a public development key, allowed only for a PUBLIC_URL on this machine; \
             generate your own: openssl rand -base64 32"
                .to_owned(),
        );
    }
    Ok((Secret::new(key), source))
}

/// The data key's key file as the server reads it (`DATA_KEY`, else
/// `SECRETS_DIR/data_key`, else the development key on this machine), for
/// `kalibri admin`. Never makes a new file.
pub fn read_data_key(
    get: &impl Fn(&str) -> Option<String>,
    secrets_dir: &Path,
) -> Result<(Secret<[u8; SECRET_KEY_BYTES]>, Source), String> {
    let local = get("PUBLIC_URL").is_none_or(|value| {
        parse_public_url(value.trim()).is_ok_and(|origin| origin.is_local_development())
    });
    read_key(&DATA_KEY_SPEC, get("DATA_KEY"), secrets_dir, local, false)
}

/// 32 random bytes in base64: a new `SECRET_KEY` or key file.
pub(crate) fn generate_secret_key() -> String {
    let mut bytes = [0_u8; SECRET_KEY_BYTES];
    rand::fill(&mut bytes);
    STANDARD.encode(bytes)
}

/// Base64, standard or URL-safe, with or without padding.
pub(crate) fn parse_secret_key(value: &str) -> Option<[u8; SECRET_KEY_BYTES]> {
    let unpadded = value.trim_end_matches('=');
    let padded = format!("{unpadded}{}", "=".repeat((4 - unpadded.len() % 4) % 4));
    let bytes = STANDARD
        .decode(&padded)
        .or_else(|_| URL_SAFE.decode(&padded))
        .ok()?;
    bytes.try_into().ok()
}

/// The single sign-on settings: all of `OIDC_ISSUER`, `OIDC_CLIENT_ID` and
/// `OIDC_CLIENT_SECRET`, or none of them (off: `Ok(None)`). `Err`: a problem
/// was reported. The client secret is never echoed.
fn read_oidc(
    get: &impl Fn(&str) -> Option<String>,
    public_url: Option<&Origin>,
    fail: &mut impl FnMut(&'static str, &str),
) -> Result<Option<OidcSettings>, ()> {
    let issuer = get("OIDC_ISSUER");
    let client_id = get("OIDC_CLIENT_ID");
    let client_secret = get("OIDC_CLIENT_SECRET");
    let name = get("OIDC_NAME");
    let signup = get("OIDC_SIGNUP");
    if issuer.is_none() && client_id.is_none() && client_secret.is_none() {
        let mut ok = true;
        for (variable, value) in [("OIDC_NAME", &name), ("OIDC_SIGNUP", &signup)] {
            if value.is_some() {
                fail(
                    variable,
                    "is set, but single sign-on is off: set OIDC_ISSUER, OIDC_CLIENT_ID and \
                     OIDC_CLIENT_SECRET too",
                );
                ok = false;
            }
        }
        return if ok { Ok(None) } else { Err(()) };
    }
    let mut ok = true;
    // Kalibri has no open sign-up (concept/security-and-privacy.md 4.4).
    if let Some(value) = &signup
        && !value.trim().eq_ignore_ascii_case("invited")
    {
        fail(
            "OIDC_SIGNUP",
            "must be invited (or unset): accounts through the provider come with an invitation only",
        );
        ok = false;
    }
    let issuer = match issuer {
        None => {
            fail(
                "OIDC_ISSUER",
                "required for single sign-on, e.g. https://id.example.org",
            );
            ok = false;
            None
        }
        Some(value) => match parse_issuer(value.trim(), public_url) {
            Ok(issuer) => Some(issuer),
            Err(message) => {
                fail("OIDC_ISSUER", message);
                ok = false;
                None
            }
        },
    };
    let client_id = match client_id.map(|id| id.trim().to_owned()) {
        Some(id) if id.len() <= 255 && !id.chars().any(char::is_control) => Some(id),
        Some(_) => {
            fail(
                "OIDC_CLIENT_ID",
                "must be at most 255 characters without control characters",
            );
            ok = false;
            None
        }
        None => {
            fail(
                "OIDC_CLIENT_ID",
                "required for single sign-on: the client ID the provider gave Kalibri",
            );
            ok = false;
            None
        }
    };
    let client_secret = if let Some(secret) = client_secret {
        Some(Secret::new(secret.trim().to_owned()))
    } else {
        fail(
            "OIDC_CLIENT_SECRET",
            "required for single sign-on: the client secret the provider gave Kalibri",
        );
        ok = false;
        None
    };
    let name = match name.map(|name| name.trim().to_owned()) {
        None => None,
        Some(name) if name.chars().count() <= OIDC_NAME_MAX && !crate::text::has_hidden(&name) => {
            Some(name)
        }
        Some(_) => {
            fail(
                "OIDC_NAME",
                "must be at most 40 characters without control or invisible characters",
            );
            ok = false;
            None
        }
    };
    match (ok, issuer, client_id, client_secret) {
        (true, Some(issuer), Some(client_id), Some(client_secret)) => Ok(Some(OidcSettings {
            issuer,
            client_id,
            client_secret,
            name,
        })),
        _ => Err(()),
    }
}

/// An issuer URL: `https://`, without query, fragment or credentials; none at
/// all while `PUBLIC_URL` is plain HTTP at a private address. Plain
/// `http://` only for a provider at a loopback address or while `PUBLIC_URL` is
/// itself local development (both decided in [`crate::origin`]). Kept as typed:
/// a trailing slash matters, the provider's own `issuer` must be the same.
fn parse_issuer(value: &str, public_url: Option<&Origin>) -> Result<String, &'static str> {
    const FORM: &str = "must be the provider's https:// address, e.g. https://id.example.org";
    if public_url.is_some_and(Origin::is_unencrypted) {
        return Err(
            "single sign-on needs a PUBLIC_URL with https://: its codes and the session would \
             cross the network unencrypted",
        );
    }
    let url = openidconnect::url::Url::parse(value).map_err(|_| FORM)?;
    if url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.host_str().is_none_or(str::is_empty)
    {
        return Err(FORM);
    }
    match url.scheme() {
        "https" => Ok(value.to_owned()),
        "http" => {
            let loopback = url.host_str().is_some_and(origin::is_loopback_host);
            let development = public_url.is_some_and(Origin::is_local_development);
            if loopback || development {
                Ok(value.to_owned())
            } else {
                Err(
                    "must be https:// (http:// only for a provider at a loopback address, or \
                     while PUBLIC_URL is one)",
                )
            }
        }
        _ => Err(FORM),
    }
}

/// Optional; when set it must hold the built web app.
fn parse_static_dir(value: Option<&str>) -> Result<Option<PathBuf>, &'static str> {
    let Some(value) = value else {
        return Ok(None);
    };
    let dir = PathBuf::from(value.trim());
    if dir.join("index.html").is_file() {
        Ok(Some(dir))
    } else {
        Err("must be a directory that contains index.html (the built web app)")
    }
}

/// `https://host[:port]`; plain `http://` only for a loopback origin (see
/// [`Origin::is_local_development`]) and, unencrypted, at an IP address of a
/// private network, rebuilt from the parsed address ([`Origin::private_network`]).
fn parse_public_url(value: &str) -> Result<Origin, &'static str> {
    let origin = Origin::parse(value)?;
    if origin.scheme == Scheme::Http && !origin.is_local_development() {
        return origin.private_network();
    }
    Ok(origin)
}

fn parse_networks(value: &str) -> Result<Vec<IpNet>, String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            entry
                .parse::<IpNet>()
                .or_else(|_| entry.parse::<std::net::IpAddr>().map(IpNet::from))
                .map_err(|_| entry.to_owned())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn lookup(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        move |name| map.get(name).cloned()
    }

    const DB: (&str, &str) = ("DATABASE_URL", "postgres://kalibri@db:5432/kalibri");
    /// `kalibri-TEST-only-not-a-real-key` in base64.
    const KEY: (&str, &str) = ("SECRET_KEY", "a2FsaWJyaS1URVNULW9ubHktbm90LWEtcmVhbC1rZXk=");
    /// `kalibri-TEST-data-key-not-a-key!` in base64.
    const DATA: (&str, &str) = ("DATA_KEY", "a2FsaWJyaS1URVNULWRhdGEta2V5LW5vdC1hLWtleSE=");
    /// A `SECRETS_DIR` that does not exist.
    const NO_DIR: (&str, &str) = ("SECRETS_DIR", "/nonexistent-kalibri-secrets");

    #[test]
    fn database_url_is_required_and_never_echoed() {
        for bad in ["", "mysql://user:hunter2-hunter2@db/kalibri"] {
            let error = Config::from_lookup(lookup(&[("DATABASE_URL", bad)])).unwrap_err();
            assert_eq!(error.0[0].variable, "DATABASE_URL");
            assert!(!error.to_string().contains("hunter2"), "{error}");
        }
        let url = "postgresql://kalibri:hunter2-hunter2@db/kalibri";
        let config = Config::from_lookup(lookup(&[("DATABASE_URL", url), NO_DIR])).unwrap();
        assert_eq!(config.database_url.expose(), url);
        assert!(!format!("{config:?}").contains("hunter2"));
    }

    #[test]
    fn database_password_precedence() {
        let dir = crate::secrets_dir::tests::TempDir::new("config-db-password");
        std::fs::write(dir.0.join(DB_PASSWORD_FILE), "from-file\n").unwrap();
        let resolve =
            |pairs: &[(&str, &str)], secrets: &Path| read_database_url(&lookup(pairs), secrets);
        let none = Path::new(NO_DIR.1);
        // 1. A password in the URL wins.
        let (url, source) = resolve(
            &[
                ("DATABASE_URL", "postgres://kalibri:in-url@db:5432/kalibri"),
                ("DATABASE_PASSWORD", "from-env"),
            ],
            dir.0.as_path(),
        )
        .unwrap();
        assert_eq!(url.expose(), "postgres://kalibri:in-url@db:5432/kalibri");
        assert_eq!(source, Some(Source::Env("DATABASE_URL")));
        // 2. Then DATABASE_PASSWORD, encoded for the URL.
        let (url, source) =
            resolve(&[DB, ("DATABASE_PASSWORD", "p@ss/w:rd")], dir.0.as_path()).unwrap();
        assert_eq!(
            url.expose(),
            "postgres://kalibri:p%40ss%2Fw%3Ard@db:5432/kalibri"
        );
        assert_eq!(source, Some(Source::Env("DATABASE_PASSWORD")));
        // 3. Then the file in SECRETS_DIR.
        let (url, source) = resolve(&[DB], dir.0.as_path()).unwrap();
        assert_eq!(url.expose(), "postgres://kalibri:from-file@db:5432/kalibri");
        assert_eq!(source, Some(Source::File(dir.0.join(DB_PASSWORD_FILE))));
        // 4. Else no password at all (also without the folder).
        let (url, source) = resolve(&[DB], none).unwrap();
        assert_eq!(url.expose(), DB.1);
        assert_eq!(source, None);
        // A password that cannot go into the URL is reported without the password.
        let error = resolve(
            &[
                ("DATABASE_URL", "postgres:///kalibri"),
                ("DATABASE_PASSWORD", "hunter2-hunter2"),
            ],
            none,
        )
        .unwrap_err();
        assert!(!error.contains("hunter2"), "{error}");
        // An empty file is an error, not "no password".
        std::fs::write(dir.0.join(DB_PASSWORD_FILE), "\n").unwrap();
        assert!(
            resolve(&[DB], dir.0.as_path())
                .unwrap_err()
                .contains("empty")
        );
    }

    #[test]
    fn defaults_apply() {
        // Empty values count as not set.
        let config = Config::from_lookup(lookup(&[("PUBLIC_URL", "  "), DB, NO_DIR])).unwrap();
        assert_eq!(config.public_url, DEFAULT_PUBLIC_URL);
        assert!(config.public_url_is_default);
        assert_eq!(config.bind_addr.port(), 8080);
        assert_eq!(config.trusted_proxies.len(), 0);
        assert_eq!(config.log_level, LevelFilter::INFO);
        assert_eq!(config.log_format, LogFormat::Json);
        assert_eq!(config.static_dir, None);
        assert!(config.initial_admin_password.is_none());
        assert_eq!(config.default_language, "de");
        // On this machine without a key or a secrets folder: the development key.
        assert_eq!(config.secret_key.expose(), DEV_SECRET_KEY);
        assert_eq!(config.secret_key_source, Source::Development);
        assert_eq!(config.data_key.expose(), DEV_DATA_KEY);
        assert!(!config.second_factor_off);
        let config = Config::from_lookup(lookup(&[
            ("PUBLIC_URL", "https://kalibri.example.org"),
            DB,
            KEY,
            DATA,
        ]))
        .unwrap();
        assert_eq!(config.public_url, "https://kalibri.example.org");
        assert!(!config.public_url_is_default);
    }

    #[test]
    fn all_problems_are_reported_together() {
        let error = Config::from_lookup(lookup(&[
            ("PUBLIC_URL", "http://example.org"),
            ("DATABASE_URL", "nope"),
            ("BIND_ADDR", "nope"),
            ("TRUSTED_PROXIES", "10.0.0.0/8, banana"), // repo-check: allow (test fixture)
            ("LOG_LEVEL", "loud"),
            ("LOG_FORMAT", "xml"),
            ("STATIC_DIR", "/nonexistent-kalibri-build"),
            ("INITIAL_ADMIN_PASSWORD", "short-pw"),
            ("DEFAULT_LANGUAGE", "fr"),
            ("SECRET_KEY", "too-short"),
            ("DATA_KEY", "too-short"),
            ("REQUIRE_SECOND_FACTOR", "no"),
        ]))
        .unwrap_err();
        let variables: Vec<_> = error.0.iter().map(|p| p.variable).collect();
        assert_eq!(
            variables,
            [
                "PUBLIC_URL",
                "DATABASE_URL",
                "SECRET_KEY",
                "DATA_KEY",
                "REQUIRE_SECOND_FACTOR",
                "BIND_ADDR",
                "TRUSTED_PROXIES",
                "LOG_LEVEL",
                "LOG_FORMAT",
                "STATIC_DIR",
                "INITIAL_ADMIN_PASSWORD",
                "DEFAULT_LANGUAGE"
            ]
        );
    }

    #[test]
    fn initial_admin_password_follows_the_password_rules_and_is_never_echoed() {
        for (value, message) in [
            ("short-pw", "at least 12 characters"),
            ("password1234", "common password"),
            ("Admin", "at least 12"),
        ] {
            let error =
                Config::from_lookup(lookup(&[DB, NO_DIR, ("INITIAL_ADMIN_PASSWORD", value)]))
                    .unwrap_err();
            assert_eq!(error.0[0].variable, "INITIAL_ADMIN_PASSWORD");
            assert!(error.to_string().contains(message), "{error}");
            assert!(!error.to_string().contains(value), "{error}");
        }
        let passphrase = "a long enough initial passphrase";
        let config = Config::from_lookup(lookup(&[
            DB,
            NO_DIR,
            ("INITIAL_ADMIN_PASSWORD", passphrase),
        ]))
        .unwrap();
        assert_eq!(
            config
                .initial_admin_password
                .as_ref()
                .map(|p| p.expose().as_str()),
            Some(passphrase)
        );
        assert!(!format!("{config:?}").contains(passphrase));
        // Empty counts as not set: generated.
        let config =
            Config::from_lookup(lookup(&[DB, NO_DIR, ("INITIAL_ADMIN_PASSWORD", "")])).unwrap();
        assert!(config.initial_admin_password.is_none());
    }

    #[test]
    fn default_language_is_one_of_the_apps() {
        let config =
            Config::from_lookup(lookup(&[DB, NO_DIR, ("DEFAULT_LANGUAGE", " EN ")])).unwrap();
        assert_eq!(config.default_language, "en");
        let error =
            Config::from_lookup(lookup(&[DB, NO_DIR, ("DEFAULT_LANGUAGE", "de-CH")])).unwrap_err();
        assert_eq!(error.0[0].variable, "DEFAULT_LANGUAGE");
    }

    #[test]
    fn secret_key_comes_from_the_environment_a_file_or_the_development_key() {
        let https = ("PUBLIC_URL", "https://kalibri.example.org");
        let config = Config::from_lookup(lookup(&[https, DB, KEY, DATA])).unwrap();
        assert_eq!(
            config.secret_key.expose(),
            b"kalibri-TEST-only-not-a-real-key"
        );
        assert_eq!(config.secret_key_source, Source::Env("SECRET_KEY"));
        // Never echoed, also not in the debug output.
        assert!(!format!("{config:?}").contains("kalibri-TEST"));
        // Unpadded and URL-safe forms are the same key.
        let unpadded = ("SECRET_KEY", "a2FsaWJyaS1URVNULW9ubHktbm90LWEtcmVhbC1rZXk");
        let config = Config::from_lookup(lookup(&[https, DB, unpadded, DATA])).unwrap();
        assert_eq!(
            config.secret_key.expose(),
            b"kalibri-TEST-only-not-a-real-key"
        );
        // A wrong length is refused without echoing it.
        let short = ("SECRET_KEY", "c2hvcnQta2V5LXZhbHVl");
        let error = Config::from_lookup(lookup(&[https, DB, short])).unwrap_err();
        assert_eq!(error.0[0].variable, "SECRET_KEY");
        assert!(!error.to_string().contains("c2hvcnQ"), "{error}");
        // The public development key only on this machine.
        let dev = ("SECRET_KEY", "a2FsaWJyaS1kZXYtb25seS1ub3QtYS1zZWNyZXQtMDE=");
        let error = Config::from_lookup(lookup(&[https, DB, dev])).unwrap_err();
        assert!(error.to_string().contains("development key"), "{error}");
        let config = Config::from_lookup(lookup(&[DB, dev])).unwrap();
        assert_eq!(config.secret_key.expose(), DEV_SECRET_KEY);
        // Unset, no secrets folder, not on this machine: refused.
        let error = Config::from_lookup(lookup(&[https, DB, NO_DIR])).unwrap_err();
        assert_eq!(error.0[0].variable, "SECRET_KEY");
    }

    #[test]
    fn secret_key_is_generated_once_into_the_secrets_folder() {
        let dir = crate::secrets_dir::tests::TempDir::new("config-key");
        let path = dir.0.to_str().unwrap().to_owned();
        let settings = [
            ("PUBLIC_URL", "https://kalibri.example.org"),
            DB,
            ("SECRETS_DIR", path.as_str()),
        ];
        let first = Config::from_lookup(lookup(&settings)).unwrap();
        assert_eq!(
            first.secret_key_source,
            Source::Generated(dir.0.join(SECRET_KEY_FILE))
        );
        let again = Config::from_lookup(lookup(&settings)).unwrap();
        assert_eq!(again.secret_key.expose(), first.secret_key.expose());
        assert_eq!(
            again.secret_key_source,
            Source::File(dir.0.join(SECRET_KEY_FILE))
        );
        // A folder wins over the development key on this machine too.
        let local = Config::from_lookup(lookup(&[DB, ("SECRETS_DIR", path.as_str())])).unwrap();
        assert_eq!(local.secret_key.expose(), first.secret_key.expose());
    }

    #[test]
    fn data_key_file_is_read_like_secret_key_and_differs_from_it() {
        let https = ("PUBLIC_URL", "https://kalibri.example.org");
        let config = Config::from_lookup(lookup(&[https, DB, KEY, DATA])).unwrap();
        assert_eq!(
            config.data_key.expose(),
            b"kalibri-TEST-data-key-not-a-key!"
        );
        assert_eq!(config.data_key_source, Source::Env("DATA_KEY"));
        assert!(!format!("{config:?}").contains("kalibri-TEST"));
        // Unset, no secrets folder, not on this machine: refused, as SECRET_KEY.
        let error = Config::from_lookup(lookup(&[https, DB, KEY, NO_DIR])).unwrap_err();
        assert_eq!(error.0.len(), 1, "{error}");
        assert_eq!(error.0[0].variable, "DATA_KEY");
        // Never the same key as SECRET_KEY, never echoed.
        let same = ("DATA_KEY", KEY.1);
        let error = Config::from_lookup(lookup(&[https, DB, KEY, same])).unwrap_err();
        assert_eq!(error.0[0].variable, "DATA_KEY");
        assert!(error.to_string().contains("differ"), "{error}");
        assert!(!error.to_string().contains(KEY.1), "{error}");
        // A development key, either one, only on this machine.
        for dev in [
            "a2FsaWJyaS1kZXYtb25seS1kYXRhLWtleS1ub3QtMDE=",
            "a2FsaWJyaS1kZXYtb25seS1ub3QtYS1zZWNyZXQtMDE=",
        ] {
            let error =
                Config::from_lookup(lookup(&[https, DB, KEY, ("DATA_KEY", dev)])).unwrap_err();
            assert!(error.to_string().contains("development key"), "{error}");
        }
        let local = Config::from_lookup(lookup(&[DB, NO_DIR])).unwrap();
        assert_eq!(local.data_key.expose(), DEV_DATA_KEY);
        assert_eq!(local.data_key_source, Source::Development);
        assert_ne!(local.data_key.expose(), local.secret_key.expose());

        // Generated once into the secrets folder, next to secret_key and not the same.
        let dir = crate::secrets_dir::tests::TempDir::new("config-data-key");
        let path = dir.0.to_str().unwrap().to_owned();
        let settings = [https, DB, ("SECRETS_DIR", path.as_str())];
        let first = Config::from_lookup(lookup(&settings)).unwrap();
        assert_eq!(
            first.data_key_source,
            Source::Generated(dir.0.join(DATA_KEY_FILE))
        );
        assert_ne!(first.data_key.expose(), first.secret_key.expose());
        let again = Config::from_lookup(lookup(&settings)).unwrap();
        assert_eq!(again.data_key.expose(), first.data_key.expose());
        assert_eq!(
            again.data_key_source,
            Source::File(dir.0.join(DATA_KEY_FILE))
        );
        assert_eq!(again.secrets_dir, dir.0);

        // `kalibri admin` reads the same file and never makes one.
        let get = lookup(&settings);
        let (key, source) = read_data_key(&get, &dir.0).unwrap();
        assert_eq!(key.expose(), first.data_key.expose());
        assert_eq!(source, Source::File(dir.0.join(DATA_KEY_FILE)));
        let empty = crate::secrets_dir::tests::TempDir::new("config-data-key-cli");
        let error = read_data_key(&lookup(&[https]), &empty.0).unwrap_err();
        assert!(error.contains("does not exist"), "{error}");
        assert!(!empty.0.join(DATA_KEY_FILE).exists());
    }

    #[test]
    fn require_second_factor_can_only_be_switched_off() {
        for (value, off) in [("off", true), (" OFF ", true), ("", false)] {
            let config =
                Config::from_lookup(lookup(&[DB, NO_DIR, ("REQUIRE_SECOND_FACTOR", value)]))
                    .unwrap();
            assert_eq!(config.second_factor_off, off, "{value:?}");
        }
        for value in ["on", "false", "0"] {
            let error =
                Config::from_lookup(lookup(&[DB, NO_DIR, ("REQUIRE_SECOND_FACTOR", value)]))
                    .unwrap_err();
            assert_eq!(error.0[0].variable, "REQUIRE_SECOND_FACTOR");
        }
    }

    #[test]
    fn public_url_rules() {
        let url = |value| parse_public_url(value).map(|origin| origin.to_string());
        assert_eq!(
            url("https://a.example/"),
            Ok("https://a.example".to_owned())
        );
        assert_eq!(
            url("https://a.example:8443"),
            Ok("https://a.example:8443".to_owned())
        );
        assert_eq!(
            url("http://localhost:5173"),
            Ok("http://localhost:5173".to_owned())
        );
        // As browsers send it in `Origin`.
        assert_eq!(
            url("HTTPS://Kalibri.Example.ORG:443/"),
            Ok("https://kalibri.example.org".to_owned())
        );
        assert_eq!(
            url("http://LocalHost:80"),
            Ok("http://localhost".to_owned())
        );
        assert_eq!(
            url("https://[2001:DB8::1]:443"),
            Ok("https://[2001:db8::1]".to_owned())
        );
        assert_eq!(
            url("http://127.0.0.1:8080"),
            Ok("http://127.0.0.1:8080".to_owned())
        );
        assert_eq!(url("http://[::1]"), Ok("http://[::1]".to_owned()));
        assert!(parse_public_url("http://a.example").is_err());
        assert!(parse_public_url("http://localhost.example.org").is_err());
        assert!(parse_public_url("https://a.example/app").is_err());
        assert!(parse_public_url("https://user@a.example").is_err());
        assert!(parse_public_url("a.example").is_err());
    }

    /// Plain HTTP at a private address (M0.14b): RFC 1918 and `fc00::/7` only,
    /// written as browsers write it, whatever was typed.
    #[test]
    fn plain_http_only_at_an_ip_address_of_a_private_network() {
        let url = |value| parse_public_url(value).map(|origin| origin.to_string());
        for private in [
            "http://192.168.10.20:8080",
            "http://192.168.0.0",          // repo-check: allow (example)
            "http://192.168.255.255:8080", // repo-check: allow (example)
            "http://10.0.0.5",             // repo-check: allow (example)
            "http://10.255.255.254",       // repo-check: allow (example)
            "http://172.16.0.1:8080",      // repo-check: allow (example)
            "http://172.31.255.254",       // repo-check: allow (example)
            "http://[fd12:3456::20]:8080",
            "http://[fc00::1]",
            "http://[fdff:ffff::1]",
        ] {
            assert_eq!(url(private), Ok(private.to_owned()), "{private}");
            assert!(parse_public_url(private).unwrap().is_private_network());
        }
        for (typed, origin) in [
            ("HTTP://192.168.10.20:80/", "http://192.168.10.20"),
            ("http://192.168.10.20:08080", "http://192.168.10.20:8080"),
            ("http://[FD12:0:0:0:0:0:0:1]:8080", "http://[fd12::1]:8080"),
            ("http://[fd12::0001]", "http://[fd12::1]"),
            ("http://[fd12::1.2.3.4]", "http://[fd12::102:304]"),
        ] {
            assert_eq!(url(typed), Ok(origin.to_owned()), "{typed}");
        }
        // Not public, not shared or link-local, not a name, no other way to write an address,
        // and nothing but scheme, host and port.
        for refused in [
            "http://8.8.8.8:8080",
            "http://203.0.113.20",
            "http://172.15.255.254", // repo-check: allow (example)
            "http://172.32.0.1",
            "http://100.64.0.1", // repo-check: allow (example)
            "http://169.254.1.1",
            "http://0.0.0.0:8080",
            "http://255.255.255.255",
            "http://192.168.10.20.example.org",
            "http://192.168.10",
            "http://0xc0a80a14",
            "http://3232238100",
            "http://192.168.010.020", // repo-check: allow (example)
            "http://192.168.10.20.",
            "http://kalibri.local",
            "http://kalibri.home.arpa:8080",
            "http://[2001:db8::1]",
            "http://[fe80::1]",
            "http://[fe80::1%25eth0]:8080",
            "http://[fd12::1%25eth0]:8080",
            "http://[::ffff:192.168.10.20]",
            "http://[::]",
            "http://[fd12::1",
            "http://[fd12::1:8080",
            "http://fd12::1",
            "http://fd12::1]:8080",
            "http://[fd12::1]x:8080",
            "http://[",
            "http://[]:8080",
            "http://192.168.10.20:80x",
            "http://192.168.10.20:8080:1",
            "http://192.168.10.20:",
            "http://192.168.10.20:0",
            "http://192.168.10.20:+8080",
            "http://192.168.10.20:65536",
            "http://user@192.168.10.20:8080",
            "http://user:pw@192.168.10.20",
            "http://192.168.10.20:8080/kalibri",
            "http://192.168.10.20/?x=1",
            "http://192.168.10.20#x",
            "http://192.168.10.20\\x",
            "http://192.168.10.20 :8080",
            "ws://192.168.10.20",
        ] {
            assert!(parse_public_url(refused).is_err(), "{refused}");
        }
        // A name or public address gets the reason, not a bare "invalid".
        assert_eq!(
            parse_public_url("http://kalibri.local"),
            Err(origin::NEEDS_HTTPS)
        );
    }

    #[test]
    fn without_https_no_proxy_is_believed_no_single_sign_on_and_no_development_key() {
        let home = ("PUBLIC_URL", "http://192.168.10.20:8080");
        let proxies = ("TRUSTED_PROXIES", "203.0.113.0/24");
        let config = Config::from_lookup(lookup(&with(&[proxies]))).unwrap();
        assert_eq!(config.trusted_proxies.len(), 1);
        let config = Config::from_lookup(lookup(&[home, DB, KEY, DATA, proxies])).unwrap();
        assert_eq!(config.public_url, "http://192.168.10.20:8080");
        assert!(config.public_origin.is_unencrypted());
        assert_eq!(config.trusted_proxies, Vec::<IpNet>::new());

        let mut pairs = vec![home, DB, KEY, DATA];
        pairs.extend_from_slice(&OIDC);
        let error = Config::from_lookup(lookup(&pairs)).unwrap_err();
        assert_eq!(error.0.len(), 1, "{error}");
        assert_eq!(error.0[0].variable, "OIDC_ISSUER");
        assert!(error.to_string().contains("https://"), "{error}");
        // Not even a provider on this machine.
        pairs.retain(|(name, _)| *name != "OIDC_ISSUER");
        pairs.push(("OIDC_ISSUER", "http://localhost:9000"));
        assert_eq!(
            Config::from_lookup(lookup(&pairs)).unwrap_err().0[0].variable,
            "OIDC_ISSUER"
        );

        // The public development key stays on loopback, set or as the fallback.
        let dev = ("SECRET_KEY", "a2FsaWJyaS1kZXYtb25seS1ub3QtYS1zZWNyZXQtMDE=");
        let error = Config::from_lookup(lookup(&[home, DB, dev])).unwrap_err();
        assert!(error.to_string().contains("development key"), "{error}");
        let error = Config::from_lookup(lookup(&[home, DB, NO_DIR])).unwrap_err();
        assert_eq!(error.0[0].variable, "SECRET_KEY");
    }

    #[test]
    fn trusted_proxies_accept_ranges_and_single_addresses() {
        let networks = parse_networks("10.0.0.0/8, 192.168.1.5 ,::1").unwrap(); // repo-check: allow (test fixture)
        assert_eq!(networks.len(), 3);
    }

    const OIDC: [(&str, &str); 3] = [
        ("OIDC_ISSUER", "https://id.example.org"),
        ("OIDC_CLIENT_ID", "kalibri"),
        ("OIDC_CLIENT_SECRET", "not-a-real-secret"),
    ];

    fn with(extra: &[(&'static str, &'static str)]) -> Vec<(&'static str, &'static str)> {
        let mut pairs = vec![("PUBLIC_URL", "https://kalibri.example.org"), DB, KEY, DATA];
        pairs.extend_from_slice(extra);
        pairs
    }

    #[test]
    fn single_sign_on_is_off_unless_configured() {
        assert!(
            Config::from_lookup(lookup(&with(&[])))
                .unwrap()
                .oidc
                .is_none()
        );
        let mut pairs = with(&OIDC);
        pairs.push(("OIDC_NAME", "Example ID"));
        let config = Config::from_lookup(lookup(&pairs)).unwrap();
        let oidc = config.oidc.as_ref().unwrap();
        assert_eq!(oidc.issuer, "https://id.example.org");
        assert_eq!(oidc.client_id, "kalibri");
        assert_eq!(oidc.name.as_deref(), Some("Example ID"));
        assert!(!format!("{config:?}").contains("not-a-real-secret"));
        // `invited` is the only sign-up there is.
        pairs.push(("OIDC_SIGNUP", " Invited "));
        assert!(Config::from_lookup(lookup(&pairs)).is_ok());
    }

    #[test]
    fn single_sign_on_needs_all_three_settings_and_no_open_sign_up() {
        let error = Config::from_lookup(lookup(&with(&[(
            "OIDC_CLIENT_SECRET",
            "not-a-real-secret",
        )])))
        .unwrap_err();
        let variables: Vec<_> = error.0.iter().map(|p| p.variable).collect();
        assert_eq!(variables, ["OIDC_ISSUER", "OIDC_CLIENT_ID"]);
        assert!(!error.to_string().contains("not-a-real-secret"));

        for variable in ["OIDC_NAME", "OIDC_SIGNUP"] {
            let error = Config::from_lookup(lookup(&with(&[(variable, "invited")]))).unwrap_err();
            assert_eq!(error.0[0].variable, variable);
        }
        let mut open = with(&OIDC);
        open.push(("OIDC_SIGNUP", "open"));
        let error = Config::from_lookup(lookup(&open)).unwrap_err();
        assert_eq!(error.0[0].variable, "OIDC_SIGNUP");

        let mut hidden = with(&OIDC);
        hidden.push(("OIDC_NAME", "Pocket\u{202e}ID"));
        let error = Config::from_lookup(lookup(&hidden)).unwrap_err();
        assert_eq!(error.0[0].variable, "OIDC_NAME");
    }

    #[test]
    fn the_issuer_is_https_unless_on_a_loopback_address() {
        let https = Origin::parse("https://kalibri.example.org").unwrap();
        let local = Origin::parse("http://localhost:8080").unwrap();
        assert!(parse_issuer("https://id.example.org/realms/home", Some(&https)).is_ok());
        assert!(parse_issuer("http://127.0.0.1:9000", Some(&https)).is_ok());
        assert!(parse_issuer("http://localhost:9000", Some(&https)).is_ok());
        assert!(parse_issuer("http://[::1]:9000", Some(&https)).is_ok());
        // Development on this machine may use a provider in the dev network.
        assert!(parse_issuer("http://oidc:9090", Some(&local)).is_ok());
        assert!(parse_issuer("http://oidc:9090", Some(&https)).is_err());
        assert!(parse_issuer("http://192.168.1.5", Some(&https)).is_err()); // repo-check: allow (test fixture)
        // Plain HTTP at a private address is no development: its provider needs https://.
        let home = parse_public_url("http://192.168.10.20:8080").unwrap();
        assert!(parse_issuer("http://oidc:9090", Some(&home)).is_err());
        for bad in [
            "id.example.org",
            "ftp://id.example.org",
            "https://id.example.org/?x=1",
            "https://id.example.org/#x",
            "https://user:pw@id.example.org",
        ] {
            assert!(parse_issuer(bad, Some(&https)).is_err(), "{bad}");
        }
        // Kept as typed.
        assert_eq!(
            parse_issuer("https://id.example.org/", Some(&https)).as_deref(),
            Ok("https://id.example.org/")
        );
    }
}
