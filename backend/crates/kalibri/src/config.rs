//! Settings from environment variables, read once at startup.
//!
//! Every problem is collected and reported together, so an operator fixes the
//! whole file in one go instead of one error per restart.

use std::{fmt, net::SocketAddr, path::PathBuf};

use ipnet::IpNet;
use tracing::level_filters::LevelFilter;

use crate::secret::Secret;

const DEFAULT_BIND_ADDR: &str = "0.0.0.0:8080";

/// `PUBLIC_URL` when it is not set: the quick start on this machine.
pub const DEFAULT_PUBLIC_URL: &str = "http://localhost:8080";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    Json,
    Text,
}

#[derive(Debug, Clone)]
pub struct Config {
    /// The one public origin, without a trailing slash, e.g. `https://example.org`.
    pub public_url: String,
    /// `PUBLIC_URL` was not set and [`DEFAULT_PUBLIC_URL`] is used.
    pub public_url_is_default: bool,
    /// `postgres://...`, usually with the password.
    pub database_url: Secret<String>,
    pub bind_addr: SocketAddr,
    /// Peers allowed to set `X-Forwarded-For`. Empty means the header is ignored.
    pub trusted_proxies: Vec<IpNet>,
    pub log_level: LevelFilter,
    pub log_format: LogFormat,
    /// The built web app (`SvelteKit` static build with `index.html`). `None`:
    /// the server answers the API only.
    pub static_dir: Option<PathBuf>,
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
            None => Some(DEFAULT_PUBLIC_URL.to_owned()),
            Some(value) => parse_public_url(value.trim())
                .map_err(|message| fail("PUBLIC_URL", message))
                .ok(),
        };

        let database_url = parse_database_url(get("DATABASE_URL").as_deref())
            .map_err(|message| fail("DATABASE_URL", message))
            .ok();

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

        match (
            public_url,
            database_url,
            bind_addr,
            trusted_proxies,
            log_level,
            log_format,
            static_dir,
        ) {
            (
                Some(public_url),
                Some(database_url),
                Some(bind_addr),
                Some(trusted_proxies),
                Some(log_level),
                Some(log_format),
                Some(static_dir),
            ) => Ok(Self {
                public_url,
                public_url_is_default,
                database_url,
                bind_addr,
                trusted_proxies,
                log_level,
                log_format,
                static_dir,
            }),
            _ => Err(ConfigError(problems)),
        }
    }

    /// Logs the hints for settings left at their defaults. Call once logging is
    /// set up.
    pub fn log_hints(&self) {
        if self.public_url_is_default {
            tracing::warn!(
                public_url = DEFAULT_PUBLIC_URL,
                "PUBLIC_URL is not set, so the app works only when opened as {DEFAULT_PUBLIC_URL}; \
                 set PUBLIC_URL to the https:// address users open"
            );
        }
    }
}

/// Required. The value is never echoed: it usually holds the password.
fn parse_database_url(value: Option<&str>) -> Result<Secret<String>, &'static str> {
    let value = value
        .ok_or("required, e.g. postgres://user:password@host:5432/dbname")?
        .trim();
    if !(value.starts_with("postgres://") || value.starts_with("postgresql://")) {
        return Err("must start with postgres:// or postgresql://");
    }
    Ok(Secret::new(value.to_owned()))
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

