//! Downloaded lists with the default rules, followed by a search.
#![no_main]

use libfuzzer_sys::{Corpus, fuzz_target};
use osint_fuzz::RECORDS;
use osint_kinds::fuzzing;
use osint_model::SourceRecord;
use std::sync::LazyLock;

static LISTS: LazyLock<Vec<&SourceRecord>> =
    LazyLock::new(|| RECORDS.iter().filter(|r| r.list.is_some()).collect());

fuzz_target!(init: osint_fuzz::keep_crashes(), |data: &[u8]| -> Corpus {
    let Some((n, rest)) = data.split_first() else {
        return Corpus::Reject;
    };
    let Some(end) = rest.iter().position(|b| *b == b'\n') else {
        return Corpus::Reject;
    };
    let name = String::from_utf8_lossy(&rest[..end]);
    fuzzing::list(LISTS[usize::from(*n) % LISTS.len()], &name, &rest[end + 1..]);
    Corpus::Keep
});
