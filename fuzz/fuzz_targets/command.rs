//! cURL commands.
#![no_main]

use libfuzzer_sys::{Corpus, fuzz_target};

fuzz_target!(init: osint_fuzz::keep_crashes(), |data: &[u8]| -> Corpus {
    let Ok(text) = std::str::from_utf8(data) else {
        return Corpus::Reject;
    };
    osint_kinds::fuzzing::command(text);
    Corpus::Keep
});
