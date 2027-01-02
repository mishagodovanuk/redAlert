//! Network ports. They only move bytes, interpreting them is up to the kinds.

use crate::{LibraryError, Pending, SourceError, origin};
use osint_model::{InvalidValue, RequestMethod};
use serde::{Deserialize, Serialize};
use std::{fmt, net::IpAddr, time::Duration};

/// Redirects are returned, not followed, because the new address has to be checked first.
#[derive(Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: RequestMethod,
    /// May contain a key.
    pub url: String,
    /// May contain a key.
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub allow_local: bool,
    pub largest: usize,
}

impl fmt::Debug for HttpRequest {
    /// Prints the origin only, as everything else may contain a key.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpRequest")
            .field("to", &origin(&self.url))
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HttpReply {
    pub status: u16,
    pub location: Option<String>,
    pub retry_after: Option<Duration>,
    /// Remaining lifetime according to `Cache-Control` or `Expires`.
    pub fresh_for: Option<Duration>,
    pub etag: Option<String>,
    /// An HTTP date.
    pub last_modified: Option<String>,
    /// Decompressed. May be truncated or empty for error statuses.
    pub body: Vec<u8>,
}

pub trait Http: Send + Sync {
    /// Error statuses are returned as replies.
    fn send(&self, request: HttpRequest) -> Pending<'_, Result<HttpReply, SourceError>>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnsAnswer {
    /// E.g. `MX`.
    pub kind: String,
    pub name: String,
    pub value: String,
    pub priority: Option<u16>,
}

pub trait Dns: Send + Sync {
    /// Records of one type, empty for NXDOMAIN and NODATA.
    ///
    /// Uses the system resolvers if `servers` is empty.
    fn query<'a>(
        &'a self,
        servers: &'a [IpAddr],
        name: &'a str,
        kind: &'a str,
    ) -> Pending<'a, Result<Vec<DnsAnswer>, SourceError>>;
}

/// Outgoing route, direct by default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct Route {
    /// Proxy for all requests, e.g. `socks5://127.0.0.1:9050`.
    #[serde(default)]
    pub proxy: Option<String>,
    /// DNS over HTTPS server, used through the proxy so that lookups don't leak.
    #[serde(default)]
    pub dns_over_https: Option<String>,
}

impl Route {
    pub fn checked(&self) -> Result<Self, InvalidValue> {
        let address = |text: &Option<String>, schemes: &[&str]| {
            let Some(text) = text.as_deref().map(str::trim).filter(|t| !t.is_empty()) else {
                return Ok(None);
            };
            let url = url::Url::parse(text).map_err(|_| InvalidValue)?;
            let ok = schemes.contains(&url.scheme())
                && url.host_str().is_some_and(|h| !h.is_empty())
                && url.username().is_empty()
                && url.password().is_none()
                && url.fragment().is_none();
            if ok { Ok(Some(url)) } else { Err(InvalidValue) }
        };
        let proxy = address(&self.proxy, &["http", "https", "socks5", "socks5h"])?;
        if let Some(p) = &proxy
            && (!matches!(p.path(), "" | "/") || p.query().is_some())
        {
            return Err(InvalidValue);
        }
        let names = address(&self.dns_over_https, &["https"])?;
        Ok(Self {
            proxy: proxy.map(|p| p.as_str().trim_end_matches('/').to_owned()),
            dns_over_https: names.map(String::from),
        })
    }
}

pub trait Network: Send + Sync {
    /// Applies to all further requests.
    fn follow(&self, route: &Route) -> Result<(), LibraryError>;
    /// Blocks all traffic until a route is set.
    fn stop(&self);
}

