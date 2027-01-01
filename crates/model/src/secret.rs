//! Heuristics for keys pasted into source fields, where they would be stored in plain text and shared.

use crate::{EntityType, Flaw, FlawKind, LocalText, RequestBody, SourceRecord};
use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};

const NAMES: &[&str] = &[
    "authorization",
    "cookie",
    "password",
    "passwd",
    "secret",
    "token",
    "apikey",
    "accesskey",
    "authkey",
    "sessionid",
    "signature",
    "credential",
    "clientsecret",
    "privatekey",
];
/// Well-known key prefixes.
const STARTS: &[&str] = &[
    "sk-",
    "sk_",
    "pk_live",
    "rk_live",
    "ghp_",
    "gho_",
    "ghs_",
    "github_pat_",
    "glpat-",
    "xoxb-",
    "xoxp-",
    "AKIA",
    "ASIA",
    "AIza",
    "ya29.",
    "eyJ",
];

fn names_a_key(name: &str) -> bool {
    let plain: String = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase();
    plain == "key" || plain == "auth" || plain == "pwd" || NAMES.iter().any(|n| plain.contains(n))
}

/// Long, mixed character classes, no words.
fn is_random(s: &str) -> bool {
    let fits = |c: char| c.is_ascii_alphanumeric() || "-_+=~".contains(c);
    if s.len() < 20 || !s.chars().all(fits) {
        return false;
    }
    let digits = s.chars().filter(char::is_ascii_digit).count();
    let letters = s.chars().filter(char::is_ascii_alphabetic).count();
    let mut runs = 0;
    let mut last = 0;
    for c in s.chars() {
        let class = match c {
            '0'..='9' => 1,
            'A'..='Z' => 2,
            'a'..='z' => 3,
            _ => continue,
        };
        runs += usize::from(class != last);
        last = class;
    }
    digits >= 3 && letters >= 3 && runs * 4 >= s.len()
}

/// Strips placeholders.
fn fixed(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some((before, after)) = rest.split_once("{{") {
        out.push_str(before);
        out.push(' ');
        rest = after.split_once("}}").map_or("", |(_, r)| r);
    }
    out + rest
}

fn starts_like_key(w: &str) -> bool {
    w.len() >= 12 && w.contains(|c: char| c.is_ascii_digit()) && STARTS.iter().any(|p| w.starts_with(p))
}

fn is_key(s: &str) -> bool {
    fixed(s)
        .split(|c: char| c.is_whitespace() || "\"'?&#;,:{}[]()<>".contains(c))
        .flat_map(|w| [w, w.split_once('=').map_or("", |(_, v)| v)])
        .any(|w| starts_like_key(w) || w.split(['/', '.']).any(is_random))
}

/// Some public URLs have a `token` that decodes to "token" plus a year. Not a secret.
fn only_says_its_name(name: &str, value: &str) -> bool {
    let plain = STANDARD_NO_PAD.decode(value.trim_end_matches('=')).ok();
    let plain = plain.and_then(|b| String::from_utf8(b).ok());
    plain.is_some_and(|p| {
        let rest = p.strip_prefix(name).filter(|_| !name.is_empty());
        rest.is_some_and(|r| r.len() <= 5 && r.chars().all(|c| c.is_ascii_digit() || c == '-'))
    })
}

fn named_key(name: &str, value: &str) -> bool {
    let named = names_a_key(name) && !only_says_its_name(name, value);
    (named && !fixed(value).trim().is_empty()) || is_key(value)
}

/// Heuristic: expect false positives and negatives.
#[must_use]
pub fn holds_key(url: &str) -> bool {
    in_url(url)
}

fn in_url(url: &str) -> bool {
    let shown = fixed(url);
    let after = shown.split_once("://").map_or(shown.as_str(), |(_, r)| r);
    let host = after.split(['/', '?', '#']).next().unwrap_or_default();
    let query = shown.split_once('?').map_or("", |(_, q)| q);
    host.contains('@')
        || query
            .split('&')
            .any(|p| p.split_once('=').is_some_and(|(k, v)| named_key(k, v)))
        || is_key(url)
}

fn in_json(v: &serde_json::Value, name: &str) -> bool {
    use serde_json::Value as V;
    match v {
        V::String(s) => named_key(name, s),
        V::Array(a) => a.iter().any(|v| in_json(v, name)),
        V::Object(o) => o.iter().any(|(k, v)| in_json(v, k)),
        _ => false,
    }
}

