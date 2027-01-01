//! JSONPath (RFC 9535) evaluation.

use serde_json::Value;
use serde_json_path::JsonPath;

/// Parses a path. Rejects ones that could be very slow on large replies: more than two `..`, or `$` inside a
/// filter.
pub(crate) fn path(p: &str) -> Option<JsonPath> {
    let mut quote = None;
    let mut top = 0;
    let mut escaped = false;
    for c in p.chars() {
        match (quote, c) {
            _ if escaped => escaped = false,
            (Some(_), '\\') => escaped = true,
            (Some(q), _) if c == q => quote = None,
            (None, '\'' | '"') => quote = Some(c),
            (None, '$') => top += 1,
            _ => {}
        }
    }
    if p.len() > 500 || top != 1 || p.matches("..").count() > 2 {
        return None;
    }
    JsonPath::parse(p).ok()
}

/// Scalar as text. `None` for arrays, objects and null.
pub(crate) fn text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

pub(crate) fn texts(p: &JsonPath, v: &Value) -> Vec<String> {
    p.query(v).all().into_iter().filter_map(text).collect()
}

/// Like [`texts`], but flattens arrays, e.g. address lines.
pub(crate) fn texts_and_lists(p: &JsonPath, v: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for found in p.query(v).all() {
        match found {
            Value::Array(a) => out.extend(a.iter().filter_map(text)),
            other => out.extend(text(other)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::path;

    #[test]
    fn slow_paths_are_refused() {
        for good in [
            "$",
            "$[*]",
            "$..a[?@.b=='$x']",
            "$..entities[?@.roles[?@=='registrar']]",
        ] {
            assert!(path(good).is_some(), "{good}");
        }
        for bad in [
            "",
            "a",
            "$[",
            "$..a..b..c",
            "$[?@.a==$.b]",
            "$[?@.a=='x' && $..b]",
        ] {
            assert!(path(bad).is_none(), "{bad}");
        }
    }
}
