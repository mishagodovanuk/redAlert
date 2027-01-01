//! Canonical form per type. Normalisation is idempotent.

use crate::{EntityType, InvalidValue, text::tidy};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Anything longer is a document, not a value.
const MAX_LEN: usize = 4096;

pub(crate) struct Normal {
    pub value: String,
    pub display: String,
    pub wildcard: bool,
}

impl From<String> for Normal {
    fn from(value: String) -> Self {
        Self {
            display: value.clone(),
            value,
            wildcard: false,
        }
    }
}

pub(crate) fn normalise(kind: &EntityType, text: &str) -> Result<Normal, InvalidValue> {
    if text.len() > MAX_LEN {
        return Err(InvalidValue);
    }
    let s = text.trim();
    match kind.as_str() {
        "domain" => domain(s),
        "ip" => ip(s).map(|a| a.to_string().into()),
        "asn" => asn(s).map(Into::into),
        "netblock" => netblock(s).map(Into::into),
        "url" => web_address(s).map(Into::into),
        "account" => account(s),
        "email" => email(s),
        "username" => username(s),
        "phone" => phone(s).map(Into::into),
        "file_hash" => hash(s).map(Into::into),
        "certificate" => certificate(s).map(Into::into),
        "vulnerability" => vulnerability(s).map(Into::into),
        "location" => location(s).map(Into::into),
        _ => free_text(s).map(Into::into),
    }
}

pub(crate) fn free_text(s: &str) -> Result<String, InvalidValue> {
    let s = tidy(s);
    if s.is_empty() || s.len() > MAX_LEN {
        Err(InvalidValue)
    } else {
        Ok(s)
    }
}

fn domain(s: &str) -> Result<Normal, InvalidValue> {
    let (s, wildcard) = s.strip_prefix("*.").map_or((s, false), |rest| (rest, true));
    let ascii = idna::domain_to_ascii(s).map_err(|_| InvalidValue)?;
    let ascii = ascii.strip_suffix('.').unwrap_or(&ascii);
    let labels: Vec<&str> = ascii.split('.').collect();
    let fits = |l: &&str| {
        !l.is_empty()
            && l.len() <= 63
            && l.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
    };
    // A numeric TLD means a malformed IP address.
    let last_is_name = labels
        .last()
        .is_some_and(|l| l.bytes().any(|b| b.is_ascii_lowercase()));
    if labels.len() < 2 || ascii.len() > 253 || !labels.iter().all(fits) || !last_is_name {
        return Err(InvalidValue);
    }
    let (readable, problem) = idna::domain_to_unicode(ascii);
    Ok(Normal {
        display: if problem.is_ok() {
            readable
        } else {
            ascii.to_owned()
        },
        value: ascii.to_owned(),
        wildcard,
    })
}

fn ip(s: &str) -> Result<IpAddr, InvalidValue> {
    s.parse::<IpAddr>()
        .map(|a| a.to_canonical())
        .map_err(|_| InvalidValue)
}

fn asn(s: &str) -> Result<String, InvalidValue> {
    let digits = match s.get(..2) {
        Some(p) if p.eq_ignore_ascii_case("as") => &s[2..],
        _ => s,
    };
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(InvalidValue);
    }
    digits
        .parse::<u32>()
        .map(|n| format!("AS{n}"))
        .map_err(|_| InvalidValue)
}

fn netblock(s: &str) -> Result<String, InvalidValue> {
    let (address, bits) = s.split_once('/').ok_or(InvalidValue)?;
    if bits.is_empty() || !bits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(InvalidValue);
    }
    let bits: u32 = bits.parse().map_err(|_| InvalidValue)?;
    let address: IpAddr = address.parse().map_err(|_| InvalidValue)?;
    // IPv4-mapped IPv6 block.
    let (address, bits) = match (address.to_canonical(), address) {
        (IpAddr::V4(v4), IpAddr::V6(_)) if bits >= 96 => (IpAddr::V4(v4), bits - 96),
        _ => (address, bits),
    };
    let network: IpAddr = match address {
        IpAddr::V4(a) if bits <= 32 => {
            Ipv4Addr::from(u32::from(a) & u32::MAX.checked_shl(32 - bits).unwrap_or(0)).into()
        }
        IpAddr::V6(a) if bits <= 128 => {
            Ipv6Addr::from(u128::from(a) & u128::MAX.checked_shl(128 - bits).unwrap_or(0)).into()
        }
        _ => return Err(InvalidValue),
    };
    Ok(format!("{network}/{bits}"))
}

fn web_address(s: &str) -> Result<String, InvalidValue> {
    let u = url::Url::parse(s).map_err(|_| InvalidValue)?;
    let ok = matches!(u.scheme(), "http" | "https" | "ftp")
        && u.host_str().is_some()
        && u.as_str().len() <= MAX_LEN;
    if ok { Ok(u.into()) } else { Err(InvalidValue) }
}