/// Heuristic: expect false positives and negatives.
#[must_use]
pub fn find_secrets(r: &SourceRecord) -> Vec<Flaw> {
    let mut fields = Vec::new();
    let mut check = |field: String, found: bool| {
        if found {
            fields.push(Flaw::new(field, FlawKind::LooksLikeSecret));
        }
    };
    if let Some(a) = &r.auth {
        let page = a.sign_up.as_deref().unwrap_or_default();
        check("auth.sign_up".to_owned(), in_url(page));
        // File hashes look like keys, so allow them as samples of that type.
        let sample = a.sample.as_ref().filter(|s| s.kind != EntityType::FILE_HASH);
        let found = sample.is_some_and(|s| is_key(&s.value));
        check("auth.sample.value".to_owned(), found);
    }
    for (i, q) in r.requests.iter().enumerate() {
        check(format!("requests[{i}].url"), in_url(&q.url));
        if let Some(l) = &q.server_lookup {
            check(format!("requests[{i}].server_lookup.url"), in_url(&l.url));
        }
        for (k, v) in &q.query {
            check(format!("requests[{i}].query.{k}"), named_key(k, v));
        }
        for (k, v) in &q.headers {
            check(format!("requests[{i}].headers.{k}"), named_key(k, v));
        }
        match &q.body {
            Some(RequestBody::Json(v)) => check(format!("requests[{i}].body.json"), in_json(v, "")),
            Some(RequestBody::Form(f)) => {
                for (k, v) in f {
                    check(format!("requests[{i}].body.form.{k}"), named_key(k, v));
                }
            }
            Some(RequestBody::Raw(s)) => check(format!("requests[{i}].body.raw"), is_key(s)),
            None => {}
        }
    }
    for (i, a) in r.script.iter().flat_map(|s| s.arguments.iter().enumerate()) {
        // `--token=abc`, like a header.
        let named = a.split_once('=').is_some_and(|(k, v)| named_key(k, v));
        check(format!("script.arguments[{i}]"), named || is_key(a));
    }
    for (k, v) in &r.input.params {
        check(format!("input.params.{k}"), named_key(k, v));
    }
    for (name, url) in [
        ("link", &r.link),
        ("site.page", &r.site.as_ref().map(|s| s.page.clone())),
        ("website", &r.website),
        ("docs", &r.docs),
        ("terms", &r.terms),
    ] {
        check(name.to_owned(), url.as_deref().is_some_and(in_url));
    }
    for (name, text) in [("notes", &r.notes), ("description", &r.description)] {
        let found = match text {
            LocalText::One(s) => is_key(s),
            LocalText::PerLanguage(m) => m.values().any(|s| is_key(s)),
        };
        check(name.to_owned(), found);
    }
    if let Some(a) = &r.auth {
        check("auth.credential".to_owned(), is_key(&a.credential));
    }
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_spotted() {
        for s in [
            "0f3a9c71be5d44260f3a9c71be5d4426",
            "550e8400-e29b-41d4-a716-446655440000",
            "Bearer x8Kq2LmZ4vTn9RbYw3Hd",
            "key=wJ4alrXUt7nFEMI9K7MDENGbPx",
            "sk-abcdefghijk1",
            "AKIA0123456789ABCDEF",
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIx.c2ln",
            "text before, \"ghp_16C7e42F292c6912E7\" and after",
            "https://one.example/v1/0f3a9c71be5d44260f3a/{{input.value}}",
        ] {
            assert!(is_key(s), "{s}");
        }
        for url in [
            "https://user:pass@one.example/",
            "https://one.example/?token=short",
            "https://one.example/?q={{input.value}}&api_key=short",
        ] {
            assert!(in_url(url), "{url}");
        }
        assert!(named_key("X-Api-Key", "short"));
        assert!(named_key("token", "dG9rZW4tc2VjcmV0"), "it says more");
        assert!(named_key("key", "dG9rZW4tMjAxNw"), "it says something else");
        assert!(in_json(&serde_json::json!({"a": [{"password": "x"}]}), ""));
    }

    #[test]
    fn a_key_on_a_command_line_is_found() {
        let r: SourceRecord = serde_json::from_value(serde_json::json!({
            "schema": 1, "name": "Mine", "kind": "script", "input": {"types": ["domain"]},
            "script": {"program": "python", "arguments": ["main.py", "0f3a9c71be5d44260f3a9c71be5d4426"]}
        }))
        .unwrap();
        let found: Vec<_> = find_secrets(&r).into_iter().map(|f| f.field).collect();
        assert_eq!(found, ["script.arguments[1]"]);
    }

    #[test]
    fn ordinary_text_is_not_a_key() {
        for s in [
            "https://www.rfc-editor.org/rfc/rfc1035",
            "https://one.example/help/2024-12-03/section-4-part-2/v1.2.3",
            "BasicAuthentication",
            "ASIA-PACIFIC-REGION",
            "application/json;charset=utf-8",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64)",
            "{{input.value}}{{requestid.name}}{{param.x}}",
            "a_very_long_name_of_a_field_with_words",
            "Запитує в сервера імен вашого комп’ютера",
        ] {
            assert!(!is_key(s), "{s}");
        }
        assert!(!in_url("https://one.example/?q=%25.{{input.value}}&output=json"));
        assert!(
            !named_key("X-Api-Key", "{{param.key}}"),
            "a placeholder is no key"
        );
        assert!(!named_key("keyword", "harbour"));
        assert!(!named_key("page", "2"));
        assert!(!in_url("https://one.example/list?token=dG9rZW4tMjAxNw"));
    }
}
