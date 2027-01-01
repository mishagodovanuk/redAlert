//! Value normalisation for all types.
#![no_main]

use libfuzzer_sys::{Corpus, fuzz_target};
use osint_fuzz::must_be_storable;
use osint_model::{Entity, EntityType, Identity, detect, fold, tidy};

fuzz_target!(init: osint_fuzz::keep_crashes(), |data: &[u8]| -> Corpus {
    let Some((n, text)) = data.split_first() else {
        return Corpus::Reject;
    };
    let Ok(text) = std::str::from_utf8(text) else {
        return Corpus::Reject;
    };
    let kinds = EntityType::BUILT_IN;
    let kind = &kinds[usize::from(*n) % kinds.len()];
    if kind.needs_identity() {
        let (name, rest) = text.split_once('\n').unwrap_or((text, "a"));
        let (register, number) = rest.split_once('\n').unwrap_or((rest, "1"));
        for identity in [Identity::Official { register, number }, Identity::Within(rest)] {
            if let Ok(e) = Entity::named(kind.clone(), name, identity) {
                must_be_storable(&e);
            }
        }
    } else if let Ok(e) = Entity::new(kind.clone(), text) {
        must_be_storable(&e);
        // The display form must parse back to the same entity.
        let seen = Entity::new(kind.clone(), e.display()).expect("what is shown can be entered");
        assert_eq!(seen.value(), e.value());
        if let Some((_, d)) = e.derived() {
            must_be_storable(&d);
        }
    }
    for f in [tidy, fold] {
        assert_eq!(f(&f(text)), f(text));
    }
    for kind in detect(text) {
        let fits = kind.needs_identity() || Entity::new(kind.clone(), text).is_ok();
        assert!(fits, "{kind:?} was offered");
    }
    Corpus::Keep
});
