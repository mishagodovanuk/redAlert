//! Source records, recipes and rules (YAML).
#![no_main]

use libfuzzer_sys::{Corpus, fuzz_target};
use osint_fuzz::samples;
use osint_model::{Recipe, Rule, find_secrets};
use serde_json::{Value, json};
use std::sync::LazyLock;

static REPLY: LazyLock<Value> = LazyLock::new(|| {
    json!([{"id": 7, "name_value": "a.example\n*.b.example", "names": ["a.example", null, "x y"], "not_before": "2026-01-02T03:04:05",
        "events": [{"eventAction": "registration", "eventDate": "2026-01-02"}], "deep": {"value": "Example Ltd", "lei": "529900ABC"}}])
});

fuzz_target!(init: osint_fuzz::keep_crashes(), |data: &[u8]| -> Corpus {
    let Ok(text) = std::str::from_utf8(data) else {
        return Corpus::Reject;
    };
    if let Some(recipe) = osint_library::fuzzing::shelf::<Recipe>(text) {
        let _ = recipe.check();
    }
    if let Some(rule) = osint_library::fuzzing::shelf::<Rule>(text) {
        let _ = rule.check();
    }
    let Some(record) = osint_library::fuzzing::read(text) else {
        return Corpus::Keep;
    };
    let written = osint_library::fuzzing::write(&record).expect("every record can be written");
    assert_eq!(
        osint_library::fuzzing::read(&written).as_ref(),
        Some(&record),
        "{written}"
    );
    let _ = find_secrets(&record);
    if osint_kinds::fuzzing::is_sound(&record) {
        for input in record.input.types.iter().flat_map(samples) {
            let _ = osint_kinds::fuzzing::findings(&record, &REPLY, &input);
            osint_kinds::fuzzing::site(&record, text, &input);
            for q in &record.requests {
                let _ = osint_kinds::fuzzing::address(&record, &q.url, &input);
            }
        }
    }
    Corpus::Keep
});
