//! Builds SQLite3 Multiple Ciphers as a static library: `build-sqlite3mc <source dir> <output dir>`

use std::path::PathBuf;

fn main() {
    let mut args = std::env::args().skip(1).map(PathBuf::from);
    let (src, out) = (args.next().expect("source folder"), args.next().expect("output folder"));
    let target = format!("{}-{}", std::env::consts::ARCH, match std::env::consts::OS {
        "windows" => "pc-windows-msvc",
        "macos" => "apple-darwin",
        _ => "unknown-linux-gnu",
    });
    cc::Build::new()
        .file(src.join("sqlite3mc_amalgamation.c"))
        .include(&src)
        .target(&target)
        .host(&target)
        .opt_level(2)
        .out_dir(&out)
        .cargo_metadata(false)
        .warnings(false)
        .define("SQLITE_ENABLE_FTS5", "1")
        .define("SQLITE_THREADSAFE", "1")
        .define("SQLITE_ENABLE_COLUMN_METADATA", "1")
        .define("SQLITE_DEFAULT_FOREIGN_KEYS", "1")
        .compile("sqlite3");
}
