//! Opening databases safely. Case files from others are untrusted.

use crate::{Result, db, key::Key};
use osint_engine::CaseError;
use rusqlite::{Connection, OpenFlags, config::DbConfig};
use std::{collections::BTreeSet, path::Path, time::Duration};

const APPLICATION_ID: i32 = 0x4F53_4743;
/// Migrations. `user_version` is the number of applied scripts.
const MIGRATIONS: &[&str] = &[
    include_str!("schema.sql"),
    include_str!("schema-2.sql"),
    include_str!("schema-3.sql"),
    include_str!("schema-4.sql"),
    include_str!("schema-5.sql"),
    include_str!("schema-6.sql"),
    include_str!("schema-7.sql"),
    include_str!("schema-8.sql"),
    include_str!("schema-9.sql"),
];

/// Per-connection settings.
fn configure(c: &Connection) -> rusqlite::Result<()> {
    c.busy_timeout(Duration::from_secs(5))?;
    c.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
    c.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;
    // Keep temporary data in memory, so nothing leaks to disk.
    c.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA temp_store=MEMORY; PRAGMA cell_size_check=ON; PRAGMA mmap_size=0;",
    )
}

fn connect(path: &Path, key: Option<&Key>, flags: OpenFlags) -> Result<Connection> {
    let c = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NO_MUTEX).map_err(db)?;
    if let Some(key) = key {
        key.unlock(&c)?;
    }
    configure(&c).map_err(db)?;
    Ok(c)
}

pub(crate) fn reader(path: &Path, key: Option<&Key>) -> Result<Connection> {
    connect(path, key, OpenFlags::SQLITE_OPEN_READ_ONLY)
}

/// No journal file, for files no other process knows yet.
pub(crate) fn lone_writer(path: &Path, key: Option<&Key>) -> Result<Connection> {
    let c = connect(path, key, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    c.pragma_update(None, "journal_mode", "MEMORY").map_err(db)?;
    Ok(c)
}

pub(crate) fn writer(path: &Path, key: Option<&Key>) -> Result<Connection> {
    let c = connect(path, key, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;")
        .map_err(db)?;
    Ok(c)
}

pub(crate) fn memory() -> Result<Connection> {
    let mut c = Connection::open_in_memory().map_err(db)?;
    configure(&c).map_err(db)?;
    migrate(&mut c, MIGRATIONS.len()).map_err(db)?;
    Ok(c)
}

fn version(c: &Connection) -> rusqlite::Result<usize> {
    let v: i64 = c.pragma_query_value(None, "user_version", |r| r.get(0))?;
    Ok(usize::try_from(v).unwrap_or(0))
}

fn migrate(c: &mut Connection, target: usize) -> rusqlite::Result<()> {
    let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    for script in MIGRATIONS.iter().take(target).skip(version(&tx)?) {
        tx.execute_batch(script)?;
    }
    tx.pragma_update(None, "application_id", APPLICATION_ID)?;
    tx.pragma_update(None, "user_version", i64::try_from(target).unwrap_or(0))?;
    tx.commit()
}

/// Creates a database of schema version 1, to test migrations.
#[cfg(test)]
pub(crate) fn first_version(c: &mut Connection) -> Result<()> {
    migrate(c, 1).map_err(db)
}

/// Same, one version before `version`.
#[cfg(test)]
pub(crate) fn version_before(c: &mut Connection, version: usize) -> Result<()> {
    migrate(c, version - 1).map_err(db)
}

pub(crate) fn upgrade(c: &mut Connection) -> Result<()> {
    migrate(c, MIGRATIONS.len()).map_err(db)
}

/// Validates a file before use. Returns whether it needs a migration.
pub(crate) fn inspect(c: &Connection) -> Result<bool> {
    let id: i32 = c
        .pragma_query_value(None, "application_id", |r| r.get(0))
        .map_err(db)?;
    let v = version(c).map_err(db)?;
    if id != APPLICATION_ID || v == 0 {
        return Err(CaseError::Damaged);
    }
    if v > MIGRATIONS.len() {
        return Err(CaseError::NewerVersion);
    }
    let mut expected = Connection::open_in_memory().map_err(db)?;
    migrate(&mut expected, v).map_err(db)?;
    // Check the schema first: foreign triggers, views or generated columns must never run.
    if schema(c).map_err(db)? != schema(&expected).map_err(db)? {
        return Err(CaseError::Damaged);
    }
    let check: String = c
        .query_row("PRAGMA quick_check(1)", [], |r| r.get(0))
        .map_err(db)?;
    let orphans = c
        .prepare("PRAGMA foreign_key_check")
        .and_then(|mut s| s.exists([]))
        .map_err(db)?;
    if check != "ok" || orphans {
        return Err(CaseError::Damaged);
    }
    Ok(v < MIGRATIONS.len())
}

/// Schema objects, without the shadow tables of FTS5, whose layout depends on the SQLite version.
fn schema(c: &Connection) -> rusqlite::Result<BTreeSet<(String, String, Option<String>)>> {
    c.prepare(
        "SELECT type, name, sql FROM sqlite_schema WHERE NOT (type = 'table' AND name GLOB 'search_*')",
    )?
    .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
    .collect()
}
