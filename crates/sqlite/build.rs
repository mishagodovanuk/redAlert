//! Builds SQLite3 Multiple Ciphers, an SQLite amalgamation with encryption (ADR 0003).

fn main() {
    let folder = sqlite3mc_src::source_dir();
    let mut c = cc::Build::new();
    c.file(folder.join(sqlite3mc_src::SOURCE_FILE))
        .include(folder)
        .warnings(false)
        // Linked below, independent of the library order.
        .cargo_metadata(false);
    for (name, value) in [
        ("SQLITE_THREADSAFE", "1"),
        ("SQLITE_ENABLE_API_ARMOR", "1"),
        ("SQLITE_ENABLE_FTS5", "1"),
        ("SQLITE_ENABLE_STAT4", "1"),
        ("SQLITE_DEFAULT_FOREIGN_KEYS", "1"),
        // Temporary data stays in memory.
        ("SQLITE_TEMP_STORE", "3"),
        // No loadable extensions.
        ("SQLITE_OMIT_LOAD_EXTENSION", "1"),
        // Only the cipher used by `osint-store`.
        ("HAVE_CIPHER_AES_128_CBC", "0"),
        ("HAVE_CIPHER_AES_256_CBC", "0"),
        ("HAVE_CIPHER_SQLCIPHER", "0"),
        ("HAVE_CIPHER_RC4", "0"),
        ("HAVE_CIPHER_ASCON128", "0"),
        ("HAVE_CIPHER_AEGIS", "0"),
        ("HAVE_CIPHER_AES_256_GCM", "0"),
    ] {
        c.define(name, value);
    }
    if std::env::var("CARGO_CFG_TARGET_FAMILY").is_ok_and(|f| f == "unix") {
        c.define("HAVE_USLEEP", "1").define("HAVE_LOCALTIME_R", "1");
    }
    c.compile("sqlite3mc");
    if let Some(out) = std::env::var_os("OUT_DIR") {
        println!("cargo::rustc-link-search=native={}", out.display());
    }
    println!("cargo::rustc-link-lib=static:+whole-archive=sqlite3mc");
    println!("cargo::rerun-if-changed=build.rs");
}
