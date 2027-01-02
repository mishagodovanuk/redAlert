//! Small parsers: dates, JSONPath, regexes, templates, HTTP headers.
#![no_main]

use libfuzzer_sys::{Corpus, fuzz_target};
use osint_fuzz::RECORDS;
use serde_json::Value;
use std::sync::LazyLock;

static SAMPLE: LazyLock<Value> = LazyLock::new(|| serde_json::to_value(&RECORDS[0]).unwrap());

fuzz_target!(init: osint_fuzz::keep_crashes(), |data: &[u8]| -> Corpus {
    let Ok(text) = std::str::from_utf8(data) else {
        return Corpus::Reject;
    };
    osint_kinds::fuzzing::pieces(text, &SAMPLE);
    osint_platform::fuzz_headers(text);
    Corpus::Keep
});
