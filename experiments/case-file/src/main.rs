//! Prototype: encrypted SQLite case file with full-text search, and its cost. Not used by the app.
//!
//! Usage: case-file <work dir>

use rusqlite::{Connection, OpenFlags, params};
use std::{path::Path, time::Instant};

type Res<T> = Result<T, Box<dyn std::error::Error>>;
const ENTITIES: usize = 10_000;
const LINKS: usize = 20_000;

fn open(path: &Path, key: Option<&str>) -> rusqlite::Result<Connection> {
    let c = Connection::open(path)?;
    if let Some(k) = key {
        c.pragma_update(None, "key", k)?;
    }
    // Reading the schema verifies the key.
    c.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0))?;
    c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF;")?;
    Ok(c)
}

/// Use the same folding for indexing and searching. Ukrainian has three common apostrophes.
fn fold(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, '\'' | '\u{2019}' | '\u{02BC}')).flat_map(char::to_lowercase).collect()
}

fn phrase(q: &str) -> String {
    format!("\"{}\"*", fold(q).replace('"', "\"\""))
}

fn fill(c: &mut Connection) -> Res<()> {
    c.execute_batch(
        "CREATE TABLE entities(id INTEGER PRIMARY KEY, type TEXT NOT NULL, value TEXT NOT NULL, UNIQUE(type, value));
         CREATE TABLE links(id INTEGER PRIMARY KEY, a INTEGER NOT NULL REFERENCES entities, b INTEGER NOT NULL REFERENCES entities, relation TEXT NOT NULL, UNIQUE(a, b, relation));
         CREATE TABLE claims(id INTEGER PRIMARY KEY, entity INTEGER REFERENCES entities, link INTEGER REFERENCES links, prop TEXT, value TEXT, source TEXT NOT NULL, confidence INTEGER NOT NULL);
         CREATE INDEX claims_e ON claims(entity); CREATE INDEX claims_l ON claims(link);
         CREATE VIRTUAL TABLE search USING fts5(text, tokenize = \"unicode61 remove_diacritics 0\");",
    )?;
    let special = ["Олексій Ґалаґан", "Дем'янів Лаз", "Соломʼянська площа", "приклад.укр", "secret-marker-7781"];
    for start in (0..ENTITIES).step_by(50) {
        let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        for i in start..start + 50 {
            let v = special.get(i).map_or_else(|| format!("host{i}.example"), |s| (*s).to_owned());
            tx.prepare_cached("INSERT INTO entities VALUES(?1, 'domain', ?2)")?.execute(params![i as i64 + 1, v])?;
            tx.prepare_cached("INSERT INTO search(rowid, text) VALUES(?1, ?2)")?.execute(params![i as i64 + 1, fold(&v)])?;
            for p in ["registrar", "country"] {
                tx.prepare_cached("INSERT INTO claims(entity, prop, value, source, confidence) VALUES(?1, ?2, 'some value here', 'rdap', 2)")?.execute(params![i as i64 + 1, p])?;
            }
        }
        tx.commit()?;
    }
    for start in (0..LINKS).step_by(50) {
        let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        for i in start..start + 50 {
            let (a, b) = ((i % ENTITIES) as i64 + 1, ((i * 7919 + i / ENTITIES + 13) % ENTITIES) as i64 + 1);
            tx.prepare_cached("INSERT INTO links VALUES(?1, ?2, ?3, 'resolves to')")?.execute(params![i as i64 + 1, a, b])?;
            tx.prepare_cached("INSERT INTO claims(link, source, confidence) VALUES(?1, 'dns', 2)")?.execute([i as i64 + 1])?;
        }
        tx.commit()?;
    }
    Ok(())
}

fn hits(c: &Connection, q: &str) -> rusqlite::Result<i64> {
    c.query_row("SELECT count(*) FROM search WHERE search MATCH ?1", [phrase(q)], |r| r.get(0))
}

fn check(name: &str, ok: bool) -> bool {
    println!("  {} {name}", if ok { "ok  " } else { "FAIL" });
    ok
}

fn trial(dir: &Path, name: &str, key: Option<&str>) -> Res<bool> {
    println!("{name}");
    let path = dir.join(format!("{name}.sqlite"));
    let mut ok = true;
    let t = Instant::now();
    let mut c = open(&path, key)?;
    fill(&mut c)?;
    println!("  write {ENTITIES} entities, {LINKS} links in batches of 50: {:?}", t.elapsed());
    c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
    drop(c);
    println!("  file size: {:.1} MB", std::fs::metadata(&path)?.len() as f64 / 1e6);

    let t = Instant::now();
    let c = open(&path, key)?;
    println!("  open: {:?}", t.elapsed());
    let t = Instant::now();
    let n = c.prepare("SELECT id, type, value FROM entities")?.query_map([], |r| r.get::<_, String>(2))?.count();
    let m = c.prepare("SELECT a, b, relation, (SELECT max(confidence) FROM claims WHERE link = links.id) FROM links")?.query_map([], |r| r.get::<_, i64>(3))?.filter(|r| r.is_ok()).count();
    println!("  read the whole graph: {:?}", t.elapsed());
    ok &= check("all rows are there", n == ENTITIES && m == LINKS);
    let t = Instant::now();
    for _ in 0..200 {
        hits(&c, "host99")?;
    }
    println!("  one search: {:?}", t.elapsed() / 200);
    ok &= check("search ignores letter case in Ukrainian", hits(&c, "ОЛЕКСІЙ ґалаґан")? == 1);
    ok &= check("any apostrophe finds any other", hits(&c, "дем’янів")? == 1 && hits(&c, "Солом'янська")? == 1);
    ok &= check("search for a .укр domain", hits(&c, "ПРИКЛАД")? == 1);
    ok &= check("quotes and operators are plain text", hits(&c, "\" OR host1 NOT *")? == 0);
    let raw = std::fs::read(&path)?;
    let plain = raw.windows(18).any(|w| w == b"secret-marker-7781");
    ok &= check(if key.is_some() { "content is not readable in the file" } else { "content is readable without a password, as expected" }, plain != key.is_some());
    if key.is_some() {
        ok &= check("wrong password is refused", open(&path, Some("wrong")).is_err());
        ok &= check("no password is refused", open(&path, None).is_err());
        let v: String = c.query_row("SELECT sqlite3mc_version()", [], |r| r.get(0))?;
        println!("  cipher version {v}, SQLite {}", rusqlite::version());
    }
    // Second connection is read-only.
    c.execute_batch("BEGIN IMMEDIATE; UPDATE entities SET value = value WHERE id = 9;")?;
    let second = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    if let Some(k) = key {
        second.pragma_update(None, "key", k)?;
    }
    ok &= check("a second program can read during a write", second.query_row("SELECT count(*) FROM entities", [], |r| r.get::<_, i64>(0))? == ENTITIES as i64);
    ok &= check("a read-only program cannot change anything", second.execute("DELETE FROM links", []).is_err());
    c.execute_batch("COMMIT")?;
    // Online backup.
    let copy = dir.join(format!("{name}-backup.sqlite"));
    c.execute("VACUUM INTO ?1", [copy.to_string_lossy()])?;
    ok &= check("backup opens and is complete", open(&copy, key)?.query_row("SELECT count(*) FROM links", [], |r| r.get::<_, i64>(0))? == LINKS as i64);
    if key.is_some() {
        ok &= check("the backup is protected too", open(&copy, None).is_err());
    }
    Ok(ok)
}

fn main() -> Res<()> {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).ok_or("give a work folder")?).join(format!("run-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let mut ok = trial(&dir, "plain", None)?;
    if cfg!(feature = "cipher") {
        ok &= trial(&dir, "encrypted", Some("four random words here"))?;
    }
    println!("{}", if ok { "ALL OK" } else { "SOMETHING FAILED" });
    std::process::exit(i32::from(!ok));
}