/// `https://host[:port]` only; plain `http://` is accepted for localhost.
/// Returns the origin as browsers serialise it in `Origin`: scheme and host
/// lower-case, no default port (443, 80), no trailing slash.
fn parse_public_url(value: &str) -> Result<String, &'static str> {
    const ORIGIN_ONLY: &str = "must be an origin only: scheme, host and optional port, no path";
    let (scheme, rest) = value
        .split_once("://")
        .ok_or("must start with https:// (http://localhost is allowed for development)")?;
    let scheme = scheme.to_ascii_lowercase();
    let authority = rest.strip_suffix('/').unwrap_or(rest).to_ascii_lowercase();
    let authority = authority.as_str();
    if authority.is_empty()
        || authority.contains(['/', '?', '#', '@'])
        || authority.contains(char::is_whitespace)
    {
        return Err(ORIGIN_ONLY);
    }
    let host = if authority.starts_with('[') {
        authority
            .split_once(']')
            .map_or(authority, |(host, _)| host)
    } else {
        authority.split(':').next().unwrap_or(authority)
    };
    match scheme.as_str() {
        "https" => {}
        "http" if host == "localhost" => {}
        _ => return Err("must be https:// (http:// is allowed only for localhost)"),
    }
    let default_port = if scheme == "https" { ":443" } else { ":80" };
    let authority = authority.strip_suffix(default_port).unwrap_or(authority);
    Ok(format!("{scheme}://{authority}"))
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

    #[test]
    fn database_url_is_required_and_never_echoed() {
        for bad in ["", "mysql://user:hunter2-hunter2@db/kalibri"] {
            let error = Config::from_lookup(lookup(&[("DATABASE_URL", bad)])).unwrap_err();
            assert_eq!(error.0[0].variable, "DATABASE_URL");
            assert!(!error.to_string().contains("hunter2"), "{error}");
        }
        let url = "postgresql://kalibri:hunter2-hunter2@db/kalibri";
        let config = Config::from_lookup(lookup(&[("DATABASE_URL", url)])).unwrap();
        assert_eq!(config.database_url.expose(), url);
        assert!(!format!("{config:?}").contains("hunter2"));
    }

    #[test]
    fn defaults_apply() {
        // Empty values count as not set.
        let config = Config::from_lookup(lookup(&[("PUBLIC_URL", "  "), DB])).unwrap();
        assert_eq!(config.public_url, DEFAULT_PUBLIC_URL);
        assert!(config.public_url_is_default);
        assert_eq!(config.bind_addr.port(), 8080);
        assert_eq!(config.trusted_proxies.len(), 0);
        assert_eq!(config.log_level, LevelFilter::INFO);
        assert_eq!(config.log_format, LogFormat::Json);
        assert_eq!(config.static_dir, None);
        let config =
            Config::from_lookup(lookup(&[("PUBLIC_URL", "https://kalibri.example.org"), DB]))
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
        ]))
        .unwrap_err();
        let variables: Vec<_> = error.0.iter().map(|p| p.variable).collect();
        assert_eq!(
            variables,
            [
                "PUBLIC_URL",
                "DATABASE_URL",
                "BIND_ADDR",
                "TRUSTED_PROXIES",
                "LOG_LEVEL",
                "LOG_FORMAT",
                "STATIC_DIR"
            ]
        );
    }

    #[test]
    fn public_url_rules() {
        assert_eq!(
            parse_public_url("https://a.example/"),
            Ok("https://a.example".to_owned())
        );
        assert_eq!(
            parse_public_url("https://a.example:8443"),
            Ok("https://a.example:8443".to_owned())
        );
        assert_eq!(
            parse_public_url("http://localhost:5173"),
            Ok("http://localhost:5173".to_owned())
        );
        // As browsers send it in `Origin`.
        assert_eq!(
            parse_public_url("HTTPS://Kalibri.Example.ORG:443/"),
            Ok("https://kalibri.example.org".to_owned())
        );
        assert_eq!(
            parse_public_url("http://LocalHost:80"),
            Ok("http://localhost".to_owned())
        );
        assert_eq!(
            parse_public_url("https://[2001:DB8::1]:443"),
            Ok("https://[2001:db8::1]".to_owned())
        );
        assert!(parse_public_url("http://a.example").is_err());
        assert!(parse_public_url("https://a.example/app").is_err());
        assert!(parse_public_url("https://user@a.example").is_err());
        assert!(parse_public_url("a.example").is_err());
    }

    #[test]
    fn trusted_proxies_accept_ranges_and_single_addresses() {
        let networks = parse_networks("10.0.0.0/8, 192.168.1.5 ,::1").unwrap(); // repo-check: allow (test fixture)
        assert_eq!(networks.len(), 3);
    }
}
