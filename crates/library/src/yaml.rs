use osint_engine::LibraryError;
use osint_model::{Flaw, FlawKind, RECORD_SCHEMA, SourceRecord};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// Records are a few KB.
const LARGEST: usize = 256 << 10;

/// Parsed first, since newer records may have unknown fields.
#[derive(Deserialize)]
struct Version {
    #[serde(default)]
    schema: u32,
}

pub(crate) fn write(record: &impl Serialize) -> Result<String, LibraryError> {
    serde_saphyr::to_string(record).map_err(|e| LibraryError::Storage(Box::new(e)))
}

pub(crate) fn read(text: &str) -> Result<SourceRecord, LibraryError> {
    limited(text)?;
    let version = serde_saphyr::from_str::<Version>(text).map_or(0, |v| v.schema);
    if version > RECORD_SCHEMA {
        return Err(LibraryError::NewerVersion);
    }
    read_any(text)
}

fn flawed(field: String, flaw: FlawKind) -> LibraryError {
    LibraryError::Flawed(vec![Flaw::new(field, flaw)])
}

fn limited(text: &str) -> Result<(), LibraryError> {
    if text.len() > LARGEST {
        return Err(flawed("1:1".to_owned(), FlawKind::OutOfRange));
    }
    Ok(())
}

/// Reads YAML from outside. Errors name the line and column.
pub(crate) fn read_any<T: DeserializeOwned>(text: &str) -> Result<T, LibraryError> {
    limited(text)?;
    serde_saphyr::from_str(text).map_err(|e| {
        let place = e.location().map_or((1, 1), |l| (l.line(), l.column()));
        flawed(format!("{}:{}", place.0, place.1), FlawKind::Unreadable)
    })
}