/// False for loopback, private and reserved ranges.
#[must_use]
pub fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(a) => {
            let [a, b, c, _] = a.octets();
            !matches!(
                (a, b, c),
                (0 | 10 | 127 | 224..=255, ..)
                    | (100, 64..=127, _)
                    | (169, 254, _)
                    | (172, 16..=31, _)
                    | (192, 0, 0 | 2)
                    | (192, 88, 99)
                    | (192, 168, _)
                    | (198, 18 | 19, _)
                    | (198, 51, 100)
                    | (203, 0, 113)
            )
        }
        IpAddr::V6(a) => {
            let s = a.segments();
            let inside = |high: u16, low: u16| {
                let ([a, b], [c, d]) = (high.to_be_bytes(), low.to_be_bytes());
                is_public(IpAddr::from([a, b, c, d]))
            };
            match s {
                // Addresses with an embedded IPv4 address are judged by that one.
                [0, 0, 0, 0, 0, 0xffff, high, low] | [0x64, 0xff9b, 0, 0, 0, 0, high, low] => {
                    inside(high, low)
                }
                [0x2002, high, low, ..] => inside(high, low),
                // Special purpose and documentation ranges.
                [0x2001, 0..=0x1ff | 0xdb8, ..] | [0x3fff, 0..=0xfff, ..] => false,
                _ => s[0] & 0xe000 == 0x2000,
            }
        }
    }
}

/// Names that only resolve in a local network.
///
/// Behind a proxy we never see the resolved address, so this is the only check available.
#[must_use]
pub fn is_local_name(name: &str) -> bool {
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    let last = name.rsplit('.').next().unwrap_or_default();
    !name.contains('.')
        || name.ends_with(".home.arpa")
        || matches!(
            last,
            "localhost"
                | "local"
                | "localdomain"
                | "internal"
                | "intranet"
                | "lan"
                | "home"
                | "corp"
                | "private"
        )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed test should stop")]

    use super::*;

    #[test]
    fn a_route_is_checked_before_it_counts() {
        let route = |proxy: &str, names: &str| {
            let some = |s: &str| (!s.is_empty()).then(|| s.to_owned());
            Route {
                proxy: some(proxy),
                dns_over_https: some(names),
            }
            .checked()
        };
        assert_eq!(route("", " "), Ok(Route::default()), "empty means directly");
        let kept = route(" http://127.0.0.1:8080/ ", "https://dns.example/dns-query").unwrap();
        assert_eq!(kept.proxy.as_deref(), Some("http://127.0.0.1:8080"));
        assert_eq!(kept.checked().as_ref(), Ok(&kept));
        for bad in [
            "127.0.0.1:9050",
            "ftp://127.0.0.1",
            "socks5://",
            "http://me:secret@proxy.example",
            "http://proxy.example/path",
            "http://proxy.example?a=b",
        ] {
            assert!(route(bad, "").is_err(), "{bad}");
        }
        assert!(
            route("", "http://dns.example/dns-query").is_err(),
            "readable on the way"
        );
    }

    #[test]
    fn names_of_a_local_network_are_known() {
        for n in [
            "localhost",
            "LOCALHOST.",
            "router",
            "a.localhost",
            "nas.lan",
            "x.home.arpa",
            "db.internal",
        ] {
            assert!(is_local_name(n), "{n}");
        }
        for n in [
            "example.com",
            "example.com.",
            "local.example",
            "home.arpa.example",
            "xn--e1afmkfd.xn--j1amh",
        ] {
            assert!(!is_local_name(n), "{n}");
        }
    }

    #[test]
    fn only_the_internet_is_public() {
        for a in [
            "8.8.8.8",
            "1.1.1.1",
            "100.63.0.1",
            "100.128.0.1",
            "172.15.0.1",
            "172.32.0.1",
            "192.0.1.1",
            "198.17.0.1",
            "223.255.255.255",
            "2606:4700::1111",
            "2a00::1",
            "2001:200::1",
            "::ffff:8.8.8.8",
            "64:ff9b::808:808",
            "2002:808:808::1",
        ] {
            assert!(is_public(a.parse().unwrap()), "{a}");
        }
        for a in [
            "0.0.0.0",
            "10.1.2.3",
            "100.64.0.1",
            "127.0.0.1",
            "127.9.9.9",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.255",
            "192.0.0.1",
            "192.0.2.1",
            "192.168.0.1",
            "198.18.0.1",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::ffff:10.0.0.1",
            "::127.0.0.1",
            "64:ff9b::7f00:1",
            "64:ff9b:1::1",
            "2002:7f00:1::",
            "2001::1",
            "2001:db8::1",
            "3fff::1",
            "fc00::1",
            "fd12::1",
            "fe80::1",
            "fec0::1",
            "ff02::1",
        ] {
            assert!(!is_public(a.parse().unwrap()), "{a}");
        }
    }
}
