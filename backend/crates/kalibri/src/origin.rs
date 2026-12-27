//! The app's one public origin (`PUBLIC_URL`), parsed once: scheme, host, port.
//!
//! The one place that decides what plain `http://` may do:
//!
//! - Development on this machine: plain `http://` on a **loopback** origin
//!   (`localhost`, `127.0.0.0/8`, `[::1]`), never merely because the URL starts
//!   with `http://`. Everything laxer for development (the public `SECRET_KEY`,
//!   an identity provider over `http://`) asks [`Origin::is_local_development`].
//! - Trying it at home (M0.14b): plain `http://` at an IP address of a private
//!   network, set on purpose ([`Origin::private_network`]). Only the cookie
//!   loses `Secure` and `__Host-` there, because browsers drop such cookies
//!   over plain HTTP; nothing of the development laxness applies.
//!
//! The session cookie ([`crate::auth::session::SessionCookie`]) and the
//! cross-site check ([`crate::csrf`]) both ask [`Origin`]. Single sign-on asks
//! [`is_loopback_host`] whether a provider may be reached over `http://`.

use std::{
    fmt,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    Http,
    Https,
}

impl Scheme {
    fn default_port(self) -> u16 {
        match self {
            Self::Http => 80,
            Self::Https => 443,
        }
    }
}

/// A web origin: scheme, lower-case host (IPv6 in brackets) and port as a
/// number (the default port filled in), so two spellings of one origin compare
/// equal and nothing else does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    pub scheme: Scheme,
    pub host: String,
    pub port: u16,
}

const ORIGIN_ONLY: &str = "must be an origin only: scheme, host and optional port, no path";

/// Why a plain `http://` origin is refused.
pub const NEEDS_HTTPS: &str = "must be https:// (http:// is allowed only for a loopback address and, \
     unencrypted, for an IP address of a private network such as 192.168.10.20; never for a name)";

