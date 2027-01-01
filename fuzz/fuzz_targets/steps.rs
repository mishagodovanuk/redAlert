//! Undo steps from an untrusted case file.
#![no_main]

use libfuzzer_sys::{Corpus, fuzz_target};

fuzz_target!(init: osint_fuzz::keep_crashes(), |data: &[u8]| -> Corpus {
    let Ok(steps) = std::str::from_utf8(data) else {
        return Corpus::Reject;
    };
    if serde_json::from_str::<serde_json::Value>(steps).is_err() {
        return Corpus::Reject;
    }
    osint_store::fuzz_steps(steps);
    Corpus::Keep
});