/// Accounts are identified by their profile URL. Drops `www.` and the trailing slash, but keeps the case,
/// since some sites need it.
fn account(s: &str) -> Result<Normal, InvalidValue> {
    let page = |u: &mut url::Url| {
        let host = u.host_str()?.to_owned();
        let mut short = host.as_str();
        while let Some(rest) = short.strip_prefix("www.").filter(|r| r.contains('.')) {
            short = rest;
        }
        if short.len() < host.len() {
            u.set_host(Some(short)).ok()?;
        }
        if u.query().is_none() && u.fragment().is_none() {
            let path = u.path().trim_end_matches('/').to_owned();
            u.set_path(&path);
        }
        Some(u.to_string())
    };
    // Tidy first, invisible characters would change the detected form.
    let s = free_text(s)?;
    let Ok(display) = web_address(&s) else {
        return Ok(s.into());
    };
    let mut u = url::Url::parse(&display).map_err(|_| InvalidValue)?;
    Ok(Normal {
        value: page(&mut u).ok_or(InvalidValue)?,
        display,
        wildcard: false,
    })
}

fn email(s: &str) -> Result<Normal, InvalidValue> {
    let (local, host) = s.rsplit_once('@').ok_or(InvalidValue)?;
    let ok = !local.is_empty()
        && local.len() <= 64
        && !local.contains(|c: char| c.is_whitespace() || c.is_control() || c == '@')
        && tidy(local) == local;
    let host = domain(host)?;
    if !ok || host.wildcard {
        return Err(InvalidValue);
    }
    // Only the domain part is case insensitive.
    Ok(Normal {
        value: format!("{local}@{}", host.value),
        display: format!("{local}@{}", host.display),
        wildcard: false,
    })
}

fn username(s: &str) -> Result<Normal, InvalidValue> {
    let display = free_text(s.trim_start_matches('@'))?;
    if display.starts_with('@') || display.contains(' ') {
        return Err(InvalidValue);
    }
    Ok(Normal {
        value: tidy(&display.to_lowercase()),
        display,
        wildcard: false,
    })
}

fn phone(s: &str) -> Result<String, InvalidValue> {
    let (plus, rest) = s.strip_prefix('+').map_or(("", s), |r| ("+", r));
    if !rest
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, ' ' | '-' | '.' | '(' | ')' | '/' | '\u{A0}'))
    {
        return Err(InvalidValue);
    }
    let digits: String = rest.chars().filter(char::is_ascii_digit).collect();
    if (5..=15).contains(&digits.len()) {
        Ok(format!("{plus}{digits}"))
    } else {
        Err(InvalidValue)
    }
}

fn hash(s: &str) -> Result<String, InvalidValue> {
    // MD5, SHA-1, SHA-224, SHA-256, SHA-384, SHA-512.
    let ok = matches!(s.len(), 32 | 40 | 56 | 64 | 96 | 128) && s.bytes().all(|b| b.is_ascii_hexdigit());
    if ok {
        Ok(s.to_ascii_lowercase())
    } else {
        Err(InvalidValue)
    }
}

/// Fingerprint or serial number, with or without colons.
fn certificate(s: &str) -> Result<String, InvalidValue> {
    // Tidy first, invisible characters would change the detected form.
    let s = free_text(s)?;
    let plain: String = s.chars().filter(|c| *c != ':').collect();
    if plain.len() >= 8 && plain.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Ok(plain.to_ascii_lowercase());
    }
    Ok(s)
}

/// Coordinates are rounded to about a metre. Anything else is a place name.
fn location(s: &str) -> Result<String, InvalidValue> {
    let s = free_text(s)?;
    let degrees = |n: f64| {
        let text = format!("{n:.5}");
        let short = text.trim_end_matches('0').trim_end_matches('.');
        if short == "-0" {
            "0".to_owned()
        } else {
            short.to_owned()
        }
    };
    Ok(coordinates(&s).map_or(s, |(latitude, longitude)| {
        format!("{}, {}", degrees(latitude), degrees(longitude))
    }))
}

/// Parses decimal degrees, e.g. `50.4501, 30.5234`.
#[must_use]
pub fn coordinates(text: &str) -> Option<(f64, f64)> {
    let part = |s: &str, most: f64| {
        let s = s.trim();
        // `f64` also accepts `1e5` and `inf`.
        let plain = s
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'+'));
        let n: f64 = s.parse().ok().filter(|_| plain)?;
        (n.abs() <= most).then_some(n)
    };
    let (latitude, longitude) = text.split_once(',')?;
    Some((part(latitude, 90.0)?, part(longitude, 180.0)?))
}

fn vulnerability(s: &str) -> Result<String, InvalidValue> {
    let s = free_text(s)?;
    Ok(if is_cve(&s) { s.to_ascii_uppercase() } else { s })
}

pub(crate) fn is_cve(s: &str) -> bool {
    let mut parts = s.split('-');
    let digits = |p: Option<&str>, min: usize| {
        p.is_some_and(|p| p.len() >= min && p.bytes().all(|b| b.is_ascii_digit()))
    };
    parts.next().is_some_and(|p| p.eq_ignore_ascii_case("cve"))
        && digits(parts.next(), 4)
        && digits(parts.next(), 4)
        && parts.next().is_none()
}
