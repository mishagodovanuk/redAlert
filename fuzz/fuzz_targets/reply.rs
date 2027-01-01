//! JSON replies with the rules of the default sources.
#![no_main]

use libfuzzer_sys::{Corpus, fuzz_target};
use osint_fuzz::{RECORDS, must_be_storable, samples};
use osint_kinds::fuzzing;
use osint_model::Found;

fuzz_target!(init: osint_fuzz::keep_crashes(), |data: &[u8]| -> Corpus {
    let Some((n, reply)) = data.split_first() else {
        return Corpus::Reject;
    };
    let Ok(reply) = serde_json::from_slice(reply) else {
        return Corpus::Reject;
    };
    let n = usize::from(*n);
    let record = &RECORDS[n % RECORDS.len()];
    let kinds = &record.input.types;
    let inputs = samples(&kinds[n / RECORDS.len() % kinds.len()]);
    let mut read = inputs.into_iter().filter_map(|i| Some((fuzzing::findings(record, &reply, &i)?, i)));
    let (found, input) = read.next().expect("no sample fits this source");
    for f in found {
        assert!(f.period.is_valid());
        match &f.found {
            Found::Entity(e) | Found::Property(e, _) => must_be_storable(e),
            Found::Link { from, to, .. } => [from, to].into_iter().for_each(must_be_storable),
        }
    }
    for l in record.requests.iter().filter_map(|q| q.server_lookup.as_ref()) {
        let _ = fuzzing::server(l, &reply, input.value());
    }
    Corpus::Keep
});
