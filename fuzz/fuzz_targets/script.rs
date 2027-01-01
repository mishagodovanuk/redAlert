//! Script output.
#![no_main]

use libfuzzer_sys::fuzz_target;
use osint_fuzz::must_be_storable;
use osint_kinds::fuzzing;
use osint_model::{Entity, EntityType, Found};
use std::sync::LazyLock;

static INPUT: LazyLock<Entity> = LazyLock::new(|| Entity::new(EntityType::DOMAIN, "example.com").unwrap());

fuzz_target!(init: osint_fuzz::keep_crashes(), |said: &[u8]| {
    for f in fuzzing::script(said, &INPUT) {
        match &f.found {
            Found::Entity(e) | Found::Property(e, _) => must_be_storable(e),
            Found::Link { from, to, .. } => [from, to].into_iter().for_each(must_be_storable),
        }
    }
});
