//! Value transformations.

use osint_engine::date;
use osint_model::Change;
use regex::{Regex, RegexBuilder};
use sha2::{Digest, Sha256};
use std::fmt::Write;

/// A tenth of the default limit.
const PATTERN_SIZE: usize = 1 << 20;
const PATTERN_LENGTH: usize = 1000;

/// Compiles a regex. The `regex` crate guarantees linear time, and the size is limited.
pub(crate) fn pattern(p: &str) -> Option<Regex> {
    if p.is_empty() || p.len() > PATTERN_LENGTH {
        return None;
    }
    RegexBuilder::new(p).size_limit(PATTERN_SIZE).build().ok()
}

fn sha256(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .fold(String::with_capacity(64), |mut s, b| {
            let _ = write!(s, "{b:02x}"); // infallible for String
            s
        })
}

/// Applies the changes in order. A value may be dropped or split.
pub(crate) fn apply(changes: &[Change], values: Vec<String>) -> Vec<String> {
    changes.iter().fold(values, |v, c| one(c, v))
}

fn one(change: &Change, values: Vec<String>) -> Vec<String> {
    let each = |f: &dyn Fn(&str) -> String| values.iter().map(|v| f(v)).collect();
    match change {
        Change::Lowercase => each(&str::to_lowercase),
        Change::Trim => each(&|v| v.trim().to_owned()),
        Change::TrimDot => each(&|v| v.strip_suffix('.').unwrap_or(v).to_owned()),
        Change::StripWildcard => each(&|v| v.strip_prefix("*.").unwrap_or(v).to_owned()),
        Change::StripWww => each(&|v| v.strip_prefix("www.").unwrap_or(v).to_owned()),
        Change::SplitLines => values
            .iter()
            .flat_map(|v| v.lines())
            .map(|l| l.trim().to_owned())
            .collect(),
        Change::Split(by) if by.is_empty() => values,
        Change::Split(by) => {
            let parts = values.iter().flat_map(|v| v.split(by.as_str()));
            parts.map(|p| p.trim().to_owned()).collect()
        }
        Change::Extract(p) => {
            let Some(p) = pattern(p) else { return Vec::new() };
            let first = |v: &String| {
                let c = p.captures(v)?;
                Some(c.get(1).or_else(|| c.get(0))?.as_str().to_owned())
            };
            values.iter().filter_map(first).collect()
        }
        Change::Replace { find, with } => {
            let Some(p) = pattern(find) else { return Vec::new() };
            each(&|v| p.replace_all(v, with.as_str()).into_owned())
        }
        Change::Sha256 => each(&|v| sha256(v)),
        Change::Date => {
            let dates = values.iter().filter_map(|v| date::stated(v));
            dates.filter_map(date::written).collect()
        }
        Change::Default(d) if values.iter().all(String::is_empty) => vec![d.clone()],
        Change::Default(_) => values,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_change_does_what_its_name_says() {
        let re = |s: &str| s.to_owned();
        let cases: Vec<(Change, &[&str], &[&str])> = vec![
            (Change::Lowercase, &["АБВ.Example"], &["абв.example"]),
            (Change::Trim, &[" a "], &["a"]),
            (Change::TrimDot, &["a.example.", "b"], &["a.example", "b"]),
            (Change::StripWildcard, &["*.a", "a.*.b"], &["a", "a.*.b"]),
            (Change::StripWww, &["www.a", "a.www.b"], &["a", "a.www.b"]),
            (Change::SplitLines, &["a\nb\r\nc"], &["a", "b", "c"]),
            (Change::Split(re(",")), &["a, b", "c"], &["a", "b", "c"]),
            (Change::Split(String::new()), &["ab"], &["ab"]),
            (Change::Extract(re(r"AS(\d+)")), &["AS12 x", "none"], &["12"]),
            (Change::Extract(re(r"\d+")), &["a7"], &["7"]),
            (Change::Extract(re("(")), &["a"], &[]),
            (
                Change::Replace {
                    find: re("a+"),
                    with: re("-"),
                },
                &["baab"],
                &["b-b"],
            ),
            (
                Change::Date,
                &["2026-12-29T10:00:00Z", "soon", "2026", "12/2026", "03/04/2026"],
                &["2026-12-29", "2026", "2026-12"],
            ),
            (
                Change::Sha256,
                &["", "abc"],
                &[
                    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
                    "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
                ],
            ),
            (Change::Default(re("x")), &[], &["x"]),
            (Change::Default(re("x")), &["", ""], &["x"]),
            (Change::Default(re("x")), &["", "a"], &["", "a"]),
        ];
        for (change, before, after) in cases {
            let before = before.iter().map(|s| re(s)).collect();
            assert_eq!(apply(std::slice::from_ref(&change), before), after, "{change:?}");
        }
    }
}