pub(crate) fn read_plain<T: DeserializeOwned>(text: &str) -> Result<T, LibraryError> {
    serde_saphyr::from_str(text).map_err(|e| LibraryError::Storage(Box::new(e)))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed test should stop")]

    use super::*;
    use proptest::{collection, option, prelude::*};
    use serde_json::{Value, json};

    fn text() -> impl Strategy<Value = String> {
        prop_oneof![
            proptest::sample::select(vec![
                "",
                " ",
                "yes",
                "no",
                "null",
                "~",
                "1.0",
                "0x1f",
                "1e3",
                "2024-01-01",
                "- a",
                "a: b",
                "# a",
                "a #b",
                "|",
                ">",
                "&a",
                "*a",
                "!a",
                "%a",
                "@a",
                "`a`",
                "{{input.value}}",
                "[a]",
                "'",
                "\"",
                "\\",
                "\\n",
                "a\nb",
                "a\n",
                "\na",
                " a",
                "a ",
                "\t",
                "\r\n",
                "---",
                "...",
                "<<",
                "=",
                ".inf",
                "$.a[?@.b=='c']",
                "п’ять",
                "\u{85}",
                "\u{2028}",
                "\u{feff}",
                "\u{1F600}",
                "012",
                "true",
            ])
            .prop_map(str::to_owned),
            ".{0,20}",
        ]
    }

    fn map() -> impl Strategy<Value = Value> {
        collection::btree_map(text(), text(), 0..4).prop_map(|m| json!(m))
    }

    fn any_json() -> impl Strategy<Value = Value> {
        let leaf = prop_oneof![
            Just(Value::Null),
            any::<bool>().prop_map(Value::from),
            any::<i64>().prop_map(Value::from),
            text().prop_map(Value::from),
        ];
        leaf.prop_recursive(3, 12, 4, |inner| {
            prop_oneof![
                collection::vec(inner.clone(), 0..4).prop_map(Value::from),
                collection::btree_map(text(), inner, 0..4).prop_map(|m| json!(m)),
            ]
        })
    }

    fn change() -> impl Strategy<Value = Value> {
        prop_oneof![
            proptest::sample::select(vec!["lowercase", "trim_dot", "split_lines", "sha256", "date"])
                .prop_map(Value::from),
            text().prop_map(|t| json!({"split": t})),
            (text(), text()).prop_map(|(a, b)| json!({"replace": {"find": a, "with": b}})),
        ]
    }

    fn record() -> impl Strategy<Value = SourceRecord> {
        let general = (
            text(),
            prop_oneof![text().prop_map(Value::from), map()],
            option::of(text()),
            collection::vec(text(), 0..3),
            any::<bool>(),
        );
        let request = (text(), map(), map(), any_json(), text(), 0..3_u8);
        let rule = (
            text(),
            collection::vec(change(), 0..3),
            option::of(text()),
            option::of(text()),
        );
        let limits = (
            option::of(any::<u32>()),
            any::<u32>(),
            any::<u8>(),
            collection::vec(any::<u16>(), 0..3),
        );
        (general, request, rule, limits).prop_map(|(g, q, m, l)| {
            let body = match q.5 {
                0 => json!({"json": q.3}),
                1 => json!({"form": q.1}),
                _ => json!({"raw": q.4}),
            };
            serde_json::from_value(json!({
                "name": g.0, "kind": "http", "description": g.1, "icon": g.2, "tags": g.3,
                "non_commercial": g.4, "shares": if g.4 { json!(["my_type"]) } else { json!([]) }, "fallback": g.2,
                "input": {"types": ["domain", "my_type"], "params": q.1, "change": m.1},
                "requests": [{"id": q.0, "pattern": g.2, "url": q.4, "query": q.1, "headers": q.2, "body": body,
                              "pages": {"by": "cursor", "next": g.2, "start": l.1, "most": l.1}}],
                "auth": {"credential": g.0, "place": "query", "name": g.2, "sign_up": g.2,
                         "sample": {"type": "my_type", "value": g.0}},
                "dns": {"records": g.3},
                "site": {"page": q.4, "found_texts": g.3, "missing_texts": g.3, "blocked_texts": g.3,
                         "moved_is_missing": g.4, "nobody": g.2},
                "phone": {"country": g.2},
                "script": {"program": g.0, "arguments": g.3, "folder": g.2},
                "response": {"format": "csv", "columns": g.3, "nothing_found": l.3, "bad_key": l.3,
                             "says": [{"value": m.0, "matches": m.0, "means": "bad_key"}, {"value": m.0, "matches": g.0}]},
                "mapping": [{"each": m.0, "value": m.0, "change": m.1, "join": m.2, "keep_matching": m.2, "type": "company",
                             "official": {"register": m.0, "number": m.0, "change": m.1}, "relation": m.3,
                             "percent": {"value": m.0, "change": m.1}},
                            {"each": m.0, "value": m.0, "property": m.0, "verdict": g.4}],
                "limits": {"per_hour": l.0, "results": l.1, "retries": l.2},
            }))
            .unwrap()
        })
    }

    proptest! {
        /// Export and import give the same record.
        #[test]
        fn nothing_is_lost(r in record()) {
            let yaml = write(&r).unwrap();
            prop_assert_eq!(read(&yaml).unwrap(), r, "{}", yaml);
        }

        #[test]
        fn any_text_is_read_or_refused(s in "\\PC{0,200}") {
            let _ = read(&s);
        }
    }

    #[test]
    fn hostile_files_are_refused_quickly() {
        use std::fmt::Write as _;
        let mut bomb = "a0: &a0 [x, x, x, x, x, x, x, x, x]\n".to_owned();
        for i in 1..12 {
            let prev = format!("*a{}, ", i - 1).repeat(9);
            writeln!(bomb, "a{i}: &a{i} [{prev}]").unwrap();
        }
        let deep = "[".repeat(100_000);
        let started = std::time::Instant::now();
        for text in [
            bomb.as_str(),
            &deep,
            &"a".repeat(LARGEST + 1),
            "",
            "a: 1\na: 2",
            "name: x",
        ] {
            assert!(matches!(read(text), Err(LibraryError::Flawed(_))));
        }
        // Alias bomb. The time limit is generous for debug builds.
        assert!(started.elapsed().as_secs() < 30);
    }

    #[test]
    fn a_newer_record_is_named_as_such() {
        assert!(matches!(
            read("schema: 99\nnovelty: [1]"),
            Err(LibraryError::NewerVersion)
        ));
    }
}
