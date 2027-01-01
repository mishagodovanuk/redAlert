//! Reply formats other than JSON (see `reply`).
#![no_main]

use libfuzzer_sys::{Corpus, fuzz_target};

fuzz_target!(init: osint_fuzz::keep_crashes(), |data: &[u8]| -> Corpus {
    osint_kinds::fuzzing::formats(data);
    Corpus::Keep
});
