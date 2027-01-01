//! File metadata. Must terminate and return only valid details.
#![no_main]

use libfuzzer_sys::fuzz_target;
use osint_engine::{MOST_DETAILS, MOST_PARTS};

fuzz_target!(init: osint_fuzz::keep_crashes(), |file: &[u8]| {
    let read = osint_files::read(file);
    assert!(read.details.len() <= MOST_DETAILS && read.parts.len() <= MOST_PARTS);
    for d in &read.details {
        assert!(!d.value.is_empty());
        assert!(d.part.is_none_or(|p| (p as usize) < read.parts.len()));
        assert!(!d.detail.is_time() || osint_engine::date::moment(&d.value).is_some() || d.value.len() == 10 || d.value.contains(":60"));
    }
});
