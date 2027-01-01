//! Links SQLite3 Multiple Ciphers, built by `build.rs`. No API.
//!
//! `rusqlite` is built without its bundled SQLite, so crates using it need `use osint_sqlite as _;` to link.
//! Files without a key are plain SQLite files.

#[cfg(test)]
mod tests {
    use crate as _;

    #[test]
    fn the_encrypting_sqlite_is_linked() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        let v: String = c
            .query_row("SELECT sqlite3mc_version()", [], |r| r.get(0))
            .unwrap();
        assert!(v.contains("Multiple Ciphers"), "{v}");
        assert_eq!(rusqlite::version(), sqlite3mc_src::SQLITE_VERSION);
        // Verify the compile-time options.
        for option in [
            "ENABLE_FTS5",
            "TEMP_STORE=3",
            "OMIT_LOAD_EXTENSION",
            "THREADSAFE=1",
        ] {
            let on: bool = c
                .query_row("SELECT sqlite_compileoption_used(?1)", [option], |r| r.get(0))
                .unwrap();
            assert!(on, "{option}");
        }
    }
}
