//! Record validation. Reports all problems at once.

use crate::{
    change::pattern,
    http,
    path::path,
    template::{self, OWN_NAMES, PAGE, Part, SERVER, parts},
};
use osint_model::{
    Change, Contact, Entity, EntityType, Flaw, FlawKind as F, KeyPlace, MappingRule, Pages, PagesBy,
    RECORD_SCHEMA, ReplyFormat, RequestBody, SourceKind, SourceRecord, SourceRequest,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashSet};

const REQUESTS: usize = 8;
const SAYS: usize = 20;
const RULES: usize = 100;
/// No AXFR or ANY.
pub(crate) const DNS_TYPES: &[&str] = &[
    "A", "AAAA", "CAA", "CNAME", "MX", "NS", "PTR", "SOA", "SRV", "TXT",
];
/// Connection headers. Overriding them would allow request smuggling.
pub(crate) const RESERVED: &[&str] = &[
    "connection",
    "content-length",
    "host",
    "keep-alive",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

/// Collects flaws for the current field.
#[derive(Default)]
struct Found(Vec<Flaw>);

impl Found {
    fn when(&mut self, wrong: bool, field: &str, flaw: F) {
        if wrong {
            self.0.push(Flaw::new(field, flaw));
        }
    }

    fn path(&mut self, field: &str, p: &str) {
        let flaw = if p.is_empty() { F::Missing } else { F::BadPath };
        self.when(path(p).is_none(), field, flaw);
    }

    fn pattern(&mut self, field: &str, p: &str) {
        self.when(pattern(p).is_none(), field, F::BadPattern);
    }

    fn number(&mut self, field: &str, n: u32, most: u32) {
        self.when(n == 0 || n > most, field, F::OutOfRange);
    }

    /// Plain web page, no placeholders allowed.
    fn page(&mut self, field: &str, url: Option<&String>) {
        let ok = url.is_none_or(|u| is_address(u));
        self.when(!ok, field, F::BadAddress);
    }

    fn places(&mut self, field: &str, template: &str, known: &BTreeSet<String>) -> bool {
        let ok = parts(template).is_some_and(|all| {
            all.iter().all(|p| match p {
                Part::Text(_) => true,
                Part::Place(name) => known.contains(*name),
            })
        });
        self.when(!ok, field, F::BadPlaceholder);
        ok
    }

    fn address(&mut self, field: &str, template: &str, known: &BTreeSet<String>) {
        if template.is_empty() {
            return self.when(true, field, F::Missing);
        }
        if !self.places(field, template, known) {
            return;
        }
        let filled: String = parts(template)
            .unwrap_or_default()
            .iter()
            .map(|p| match p {
                Part::Text(t) => t,
                Part::Place(SERVER) => "https://a.example/",
                Part::Place(_) => "a",
            })
            .collect();
        // The looked-up server is a full origin, so it has to come first.
        let late = template.trim_start().rfind("{{server}}").is_some_and(|i| i > 0);
        self.when(late || !is_address(&filled), field, F::BadAddress);
    }

    fn changes(&mut self, field: &str, changes: &[Change]) {
        for (i, c) in changes.iter().enumerate() {
            let field = format!("{field}[{i}]");
            match c {
                Change::Extract(p) | Change::Replace { find: p, .. } => self.pattern(&field, p),
                Change::Split(s) => self.when(s.is_empty(), &field, F::Missing),
                _ => {}
            }
        }
    }
}

fn is_address(s: &str) -> bool {
    url::Url::parse(s).is_ok_and(|u| {
        matches!(u.scheme(), "http" | "https")
            && u.has_host()
            && u.username().is_empty()
            && u.password().is_none()
    })
}

/// The value is part of the host: the request goes to the target itself.
pub(crate) fn asks_the_target(template: &str) -> bool {
    let host = template::host(template);
    let name = host
        .trim_end_matches(|c: char| c.is_ascii_digit())
        .trim_end_matches(':');
    let last = parts(name).and_then(|p| match p.last() {
        Some(Part::Place(p)) => Some((*p).to_owned()),
        _ => None,
    });
    last.is_some_and(|p| p.starts_with("input."))
}

fn is_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 40
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

pub(crate) fn check(r: &SourceRecord) -> Vec<Flaw> {
    let mut f = Found::default();
    f.when(r.schema > RECORD_SCHEMA, "schema", F::NewerVersion);
    f.when(r.name.trim().is_empty(), "name", F::Missing);
    f.when(r.name.len() > 200, "name", F::OutOfRange);
    for (field, page) in [("website", &r.website), ("docs", &r.docs), ("terms", &r.terms)] {
        f.page(field, page.as_ref());
    }
    let plain = r.kind == SourceKind::Link && r.link.as_deref().is_some_and(|l| !l.contains("{{"));
    f.when(r.input.types.is_empty() && !plain, "input.types", F::Missing);
    if let Some(p) = &r.input.pattern {
        f.pattern("input.pattern", p);
    }
    f.changes("input.change", &r.input.change);
    let mut known = BTreeSet::from(["input.value".to_owned(), "input.number".to_owned()]);
    let groups = r.input.pattern.as_deref().and_then(pattern);
    for name in groups.iter().flat_map(|p| p.capture_names().flatten()) {
        // Set by the app.
        let wrong = !is_name(name) || OWN_NAMES.contains(&name);
        f.when(wrong, "input.pattern", F::BadPattern);
        known.insert(format!("input.{name}"));
    }
    for (register, form) in &r.input.numbers {
        let at = format!("input.numbers.{register}");
        let asked = |q: &SourceRequest| q.register.as_ref() == Some(register);
        f.when(r.kind != SourceKind::Http, &at, F::NotForThisKind);
        f.when(!r.requests.iter().any(asked), &at, F::BadValue);
        f.pattern(&at, form);
    }
    for name in r.input.params.keys() {
        f.when(!is_name(name), &format!("input.params.{name}"), F::BadValue);
        known.insert(format!("param.{name}"));
    }
    let accepted = |t: &EntityType| r.input.types.contains(t);
    f.when(!r.shares.iter().all(accepted), "shares", F::BadValue);
    limits(&mut f, r);

    let is = |kind| r.kind == kind;
    let fetches = matches!(r.kind, SourceKind::Http | SourceKind::List | SourceKind::Site);
    f.when(
        r.site.is_some() && !is(SourceKind::Site),
        "site",
        F::NotForThisKind,
    );
    f.when(
        r.list.is_some() && !is(SourceKind::List),
        "list",
        F::NotForThisKind,
    );
    f.when(
        r.link.is_some() && !is(SourceKind::Link),
        "link",
        F::NotForThisKind,
    );
    f.when(r.dns.is_some() && !is(SourceKind::Dns), "dns", F::NotForThisKind);
    f.when(
        r.phone.is_some() && !is(SourceKind::Phone),
        "phone",
        F::NotForThisKind,
    );
    f.when(
        r.script.is_some() && !is(SourceKind::Script),
        "script",
        F::NotForThisKind,
    );
    f.when(!r.requests.is_empty() && !fetches, "requests", F::NotForThisKind);
    let keyed = fetches || is(SourceKind::Script);
    f.when(r.auth.is_some() && !keyed, "auth", F::NotForThisKind);
    // Link sources have no results, scripts return their own.
    let mapped = !matches!(r.kind, SourceKind::Link | SourceKind::Script);
    f.when(!r.mapping.is_empty() && !mapped, "mapping", F::NotForThisKind);
    let mut ids = Vec::new();
    match r.kind {
        SourceKind::Link => {
            let link = r.link.as_deref().unwrap_or_default();
            f.address("link", link, &known);
            f.when(
                asks_the_target(link) && r.contact == Contact::Passive,
                "contact",
                F::BadValue,
            );
        }
        SourceKind::Dns => dns(&mut f, r),
        SourceKind::Phone => phone(&mut f, r),
        SourceKind::Script => script(&mut f, r),
        SourceKind::Http => ids = requests(&mut f, r, known.clone()),
        SourceKind::List => {
            // The list is downloaded as a whole and must not depend on the input.
            ids = requests(&mut f, r, BTreeSet::new());
            list(&mut f, r);
        }
        SourceKind::Site => {
            ids = requests(&mut f, r, known.clone());
            site(&mut f, r, &known);
        }
    }
    if let Some(a) = &r.auth {
        f.when(a.credential.trim().is_empty(), "auth.credential", F::Missing);
        let name = a.name.as_deref().unwrap_or_default();
        match a.place {
            // Scripts receive the key with the value.
            _ if is(SourceKind::Script) => f.when(a.name.is_some(), "auth.name", F::NotForThisKind),
            KeyPlace::Header => {
                f.when(name.is_empty(), "auth.name", F::Missing);
                f.when(!name.is_empty() && !is_header(name), "auth.name", F::BadValue);
            }
            KeyPlace::Query => f.when(name.is_empty(), "auth.name", F::Missing),
            KeyPlace::Bearer | KeyPlace::Basic => f.when(a.name.is_some(), "auth.name", F::NotForThisKind),
        }
        f.page("auth.sign_up", a.sign_up.as_ref());
        if let Some(s) = &a.sample {
            // Testing a key must not leak anything to the service.
            let fits = accepted(&s.kind) && !r.shares.contains(&s.kind);
            f.when(!fits, "auth.sample.type", F::BadValue);
            let empty = s.value.trim().is_empty();
            f.when(empty, "auth.sample.value", F::Missing);
            let wrong = !s.kind.needs_identity() && Entity::new(s.kind.clone(), &s.value).is_err();
            f.when(!empty && wrong, "auth.sample.value", F::BadValue);
        }
    }
    for (field, codes) in [
        ("nothing_found", &r.response.nothing_found),
        ("bad_key", &r.response.bad_key),
        ("rate_limited", &r.response.rate_limited),
    ] {
        let wrong = codes.iter().any(|c| !(100..600).contains(c));
        f.when(wrong, &format!("response.{field}"), F::OutOfRange);
    }
    let says = &r.response.says;
    f.when(says.len() > SAYS, "response.says", F::OutOfRange);
    f.when(
        !says.is_empty() && !is(SourceKind::Http),
        "response.says",
        F::NotForThisKind,
    );
    for (i, s) in says.iter().enumerate() {
        f.path(&format!("response.says[{i}].value"), &s.value);
        f.pattern(&format!("response.says[{i}].matches"), &s.matches);
    }
    let columns = &r.response.columns;
    let names: HashSet<&String> = columns.iter().collect();
    f.when(
        !columns.is_empty() && r.response.format != ReplyFormat::Csv,
        "response.columns",
        F::NotForThisKind,
    );
    f.when(names.len() < columns.len(), "response.columns", F::Duplicate);
    f.when(
        columns.iter().any(|c| c.trim().is_empty()),
        "response.columns",
        F::Missing,
    );
    f.when(columns.len() > 1000, "response.columns", F::OutOfRange);
    if mapped {
        f.when(r.mapping.is_empty(), "mapping", F::Missing);
        f.when(r.mapping.len() > RULES, "mapping", F::OutOfRange);
        let searches: Vec<&String> = r.requests.iter().filter(|q| q.choose).map(|q| &q.id).collect();
        for (i, rule) in r.mapping.iter().enumerate() {
            mapping(&mut f, &r.mapping, i, rule, &ids, &searches, &known);
        }
    }
    f.0
}

fn limits(f: &mut Found, r: &SourceRecord) {
    let l = &r.limits;
    for (name, n) in [
        ("per_second", l.per_second),
        ("per_minute", l.per_minute),
        ("per_hour", l.per_hour),
        ("per_day", l.per_day),
    ] {
        if let Some(n) = n {
            f.number(&format!("limits.{name}"), n, 1_000_000);
        }
    }
    f.number("limits.parallel", l.parallel, 16);
    f.number("limits.results", l.results, 10_000);
    f.number("limits.timeout_seconds", l.timeout_seconds, 300);
    f.number("limits.largest_reply_mb", l.largest_reply_mb, 200);
    f.when(l.retries > 5, "limits.retries", F::OutOfRange);
    f.when(l.keep_hours > 24 * 90, "limits.keep_hours", F::OutOfRange);
}

/// Options that make no sense with a single request.
fn only_request(f: &mut Found, r: &SourceRecord) {
    for (i, q) in r.requests.iter().enumerate() {
        let mut unused = |used: bool, name: &str| {
            f.when(used, &format!("requests[{i}].{name}"), F::NotForThisKind);
        };
        unused(!q.types.is_empty(), "types");
        unused(q.pattern.is_some(), "pattern");
        unused(q.register.is_some(), "register");
        unused(q.choose, "choose");
        unused(q.server_lookup.is_some(), "server_lookup");
        unused(q.pages.is_some(), "pages");
        unused(!q.take.is_empty(), "take");
    }
    f.when(r.requests.len() > 1, "requests", F::OutOfRange);
}

fn site(f: &mut Found, r: &SourceRecord, known: &BTreeSet<String>) {
    only_request(f, r);
    // Checking whether an email or phone number is registered somewhere is out of scope.
    let ok = |t: &EntityType| *t == EntityType::USERNAME;
    f.when(!r.input.types.iter().all(ok), "input.types", F::BadValue);
    let odd = r.response.format != ReplyFormat::default();
    f.when(odd, "response.format", F::NotForThisKind);
    let named = |t: &str| http::places(t).contains(&"input.value");
    if let Some(q) = r.requests.first() {
        // Without it, the result is the same for everyone.
        let asks = http::templates(q).iter().any(|t| named(t));
        f.when(!asks, "requests[0].url", F::NoValue);
    }
    let Some(s) = &r.site else {
        return f.when(true, "site", F::Missing);
    };
    f.address("site.page", &s.page, known);
    // Without it, everyone would get the same account.
    f.when(!s.page.is_empty() && !named(&s.page), "site.page", F::NoValue);
    for (name, texts) in [
        ("found_texts", &s.found_texts),
        ("missing_texts", &s.missing_texts),
        ("blocked_texts", &s.blocked_texts),
    ] {
        f.when(texts.len() > 20, &format!("site.{name}"), F::OutOfRange);
        for (i, t) in texts.iter().enumerate() {
            let field = format!("site.{name}[{i}]");
            // An empty marker matches every page.
            f.when(t.trim().is_empty(), &field, F::Missing);
            f.when(texts[..i].contains(t), &field, F::Duplicate);
            f.places(&field, t, known);
        }
    }
    let rule = r.input.pattern.as_deref();
    let fits = |name: &str| rule.is_none_or(|p| pattern(p).is_none_or(|p| p.is_match(name)));
    match &s.nobody {
        Some(n) => {
            f.when(n.trim().is_empty(), "site.nobody", F::Missing);
            f.when(!n.trim().is_empty() && !fits(n), "site.nobody", F::BadValue);
        }
        None => {
            let none = rule.is_none_or(|p| pattern(p).is_some()) && crate::site::made_up(rule).is_none();
            f.when(none, "site.nobody", F::Missing);
        }
    }
}

fn list(f: &mut Found, r: &SourceRecord) {
    only_request(f, r);
    // Runs locally.
    f.when(!r.shares.is_empty(), "shares", F::NotForThisKind);
    f.when(r.limits.keep_hours == 0, "limits.keep_hours", F::OutOfRange);
    let format = r.response.format;
    f.when(!crate::list::can_read(format), "response.format", F::BadValue);
    let Some(l) = &r.list else {
        return f.when(true, "list", F::Missing);
    };
    f.when(
        l.entries.is_empty() && format == ReplyFormat::Xml,
        "list.entries",
        F::Missing,
    );
    let rows = matches!(
        format,
        ReplyFormat::Csv | ReplyFormat::JsonLines | ReplyFormat::Text
    );
    f.when(!l.entries.is_empty() && rows, "list.entries", F::NotForThisKind);
    f.when(l.entries.len() > 20, "list.entries", F::OutOfRange);
    for (i, e) in l.entries.iter().enumerate() {
        let field = format!("list.entries[{i}]");
        let named = e.split('/').all(|p| !p.is_empty() && p.trim() == p);
        f.when(!named, &field, F::BadValue);
        f.when(l.entries[..i].contains(e), &field, F::Duplicate);
        let inside = |o: &String| e.strip_prefix(o.as_str()).is_some_and(|r| r.starts_with('/'));
        f.when(l.entries.iter().any(inside), &field, F::BadValue);
    }
    f.when(l.names.is_empty(), "list.names", F::Missing);
    f.when(l.names.len() > 20, "list.names", F::OutOfRange);
    for (i, n) in l.names.iter().enumerate() {
        f.path(&format!("list.names[{i}].each"), &n.each);
        f.path(&format!("list.names[{i}].value"), &n.value);
    }
    for (name, p) in [
        ("about", &l.about),
        ("born", &l.born),
        ("country", &l.country),
        ("dated", &l.dated),
    ] {
        if let Some(p) = p {
            f.path(&format!("list.{name}"), p);
        }
    }
    f.when(l.about.is_some() && l.types.is_empty(), "list.types", F::Missing);
    for (about, t) in &l.types {
        let ok = !about.trim().is_empty() && r.input.types.contains(t);
        f.when(!ok, &format!("list.types.{about}"), F::BadValue);
    }
    f.when(!(50..=100).contains(&l.least), "list.least", F::OutOfRange);
}

fn phone(f: &mut Found, r: &SourceRecord) {
    let ok = |t: &EntityType| *t == EntityType::PHONE;
    f.when(!r.input.types.iter().all(ok), "input.types", F::BadValue);
    // Runs locally.
    f.when(!r.shares.is_empty(), "shares", F::NotForThisKind);
    let country = r.phone.as_ref().and_then(|p| p.country.as_deref());
    let known = country.is_none_or(crate::phone::knows);
    f.when(!known, "phone.country", F::BadValue);
}

/// Program and folder are checked at run time, since they are machine specific.
fn script(f: &mut Found, r: &SourceRecord) {
    let Some(s) = &r.script else {
        return f.when(true, "script", F::Missing);
    };
    let odd = |t: &str| t.len() > 4096 || t.contains('\0');
    f.when(s.program.trim().is_empty(), "script.program", F::Missing);
    f.when(odd(&s.program), "script.program", F::BadValue);
    f.when(s.arguments.len() > 100, "script.arguments", F::OutOfRange);
    for (i, a) in s.arguments.iter().enumerate() {
        let field = format!("script.arguments[{i}]");
        f.when(odd(a), &field, F::BadValue);
        // Never pass the value as an argument, it could be parsed as an option.
        f.when(a.contains("{{"), &field, F::BadPlaceholder);
    }
    if let Some(folder) = &s.folder {
        f.when(folder.trim().is_empty(), "script.folder", F::Missing);
        f.when(odd(folder), "script.folder", F::BadValue);
    }
}

fn dns(f: &mut Found, r: &SourceRecord) {
    let ok = |t: &EntityType| *t == EntityType::DOMAIN || *t == EntityType::IP;
    f.when(!r.input.types.iter().all(ok), "input.types", F::BadValue);
    let Some(d) = &r.dns else {
        return f.when(true, "dns", F::Missing);
    };
    f.when(d.records.is_empty(), "dns.records", F::Missing);
    let mut seen = HashSet::new();
    for (i, t) in d.records.iter().enumerate() {
        let field = format!("dns.records[{i}]");
        f.when(!DNS_TYPES.contains(&t.as_str()), &field, F::BadValue);
        f.when(!seen.insert(t), &field, F::Duplicate);
    }
    f.when(d.servers.len() > 4, "dns.servers", F::OutOfRange);
    for (i, s) in d.servers.iter().enumerate() {
        f.when(
            s.parse::<std::net::IpAddr>().is_err(),
            &format!("dns.servers[{i}]"),
            F::BadAddress,
        );
    }
}

fn requests(f: &mut Found, r: &SourceRecord, mut known: BTreeSet<String>) -> Vec<String> {
    f.when(r.requests.is_empty(), "requests", F::Missing);
    f.when(r.requests.len() > REQUESTS, "requests", F::OutOfRange);
    let mut ids: Vec<String> = Vec::new();
    for (i, q) in r.requests.iter().enumerate() {
        let at = |rest: &str| format!("requests[{i}].{rest}");
        let reserved = matches!(q.id.as_str(), "input" | "param" | SERVER);
        f.when(!is_name(&q.id) || reserved, &at("id"), F::BadValue);
        f.when(ids.contains(&q.id), &at("id"), F::Duplicate);
        ids.push(q.id.clone());
        f.when(
            !q.types.iter().all(|t| r.input.types.contains(t)),
            &at("types"),
            F::BadValue,
        );
        if let Some(p) = &q.pattern {
            f.pattern(&at("pattern"), p);
        }
        let named = r.input.types.iter().any(EntityType::needs_identity);
        if let Some(name) = &q.register {
            f.when(name.trim().is_empty(), &at("register"), F::Missing);
            f.when(!is_name(name), &at("register"), F::BadValue);
            f.when(!named, &at("register"), F::BadValue);
        }
        f.when(q.choose && !named, &at("choose"), F::BadValue);
        // Otherwise a number could be sent to a service that uses another register.
        let numbered = http::templates(q).iter().any(|t| t.contains("input.number"));
        f.when(numbered && q.register.is_none(), &at("register"), F::Missing);
        let mut here = known.clone();
        if let Some(l) = &q.server_lookup {
            f.address(&at("server_lookup.url"), &l.url, &BTreeSet::new());
            f.path(&at("server_lookup.rows"), &l.rows);
            f.path(&at("server_lookup.keys"), &l.keys);
            f.path(&at("server_lookup.server"), &l.server);
            here.insert(SERVER.to_owned());
        }
        if let Some(p) = &q.pages {
            pages(f, &at("pages"), p, q);
            if p.by != PagesBy::Link {
                here.insert(PAGE.to_owned());
            }
        }
        f.address(&at("url"), &q.url, &here);
        f.when(
            asks_the_target(&q.url) && r.contact == Contact::Passive,
            "contact",
            F::BadValue,
        );
        here.remove(SERVER);
        for (k, v) in &q.query {
            f.when(k.is_empty(), &at("query"), F::Missing);
            f.places(&at(&format!("query.{k}")), v, &here);
        }
        for (k, v) in &q.headers {
            let field = at(&format!("headers.{k}"));
            f.when(!is_header(k) || v.contains(char::is_control), &field, F::BadValue);
            f.places(&field, v, &here);
        }
        body(f, &at("body"), q.body.as_ref(), &here);
        for (name, p) in &q.take {
            let field = at(&format!("take.{name}"));
            f.when(!is_name(name), &field, F::BadValue);
            f.path(&field, p);
            known.insert(format!("{}.{name}", q.id));
        }
    }
    ids
}

fn pages(f: &mut Found, field: &str, p: &Pages, q: &SourceRequest) {
    let at = |rest: &str| format!("{field}.{rest}");
    f.number(&at("most"), p.most, 100);
    if p.by == PagesBy::Number {
        f.number(&at("step"), p.step, 100_000);
        f.when(p.start > 1_000_000, &at("start"), F::OutOfRange);
        f.when(p.next.is_some(), &at("next"), F::NotForThisKind);
    } else {
        f.path(&at("next"), p.next.as_deref().unwrap_or_default());
    }
    // Without it, every request returns the first page.
    let used = http::templates(q)
        .iter()
        .any(|t| parts(t).is_some_and(|all| all.contains(&Part::Place(PAGE))));
    f.when(p.by != PagesBy::Link && !used, &at("by"), F::Missing);
}

fn is_header(name: &str) -> bool {
    let ok = |b: u8| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b);
    !name.is_empty() && name.bytes().all(ok) && !RESERVED.contains(&name.to_ascii_lowercase().as_str())
}