impl Origin {
    /// Parses `scheme://host[:port]`; one trailing `/` is accepted (a URL as
    /// people type it). Only `http` and `https`.
    pub fn parse(value: &str) -> Result<Self, &'static str> {
        let (scheme, rest) = value.trim().split_once("://").ok_or(NEEDS_HTTPS)?;
        let scheme = match scheme.to_ascii_lowercase().as_str() {
            "https" => Scheme::Https,
            "http" => Scheme::Http,
            _ => return Err(NEEDS_HTTPS),
        };
        let authority = rest.strip_suffix('/').unwrap_or(rest).to_ascii_lowercase();
        if authority.is_empty()
            || authority.contains(['/', '?', '#', '@', '\\'])
            || authority.contains(|c: char| c.is_whitespace() || c.is_control())
        {
            return Err(ORIGIN_ONLY);
        }
        let (host, port) = if authority.starts_with('[') {
            let (host, after) = authority.split_once(']').ok_or(ORIGIN_ONLY)?;
            let host = format!("{host}]");
            let inner = &host[1..host.len() - 1];
            if inner.parse::<std::net::Ipv6Addr>().is_err() {
                return Err(ORIGIN_ONLY);
            }
            match after {
                "" => (host, None),
                _ => (host, Some(after.strip_prefix(':').ok_or(ORIGIN_ONLY)?)),
            }
        } else {
            match authority.split_once(':') {
                Some((host, port)) => (host.to_owned(), Some(port)),
                None => (authority.clone(), None),
            }
        };
        if host.is_empty() || host.contains(':') && !host.starts_with('[') {
            return Err(ORIGIN_ONLY);
        }
        let port = match port {
            None => scheme.default_port(),
            Some(text) if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) => {
                text.parse::<u16>().map_err(|_| ORIGIN_ONLY)?
            }
            Some(_) => return Err(ORIGIN_ONLY),
        };
        if port == 0 {
            return Err(ORIGIN_ONLY);
        }
        Ok(Self { scheme, host, port })
    }

    /// `localhost`, an address in `127.0.0.0/8`, or `[::1]`.
    #[must_use]
    pub fn is_loopback(&self) -> bool {
        is_loopback_host(&self.host)
    }

    /// Whether plain HTTP is allowed for this origin: development on this
    /// machine only. Everything laxer than production (a cookie without
    /// `Secure` and `__Host-`) depends on this, never on the scheme alone.
    #[must_use]
    pub fn is_local_development(&self) -> bool {
        self.scheme == Scheme::Http && self.is_loopback()
    }

    /// Plain `http://` at an IP address of a private network, as
    /// [`Origin::private_network`] writes it: RFC 1918 IPv4 (`10/8`,
    /// `172.16/12`, `192.168/16`) or `fc00::/7` IPv6. No name, no
    /// public address, no other spelling of the address.
    #[must_use]
    pub fn is_private_network(&self) -> bool {
        self.scheme == Scheme::Http
            && private_address(&self.host).is_some_and(|written| written == self.host)
    }

    /// Plain `http://` that leaves this machine: passwords and cookies cross
    /// the network unencrypted. Only [`Origin::private_network`] gets there.
    #[must_use]
    pub fn is_unencrypted(&self) -> bool {
        self.scheme == Scheme::Http && !self.is_loopback()
    }

    /// For `PUBLIC_URL=http://` anywhere but loopback: accepted only at an IP
    /// address of a private network, and then written anew from the parsed
    /// address (scheme, host, port), as browsers write it in `Origin`. Over
    /// plain HTTP they send no `Sec-Fetch-Site`, so another spelling of the
    /// same address (`[fd00::0001]`, `08080`) would refuse every sign-in.
    /// Names are refused: where they lead is decided elsewhere (DNS, mDNS).
    pub fn private_network(self) -> Result<Self, &'static str> {
        if self.scheme != Scheme::Http {
            return Err(NEEDS_HTTPS);
        }
        let host = private_address(&self.host).ok_or(NEEDS_HTTPS)?;
        Ok(Self {
            scheme: Scheme::Http,
            host,
            port: self.port,
        })
    }

    /// Whether an `Origin` header names this origin. `null`, garbage or any
    /// path never does.
    #[must_use]
    pub fn matches_header(&self, header: &[u8]) -> bool {
        let Ok(text) = std::str::from_utf8(header) else {
            return false;
        };
        // Browsers send no path, not even `/`.
        !text.ends_with('/') && Self::parse(text).is_ok_and(|origin| origin == *self)
    }
}

