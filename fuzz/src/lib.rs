//! Shared helpers of the fuzz targets.

#[cfg(all(windows, target_env = "msvc"))]
mod windows;

use osint_model::{Entity, EntityType, Identity, SourceRecord};
use std::{fs, path::Path, sync::LazyLock};

/// Runnable default sources, sorted by file name. Folders only contain links.
pub static RECORDS: LazyLock<Vec<SourceRecord>> = LazyLock::new(|| {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../sources");
    let mut files: Vec<_> = fs::read_dir(folder).unwrap().map(|f| f.unwrap().path()).collect();
    files.retain(|f| f.extension().is_some_and(|e| e == "yaml"));
    files.sort();
    let read = |f| osint_library::fuzzing::read(&fs::read_to_string(f).unwrap()).unwrap();
    files.into_iter().map(read).collect()
});

/// Sample entities of a type. Not every source accepts all of them.
pub fn samples(kind: &EntityType) -> Vec<Entity> {
    if kind.needs_identity() {
        let identity = Identity::Official {
            register: "lei",
            number: "529900ABC",
        };
        return Entity::named(kind.clone(), "Example Ltd", identity)
            .into_iter()
            .collect();
    }
    let texts = [
        "www.example.com",
        "192.0.2.1",
        "192.0.2.0/24",
        "AS64500",
        "https://www.example.com/a?b=c",
        "a@example.com",
        "d41d8cd98f00b204e9800998ecf8427e",
        "+380441234567",
        "020 7946 0000",
        "+1 (202) 555-0143",
        "CVE-2026-1234",
        "example",
        "https://github.com/example",
        "https://bsky.app/profile/example.com",
        "https://guild.example/@example",
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    ];
    texts
        .iter()
        .filter_map(|t| Entity::new(kind.clone(), t).ok())
        .collect()
}

/// Storage round trip.
pub fn must_be_storable(e: &Entity) {
    let back = Entity::stored(e.kind().clone(), e.value(), e.display());
    let back = back.unwrap_or_else(|_| panic!("cannot be read back: {e:?}"));
    // Accounts keep their letter case only in the display text.
    assert_eq!(back.value(), e.value());
}

/// Turns panics into aborts that libFuzzer notices. On Windows the process otherwise ends before the input is
/// written.
pub fn keep_crashes() {
    unsafe extern "C" {
        safe fn abort() -> !;
    }
    std::panic::set_hook(Box::new(|info| {
        eprintln!("{info}");
        abort()
    }));
}