fn body(f: &mut Found, field: &str, body: Option<&RequestBody>, known: &BTreeSet<String>) {
    fn texts<'a>(v: &'a Value, out: &mut Vec<&'a str>) {
        match v {
            Value::String(s) => out.push(s),
            Value::Array(a) => a.iter().for_each(|v| texts(v, out)),
            Value::Object(o) => o.values().for_each(|v| texts(v, out)),
            _ => {}
        }
    }
    let fields = BTreeMap::new();
    let (mut all, form) = match body {
        Some(RequestBody::Json(v)) => {
            let mut all = Vec::new();
            texts(v, &mut all);
            (all, &fields)
        }
        Some(RequestBody::Raw(s)) => (vec![s.as_str()], &fields),
        Some(RequestBody::Form(form)) => (Vec::new(), form),
        None => return,
    };
    all.extend(form.values().map(String::as_str));
    for text in all {
        if !f.places(field, text, known) {
            return;
        }
    }
}

fn mapping(
    f: &mut Found,
    rules: &[MappingRule],
    i: usize,
    r: &MappingRule,
    ids: &[String],
    searches: &[&String],
    known: &BTreeSet<String>,
) {
    let at = |rest: &str| format!("mapping[{i}].{rest}");
    let before = &rules[..i];
    if let Some(id) = &r.id {
        f.when(!is_name(id), &at("id"), F::BadValue);
        f.when(
            before.iter().any(|b| b.id.as_ref() == Some(id)),
            &at("id"),
            F::Duplicate,
        );
    }
    if let Some(q) = &r.request {
        f.when(!ids.contains(q), &at("request"), F::BadReference);
    }
    f.path(&at("each"), &r.each);
    f.path(&at("value"), &r.value);
    f.changes(&at("change"), &r.change);
    for (name, p) in [
        ("keep_matching", &r.keep_matching),
        ("skip_matching", &r.skip_matching),
    ] {
        let Some(p) = p else { continue };
        if f.places(&at(name), p, known) {
            let filled: String = parts(p)
                .unwrap_or_default()
                .iter()
                .map(|p| if let Part::Text(t) = p { t } else { "a" })
                .collect();
            f.pattern(&at(name), &filled);
        }
    }
    match (&r.kind, &r.property) {
        (None, None) => f.when(true, &at("type"), F::Missing),
        (Some(_), Some(_)) => f.when(true, &at("property"), F::BadValue),
        (Some(_), None) => {
            // Candidates have no links.
            let candidate = r.request.as_ref().is_some_and(|q| searches.contains(&q));
            let empty = r.relation.as_deref().is_none_or(|s| s.trim().is_empty());
            f.when(empty && !candidate, &at("relation"), F::Missing);
        }
        (None, Some(p)) => {
            f.when(p.trim().is_empty(), &at("property"), F::Missing);
            f.when(r.relation.is_some(), &at("relation"), F::BadValue);
            f.when(r.reverse, &at("reverse"), F::BadValue);
        }
    }
    f.when(
        r.verdict && r.property.is_none(),
        &at("verdict"),
        F::NotForThisKind,
    );
    if let Some(from) = &r.from {
        // Must be a rule that created an entity in the same row or for a whole earlier reply.
        let turn = |q: &Option<String>| q.as_ref().and_then(|q| ids.iter().position(|id| id == q));
        let ok = before.iter().any(|b| {
            let same = b.each == r.each && b.request == r.request;
            let earlier = b.each == "$" && turn(&b.request).is_some_and(|b| Some(b) < turn(&r.request));
            b.id.as_ref() == Some(from) && b.kind.is_some() && (same || earlier)
        });
        f.when(!ok, &at("from"), F::BadReference);
    }
    if let Some(o) = &r.official {
        let person = r.kind.as_ref().is_some_and(EntityType::needs_identity);
        f.when(!person, &at("official"), F::BadValue);
        f.when(o.register.trim().is_empty(), &at("official.register"), F::Missing);
        f.when(
            o.register.starts_with('?') || o.register.contains(':'),
            &at("official.register"),
            F::BadValue,
        );
        f.path(&at("official.number"), &o.number);
        f.changes(&at("official.change"), &o.change);
    }
    if let Some(p) = &r.percent {
        // Shares are only valid on links.
        f.when(
            r.kind.is_none() || r.relation.is_none(),
            &at("percent"),
            F::BadValue,
        );
        f.path(&at("percent.value"), &p.value);
        f.changes(&at("percent.change"), &p.change);
    }
    for (name, p) in [("valid_from", &r.valid_from), ("valid_to", &r.valid_to)] {
        if let Some(p) = p {
            f.path(&at(name), p);
        }
    }
}