/// Whether a host (as in a URL: lower-case name, IPv6 in brackets) is on this
/// machine: `localhost`, an address in `127.0.0.0/8`, or `[::1]`. Besides
/// `PUBLIC_URL` it decides where single sign-on may use a provider over plain
/// `http://` (the provider runs on this machine).
#[must_use]
pub fn is_loopback_host(host: &str) -> bool {
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost")
        || bare.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// The address of a private network in `host` (IPv6 in brackets), as browsers
/// write it; `None` for a name, a public address or anything else.
fn private_address(host: &str) -> Option<String> {
    if let Some(inner) = host.strip_prefix('[') {
        let address: Ipv6Addr = inner.strip_suffix(']')?.parse().ok()?;
        address.is_unique_local().then(|| format!("[{address}]"))
    } else {
        // `Ipv4Addr` takes exactly four decimal parts: no hex, no missing
        // part, no leading zeros.
        let address: Ipv4Addr = host.parse().ok()?;
        address.is_private().then(|| address.to_string())
    }
}

/// As browsers serialise it: no default port, no trailing slash.
impl fmt::Display for Origin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scheme = match self.scheme {
            Scheme::Http => "http",
            Scheme::Https => "https",
        };
        write!(f, "{scheme}://{}", self.host)?;
        if self.port != self.scheme.default_port() {
            write!(f, ":{}", self.port)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origin(text: &str) -> Origin {
        Origin::parse(text).unwrap()
    }

    #[test]
    fn spellings_of_one_origin_are_equal() {
        let plain = origin("https://kalibri.example.org");
        for same in [
            "https://kalibri.example.org/",
            "HTTPS://Kalibri.Example.ORG:443",
            "https://kalibri.example.org:0443",
        ] {
            assert_eq!(origin(same), plain, "{same}");
        }
        assert_eq!(plain.to_string(), "https://kalibri.example.org");
        assert_eq!(
            origin("https://kalibri.example.org:8443").to_string(),
            "https://kalibri.example.org:8443"
        );
        assert_eq!(
            origin("https://[2001:DB8::1]:443").to_string(),
            "https://[2001:db8::1]"
        );
        assert_ne!(origin("http://localhost"), origin("https://localhost"));
        assert_ne!(origin("http://localhost:8080"), origin("http://localhost"));
    }

    #[test]
    fn not_an_origin() {
        for bad in [
            "a.example",
            "ftp://a.example",
            "https://a.example/app",
            "https://user@a.example",
            "https://a.example:",
            "https://a.example:99999",
            "https://a.example:0",
            "https://a.example:8a",
            "https://[nope]",
            "https://::1",
            "https://",
        ] {
            assert!(Origin::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn plain_http_only_on_loopback() {
        for local in [
            "http://localhost:8080",
            "http://127.0.0.1",
            "http://127.1.2.3:5173",
            "http://[::1]:8080",
        ] {
            assert!(origin(local).is_local_development(), "{local}");
        }
        for other in [
            "http://192.168.1.5", // repo-check: allow (test fixture)
            "http://10.0.0.1",    // repo-check: allow (test fixture)
            "http://localhost.example.org",
            "http://127.0.0.1.example.org",
            "http://[::2]",
            "https://localhost",
        ] {
            assert!(!origin(other).is_local_development(), "{other}");
        }
    }

    #[test]
    fn a_private_network_is_plain_http_but_no_development() {
        let home = origin("http://192.168.10.20:8080")
            .private_network()
            .unwrap();
        assert!(home.is_private_network());
        assert!(home.is_unencrypted());
        // Nothing of the development laxness: that stays on loopback.
        assert!(!home.is_local_development());
        assert!(!home.is_loopback());
        let local = origin("http://localhost:8080");
        assert!(!local.is_private_network());
        assert!(!local.is_unencrypted());
        assert!(!origin("https://kalibri.example.org").is_unencrypted());
        // Only as `private_network` writes it: parsed alone, another spelling is not.
        assert!(!origin("http://[FD12:3456:0::1]").is_private_network());
        assert!(
            origin("http://[FD12:3456:0::1]")
                .private_network()
                .unwrap()
                .is_private_network()
        );
        assert!(!origin("https://192.168.10.20").is_private_network());
        assert_eq!(
            origin("https://192.168.10.20").private_network(),
            Err(NEEDS_HTTPS)
        );
        // Its own Origin header, and nothing like it.
        assert!(home.matches_header(b"http://192.168.10.20:8080"));
        for other in [
            &b"http://192.168.10.21:8080"[..],
            b"http://192.168.10.20",
            b"https://192.168.10.20:8080",
            b"http://localhost:8080",
        ] {
            assert!(!home.matches_header(other), "{other:?}");
        }
    }

    #[test]
    fn origin_headers() {
        let public = origin("https://kalibri.example.org");
        assert!(public.matches_header(b"https://kalibri.example.org"));
        assert!(public.matches_header(b"https://kalibri.example.org:443"));
        for other in [
            &b"null"[..],
            b"https://evil.example",
            b"https://kalibri.example.org.evil.example",
            b"http://kalibri.example.org",
            b"https://kalibri.example.org:8443",
            b"https://kalibri.example.org/",
            b"\xff",
        ] {
            assert!(!public.matches_header(other), "{other:?}");
        }
    }
}
