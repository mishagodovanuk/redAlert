//! Source library in SQLite: records, revisions, trash and credentials.
//!
//! Keys are stored in the OS keychain, not here.

mod pack;
mod shelf;
mod yaml;

pub use pack::Origin;

/// Parser entry points for the targets in `fuzz/`.
#[cfg(fuzzing)]
#[doc(hidden)]
pub mod fuzzing {
    use osint_model::SourceRecord;
    use serde::{Serialize, de::DeserializeOwned};

    #[must_use]
    pub fn read(text: &str) -> Option<SourceRecord> {
        crate::yaml::read(text).ok()
    }
    #[must_use]
    pub fn write(record: &SourceRecord) -> Option<String> {
        crate::yaml::write(record).ok()
    }
    /// Reads a recipe or rule and checks the round trip.
    pub fn shelf<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(text: &str) -> Option<T> {
        let item: T = crate::yaml::read_any(text).ok()?;
        let written = crate::yaml::write(&item).expect("every item can be written");
        assert_eq!(
            crate::yaml::read_any::<T>(&written).ok().as_ref(),
            Some(&item),
            "{written}"
        );
        Some(item)
    }
}

use osint_engine::{
    Clock, Credential, HandedOut, Library, LibraryError, LogOf, OnlineMap, Pack, PastRequests, Picks,
    RecipeRow, RecipeVersion, Releases, RevisionRow, Route, RuleRow, RuleVersion, SourceEntry, SourceRow,
    SystemClock,
};
use osint_model::{Recipe, Rule, SourceKind, SourceRecord, fold};
use osint_sqlite as _;
use rusqlite::{Connection, ErrorCode, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    fs,
    hash::{BuildHasher, RandomState},
    path::Path,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

const SCHEMA: &str = include_str!("schema.sql");
const VERSION: i64 = 11;
const DAY: i64 = 24 * 3600 * 1000;

/// Migration to version 2.
const SETTINGS: &str = "CREATE TABLE settings(name TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;";
/// Migration to version 3.
const REQUESTS: &str = "
    CREATE TABLE requests(
        id INTEGER PRIMARY KEY,
        source TEXT NOT NULL REFERENCES sources ON DELETE CASCADE,
        at INTEGER NOT NULL
    ) STRICT;
    CREATE INDEX requests_source ON requests(source, id);
    CREATE TABLE pauses(source TEXT PRIMARY KEY REFERENCES sources ON DELETE CASCADE, until INTEGER NOT NULL) STRICT;";

/// Migration to version 4. Shipped records are restored from the history, except for purged sources.
const GIVEN: &str = "
    ALTER TABLE handed_out ADD COLUMN record TEXT;
    UPDATE handed_out SET record = (SELECT record FROM revisions r WHERE r.revision = handed_out.revision);";

/// Migration to version 5.
const RECIPES: &str = "
    CREATE TABLE recipes(
        id TEXT PRIMARY KEY,
        revision INTEGER NOT NULL,
        deleted INTEGER NOT NULL DEFAULT 0,
        record TEXT NOT NULL
    ) STRICT;";

/// Migration to version 6.
const FAVOURITES: &str = "ALTER TABLE sources ADD COLUMN favourite INTEGER NOT NULL DEFAULT 0;";

/// Migration to version 7.
const RULES: &str = "
    CREATE TABLE rules(
        id TEXT PRIMARY KEY,
        revision INTEGER NOT NULL,
        deleted INTEGER NOT NULL DEFAULT 0,
        record TEXT NOT NULL
    ) STRICT;";

/// Migration to version 8.
const SCRIPTS: &str = "
    CREATE TABLE allowed_scripts(
        source TEXT PRIMARY KEY REFERENCES sources ON DELETE CASCADE,
        mark TEXT NOT NULL,
        at INTEGER NOT NULL
    ) STRICT;";

/// Migration to version 9. Times of earlier changes are unknown.
const HISTORY: &str = "
    CREATE TABLE recipes_history(
        id TEXT NOT NULL REFERENCES recipes ON DELETE CASCADE,
        revision INTEGER NOT NULL,
        saved INTEGER,
        record TEXT NOT NULL,
        PRIMARY KEY(id, revision)
    ) STRICT, WITHOUT ROWID;
    CREATE TABLE rules_history(
        id TEXT NOT NULL REFERENCES rules ON DELETE CASCADE,
        revision INTEGER NOT NULL,
        saved INTEGER,
        record TEXT NOT NULL,
        PRIMARY KEY(id, revision)
    ) STRICT, WITHOUT ROWID;
    INSERT INTO recipes_history SELECT id, revision, NULL, record FROM recipes;
    INSERT INTO rules_history SELECT id, revision, NULL, record FROM rules;";

/// Migration to version 10. Filled in by [`shelf::mark_all`].
const SHIPPED: &str = "
    CREATE TABLE recipes_given(id TEXT PRIMARY KEY, record TEXT NOT NULL) STRICT;
    CREATE TABLE rules_given(id TEXT PRIMARY KEY, record TEXT NOT NULL) STRICT;";

/// Migration to version 11. Earlier requests count for the key their source uses now.
const KEY_LOGS: &str = "
    ALTER TABLE credentials ADD COLUMN together INTEGER NOT NULL DEFAULT 1;
    CREATE TABLE key_requests(
        id INTEGER PRIMARY KEY,
        credential TEXT NOT NULL REFERENCES credentials ON DELETE CASCADE,
        at INTEGER NOT NULL
    ) STRICT;
    CREATE INDEX key_requests_credential ON key_requests(credential, at);
    CREATE TABLE key_pauses(credential TEXT PRIMARY KEY REFERENCES credentials ON DELETE CASCADE, until INTEGER NOT NULL) STRICT;
    CREATE TEMP VIEW uses AS SELECT s.id AS source, c.id AS credential FROM sources s
        JOIN revisions r ON r.revision = s.revision
        JOIN credentials c ON c.name = r.record ->> '$.auth.credential';
    INSERT INTO key_requests(credential, at)
        SELECT u.credential, q.at FROM requests q JOIN uses u ON u.source = q.source ORDER BY q.at;
    INSERT INTO key_pauses
        SELECT u.credential, max(p.until) FROM pauses p JOIN uses u ON u.source = p.source GROUP BY u.credential;
    DROP VIEW uses;";

/// (id, YAML)
const DEFAULT_RULES: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/rules.rs"));
/// (id, YAML)
const DEFAULT_RECIPES: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/recipes.rs"));
/// (id, YAML)
const DEFAULTS: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/defaults.rs"));

type Result<T> = std::result::Result<T, LibraryError>;

fn db(e: rusqlite::Error) -> LibraryError {
    match e.sqlite_error_code() {
        Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt) => LibraryError::Damaged,
        _ if e == rusqlite::Error::QueryReturnedNoRows => LibraryError::NotFound,
        _ => LibraryError::Storage(Box::new(e)),
    }
}

/// Library database. Can be shared by several processes.
pub struct LibraryFile {
    db: Mutex<Connection>,
    clock: Arc<dyn Clock>,
    origin: Origin,
}

impl std::fmt::Debug for LibraryFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LibraryFile").finish_non_exhaustive()
    }
}

fn random() -> String {
    // Only needs to be unique, not secret.
    format!("{:016x}", RandomState::new().hash_one(0))
}

/// Readable id, e.g. `my-registry-1f0c9a2b`.
fn new_id(name: &str) -> String {
    let mut slug = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
        if slug.len() >= 30 {
            break;
        }
    }
    let end = random();
    format!("{}-{}", slug.trim_matches('-'), &end[..10])
        .trim_matches('-')
        .to_owned()
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<(SourceRow, Option<SourceRecord>)> {
    let text: String = r.get("record")?;
    let record: Option<SourceRecord> = serde_json::from_str(&text).ok();
    let mut out = SourceRow {
        id: r.get("id")?,
        name: String::new(),
        description: osint_model::LocalText::default(),
        icon: None,
        kind: osint_model::SourceKind::default(),
        inputs: Vec::new(),
        fills_in: false,
        categories: Vec::new(),
        tags: Vec::new(),
        contact: osint_model::Contact::default(),
        shares: Vec::new(),
        non_commercial: false,
        credential: None,
        key_optional: false,
        enabled: r.get("enabled")?,
        favourite: r.get("favourite")?,
        deleted: r.get("deleted")?,
        test_passed: r.get("passed")?,
        revision: r.get("revision")?,
    };
    if let Some(s) = &record {
        out.name.clone_from(&s.name);
        out.description.clone_from(&s.description);
        out.icon.clone_from(&s.icon);
        out.kind = s.kind;
        out.inputs.clone_from(&s.input.types);
        out.fills_in = s.link.as_deref().is_some_and(|l| l.contains("{{"));
        out.categories.clone_from(&s.categories);
        out.tags.clone_from(&s.tags);
        out.contact = s.contact;
        out.shares.clone_from(&s.shares);
        out.non_commercial = s.non_commercial;
        out.credential = s.auth.as_ref().map(|a| a.credential.clone());
        out.key_optional = s.auth.as_ref().is_some_and(|a| a.optional);
    }
    Ok((out, record))
}

const SELECT: &str = "SELECT s.id, s.enabled, s.favourite, s.deleted, s.revision, r.record,
    iif(s.tested = s.revision, s.passed, NULL) AS passed
    FROM sources s JOIN revisions r ON r.revision = s.revision";

/// Saves a new revision of an existing source.
fn save(tx: &Transaction<'_>, id: &str, record: &SourceRecord, now: i64) -> Result<i64> {
    let text = serde_json::to_string(record).map_err(|e| LibraryError::Storage(Box::new(e)))?;
    tx.execute(
        "INSERT INTO revisions(source, saved, record) VALUES(?1, ?2, ?3)",
        params![id, now, text],
    )
    .map_err(db)?;
    let revision = tx.last_insert_rowid();
    tx.execute(
        "UPDATE sources SET revision = ?2 WHERE id = ?1",
        params![id, revision],
    )
    .map_err(db)?;
    Ok(revision)
}

fn insert(tx: &Transaction<'_>, id: &str, record: &SourceRecord, enabled: bool, now: i64) -> Result<i64> {
    tx.execute(
        "INSERT INTO sources(id, revision, enabled) VALUES(?1, 0, ?2)",
        params![id, enabled],
    )
    .map_err(db)?;
    save(tx, id, record, now)
}

/// Remembers the shipped version of a default source.
fn give(tx: &Transaction<'_>, id: &str, revision: i64, record: &SourceRecord) -> Result<()> {
    let text = serde_json::to_string(record).map_err(|e| LibraryError::Storage(Box::new(e)))?;
    let sql = "REPLACE INTO handed_out VALUES(?1, ?2, ?3)";
    changed(tx.execute(sql, params![id, revision, text]))
}

fn recipe_row((id, revision, recipe): shelf::Kept<Recipe>) -> RecipeRow {
    RecipeRow { id, revision, recipe }
}

fn rule_row((id, revision, rule): shelf::Kept<Rule>) -> RuleRow {
    RuleRow { id, revision, rule }
}

/// Maps "no rows affected" to `NotFound`.
fn changed(n: rusqlite::Result<usize>) -> Result<()> {
    match n.map_err(db)? {
        0 => Err(LibraryError::NotFound),
        _ => Ok(()),
    }
}

fn list_of(c: &Connection, sql: &str, id: &str) -> Result<Vec<String>> {
    let mut q = c.prepare_cached(sql).map_err(db)?;
    let rows = q.query_map([id], |r| r.get(0)).map_err(db)?;
    rows.collect::<rusqlite::Result<_>>().map_err(db)
}

impl LibraryFile {
    /// Opens or creates a library. New ones get the default sources.
    pub fn open(path: &Path) -> Result<Self> {
        Self::with(path, Arc::new(SystemClock), Origin::of_this_app()?)
    }

    /// Like [`LibraryFile::open`], with a custom clock and defaults.
    pub fn with(path: &Path, clock: Arc<dyn Clock>, origin: Origin) -> Result<Self> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).map_err(|e| LibraryError::Storage(Box::new(e)))?;
        }
        let c = Connection::open(path).map_err(db)?;
        c.busy_timeout(Duration::from_secs(5)).map_err(db)?;
        c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF;")
            .map_err(db)?;
        let library = Self {
            db: Mutex::new(c),
            clock,
            origin,
        };
        library.back_up(path)?;
        library.change(|tx, now| {
            let version: i64 = tx
                .query_row("PRAGMA user_version", [], |r| r.get(0))
                .map_err(db)?;
            match version {
                0 => {
                    let empty = "SELECT count(*) = 0 FROM sqlite_schema";
                    if !tx.query_row(empty, [], |r| r.get(0)).map_err(db)? {
                        return Err(LibraryError::Damaged); // not one of our databases
                    }
                    tx.execute_batch(SCHEMA).map_err(db)?;
                    let own = library.origin.own();
                    shelf::give::<Recipe>(tx, now, &own.recipes)?;
                    shelf::give::<Rule>(tx, now, &own.rules)?;
                    tx.pragma_update(None, "user_version", VERSION).map_err(db)
                }
                1..VERSION => {
                    for (made, step) in [
                        (1, SETTINGS),
                        (2, REQUESTS),
                        (3, GIVEN),
                        (4, RECIPES),
                        (5, FAVOURITES),
                        (6, RULES),
                        (7, SCRIPTS),
                        (8, HISTORY),
                        (9, SHIPPED),
                        (10, KEY_LOGS),
                    ] {
                        if version <= made {
                            tx.execute_batch(step).map_err(db)?;
                        }
                    }
                    let own = library.origin.own();
                    shelf::mark_all::<Recipe>(tx, &own.recipes)?;
                    shelf::mark_all::<Rule>(tx, &own.rules)?;
                    // Only when the table is created, so that deleted defaults stay deleted.
                    if version <= 4 {
                        shelf::give::<Recipe>(tx, now, &own.recipes)?;
                    }
                    if version <= 6 {
                        shelf::give::<Rule>(tx, now, &own.rules)?;
                    }
                    tx.pragma_update(None, "user_version", VERSION).map_err(db)
                }
                VERSION => Ok(()),
                _ => Err(LibraryError::NewerVersion),
            }
        })?;
        // Only for new libraries. Existing ones get them as updates.
        let had = "SELECT EXISTS(SELECT 1 FROM handed_out)";
        let had: bool = library.lock().query_row(had, [], |r| r.get(0)).map_err(db)?;
        if !had {
            library.hand_out()?;
        }
        Ok(library)
    }

    /// Backup before a migration.
    fn back_up(&self, path: &Path) -> Result<()> {
        let c = self.lock();
        let version: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(db)?;
        let copy = path.with_extension(format!("version-{version}.sqlite"));
        if (1..VERSION).contains(&version) && !copy.exists() {
            c.execute("VACUUM INTO ?1", [copy.to_string_lossy()])
                .map_err(db)?;
        }
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `f` in a transaction.
    fn change<T>(&self, f: impl FnOnce(&Transaction<'_>, i64) -> Result<T>) -> Result<T> {
        let mut c = self.lock();
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db)?;
        let done = f(&tx, self.clock.now())?;
        tx.commit().map_err(db)?;
        Ok(done)
    }

    /// Adds missing defaults, including deleted ones.
    fn hand_out(&self) -> Result<u32> {
        let pack = self.pack()?;
        self.change(|tx, now| {
            let mut count = 0;
            for (id, text) in &pack.sources {
                let on = !pack.off.contains(id);
                let deleted = "SELECT deleted FROM sources WHERE id = ?1";
                let deleted: Option<bool> =
                    tx.query_row(deleted, [id], |r| r.get(0)).optional().map_err(db)?;
                match deleted {
                    Some(false) => continue,
                    // Restored from the trash unchanged.
                    Some(true) => {
                        let sql = "UPDATE sources SET deleted = 0, enabled = ?2 WHERE id = ?1";
                        changed(tx.execute(sql, params![id, on]))?;
                    }
                    None => {
                        let record = match yaml::read(text) {
                            // Packs never contain scripts.
                            Ok(r) if r.kind == SourceKind::Script => continue,
                            Ok(r) => r,
                            // A newer pack may contain sources for a newer app.
                            Err(LibraryError::NewerVersion | LibraryError::Flawed(_)) => continue,
                            Err(e) => return Err(e),
                        };
                        let revision = insert(tx, id, &record, on, now)?;
                        give(tx, id, revision, &record)?;
                    }
                }
                count += 1;
            }
            Ok(count)
        })
    }

    fn set_list(&self, table: &str, id: &str, addresses: &[String]) -> Result<()> {
        // Constants only, never user input.
        let (owner, owners) = match table {
            "key_addresses" => ("credential", "credentials"),
            _ => ("source", "sources"),
        };
        self.change(|tx, _| {
            let exists = format!("SELECT 1 FROM {owners} WHERE id = ?1");
            tx.query_row(&exists, [id], |_| Ok(())).map_err(db)?;
            tx.execute(&format!("DELETE FROM {table} WHERE {owner} = ?1"), [id])
                .map_err(db)?;
            for a in addresses {
                tx.execute(&format!("INSERT OR IGNORE INTO {table} VALUES(?1, ?2)"), [id, a])
                    .map_err(db)?;
            }
            Ok(())
        })
    }
}

fn unique(e: rusqlite::Error) -> LibraryError {
    match e.sqlite_error_code() {
        Some(ErrorCode::ConstraintViolation) => LibraryError::Exists,
        _ => db(e),
    }
}

impl LibraryFile {
    fn setting<T: DeserializeOwned + Default>(&self, name: &str) -> Result<T> {
        let sql = "SELECT value FROM settings WHERE name = ?1";
        let text: Option<String> = self
            .lock()
            .query_row(sql, [name], |r| r.get(0))
            .optional()
            .map_err(db)?;
        text.map_or_else(
            || Ok(T::default()),
            |t| serde_json::from_str(&t).map_err(|_| LibraryError::Damaged),
        )
    }

    fn set_setting(&self, name: &str, value: &impl Serialize) -> Result<()> {
        let text = serde_json::to_string(value).map_err(|e| LibraryError::Storage(Box::new(e)))?;
        self.change(|tx, _| changed(tx.execute("REPLACE INTO settings VALUES(?1, ?2)", params![name, text])))
    }
}

impl Library for LibraryFile {
    fn list(&self, deleted: bool) -> Result<Vec<SourceRow>> {
        let c = self.lock();
        let mut q = c
            .prepare_cached(&format!("{SELECT} WHERE s.deleted = ?1"))
            .map_err(db)?;
        let rows = q.query_map([deleted], |r| Ok(row(r)?.0)).map_err(db)?;
        let mut rows: Vec<SourceRow> = rows.collect::<rusqlite::Result<_>>().map_err(db)?;
        rows.sort_by_cached_key(|r| (fold(&r.name), r.id.clone()));
        Ok(rows)
    }

    fn get(&self, id: &str) -> Result<SourceEntry> {
        let c = self.lock();
        let mut q = c
            .prepare_cached(&format!("{SELECT} WHERE s.id = ?1"))
            .map_err(db)?;
        let (row, record) = q.query_row([id], row).map_err(db)?;
        let local = "SELECT address FROM local_addresses WHERE source = ?1 ORDER BY address";
        Ok(SourceEntry {
            row,
            record: record.ok_or(LibraryError::Damaged)?,
            local_addresses: list_of(&c, local, id)?,
        })
    }

    fn revision(&self, id: &str, revision: i64) -> Result<SourceRecord> {
        let sql = "SELECT record FROM revisions WHERE source = ?1 AND revision = ?2";
        let text: String = self
            .lock()
            .query_row(sql, params![id, revision], |r| r.get(0))
            .map_err(db)?;
        serde_json::from_str(&text).map_err(|_| LibraryError::Damaged)
    }

    fn history(&self, id: &str) -> Result<Vec<RevisionRow>> {
        let c = self.lock();
        let mut q = c
            .prepare_cached(
                "SELECT revision, saved, coalesce(record ->> 'name', '') FROM revisions
                 WHERE source = ?1 ORDER BY revision DESC",
            )
            .map_err(db)?;
        let one = |r: &rusqlite::Row<'_>| {
            Ok(RevisionRow {
                revision: r.get(0)?,
                saved_at: r.get(1)?,
                name: r.get(2)?,
            })
        };
        let rows: Vec<RevisionRow> = q
            .query_map([id], one)
            .map_err(db)?
            .collect::<rusqlite::Result<_>>()
            .map_err(db)?;
        if rows.is_empty() {
            Err(LibraryError::NotFound)
        } else {
            Ok(rows)
        }
    }

    fn add(&self, record: &SourceRecord, enabled: bool) -> Result<String> {
        let id = new_id(&record.name);
        self.change(|tx, now| insert(tx, &id, record, enabled, now))?;
        Ok(id)
    }

    fn update(&self, id: &str, base: i64, record: &SourceRecord) -> Result<()> {
        self.change(|tx, now| {
            let sql = "SELECT s.revision, s.deleted, r.record FROM sources s
                       JOIN revisions r ON r.revision = s.revision WHERE s.id = ?1";
            let (current, deleted, text): (i64, bool, String) = tx
                .query_row(sql, [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .map_err(db)?;
            if deleted {
                return Err(LibraryError::NotAllowed);
            }
            if current != base {
                return Err(LibraryError::Changed);
            }
            // Skip identical revisions. They would only invalidate the cache and clutter the history.
            if serde_json::from_str::<SourceRecord>(&text).is_ok_and(|old| old == *record) {
                return Ok(());
            }
            save(tx, id, record, now).map(drop)
        })
    }

    fn enable(&self, id: &str, on: bool) -> Result<()> {
        let sql = "UPDATE sources SET enabled = ?2 WHERE id = ?1 AND deleted = 0";
        changed(self.lock().execute(sql, params![id, on]))
    }

    fn set_favourite(&self, id: &str, on: bool) -> Result<()> {
        let sql = "UPDATE sources SET favourite = ?2 WHERE id = ?1 AND deleted = 0";
        changed(self.lock().execute(sql, params![id, on]))
    }

    fn trash(&self, id: &str, deleted: bool) -> Result<()> {
        let sql = "UPDATE sources SET deleted = ?2, enabled = 0 WHERE id = ?1 AND deleted <> ?2";
        self.change(|tx, _| {
            // Requires a new approval.
            tx.execute("DELETE FROM allowed_scripts WHERE source = ?1", [id])
                .map_err(db)?;
            changed(tx.execute(sql, params![id, deleted]))
        })
    }

    fn purge(&self, id: &str) -> Result<()> {
        self.change(|tx, _| {
            let sql = "SELECT deleted FROM sources WHERE id = ?1";
            if !tx.query_row(sql, [id], |r| r.get::<_, bool>(0)).map_err(db)? {
                return Err(LibraryError::NotAllowed);
            }
            changed(tx.execute("DELETE FROM sources WHERE id = ?1", [id]))
        })
    }

    fn tested(&self, id: &str, revision: i64, passed: bool) -> Result<()> {
        let sql = "UPDATE sources SET tested = ?2, passed = ?3 WHERE id = ?1";
        changed(self.lock().execute(sql, params![id, revision, passed]))
    }

    fn load_defaults(&self) -> Result<u32> {
        self.hand_out()
    }

    fn pack(&self) -> Result<Pack> {
        let own = self.origin.own();
        let sql = "SELECT value FROM settings WHERE name = 'pack'";
        let kept: Option<String> = self
            .lock()
            .query_row(sql, [], |r| r.get(0))
            .optional()
            .map_err(db)?;
        // Verify again: the file may have been edited, or the key revoked.
        let kept = kept.and_then(|text| self.origin.read(&text).ok());
        Ok(kept.filter(|k| k.number > own.number).unwrap_or(own))
    }

    fn keep_pack(&self, text: &str) -> Result<()> {
        let new = self.origin.read(text)?;
        if new.number < self.pack()?.number {
            return Err(LibraryError::OldPack);
        }
        let sql = "REPLACE INTO settings VALUES('pack', ?1)";
        changed(self.lock().execute(sql, [text]))
    }

    fn pack_address(&self) -> Option<&str> {
        self.origin.address()
    }

    fn releases(&self) -> Option<&Releases> {
        self.origin.releases()
    }

    fn handed_out(&self) -> Result<Vec<HandedOut>> {
        let c = self.lock();
        let sql = "SELECT h.source, h.record, s.revision, r.record FROM handed_out h
                   LEFT JOIN sources s ON s.id = h.source AND s.deleted = 0
                   LEFT JOIN revisions r ON r.revision = s.revision";
        let mut q = c.prepare_cached(sql).map_err(db)?;
        let one = |r: &rusqlite::Row<'_>| {
            let given: Option<String> = r.get(1)?;
            let now = r.get::<_, Option<i64>>(2)?.zip(r.get::<_, Option<String>>(3)?);
            Ok((r.get(0)?, given, now))
        };
        let read = |text: String| serde_json::from_str(&text).map_err(|_| LibraryError::Damaged);
        q.query_map([], one)
            .map_err(db)?
            .map(|r| {
                let (id, given, now) = r.map_err(db)?;
                Ok(HandedOut {
                    id,
                    given: given.map(read).transpose()?,
                    now: now.map(|(n, text)| read(text).map(|r| (n, r))).transpose()?,
                })
            })
            .collect()
    }

    fn handed_out_recipes(&self) -> Result<Vec<HandedOut<Recipe>>> {
        shelf::handed_out(&self.lock())
    }

    fn handed_out_rules(&self) -> Result<Vec<HandedOut<Rule>>> {
        shelf::handed_out(&self.lock())
    }

    fn take(&self, all: &Picks) -> Result<()> {
        self.change(|tx, now| {
            shelf::take(tx, &all.recipes, now)?;
            shelf::take(tx, &all.rules, now)?;
            for t in &all.sources {
                let revision = match t.base {
                    None => insert(tx, &t.id, &t.record, t.enabled, now)?,
                    Some(base) => {
                        let sql = "SELECT revision FROM sources WHERE id = ?1 AND deleted = 0";
                        let current: i64 = tx.query_row(sql, [&t.id], |r| r.get(0)).map_err(db)?;
                        if current != base {
                            return Err(LibraryError::Changed);
                        }
                        save(tx, &t.id, &t.record, now)?
                    }
                };
                give(tx, &t.id, revision, &t.given)?;
            }
            Ok(())
        })
    }

    fn allow_local(&self, id: &str, addresses: &[String]) -> Result<()> {
        self.set_list("local_addresses", id, addresses)
    }

    fn script_mark(&self, id: &str) -> Result<Option<String>> {
        let sql = "SELECT mark FROM allowed_scripts WHERE source = ?1";
        self.lock()
            .query_row(sql, [id], |r| r.get(0))
            .optional()
            .map_err(db)
    }

    fn allow_script(&self, id: &str, mark: Option<&str>) -> Result<()> {
        self.change(|tx, now| {
            tx.query_row(
                "SELECT 1 FROM sources WHERE id = ?1 AND deleted = 0",
                [id],
                |_| Ok(()),
            )
            .map_err(db)?;
            tx.execute("DELETE FROM allowed_scripts WHERE source = ?1", [id])
                .map_err(db)?;
            if let Some(mark) = mark {
                let sql = "INSERT INTO allowed_scripts VALUES(?1, ?2, ?3)";
                tx.execute(sql, params![id, mark, now]).map_err(db)?;
            }
            Ok(())
        })
    }

    fn past_requests(&self, of: &LogOf, now: i64) -> Result<PastRequests> {
        let (requests, pauses, column, id) = match of {
            LogOf::Source(id) => ("requests", "pauses", "source", id),
            LogOf::Key(id) => ("key_requests", "key_pauses", "credential", id),
        };
        self.change(|tx, _| {
            let day = now.saturating_sub(DAY);
            let most = now.saturating_add(DAY);
            for (sql, at) in [
                (
                    format!("DELETE FROM {requests} WHERE {column} = ?1 AND at <= ?2"),
                    day,
                ),
                (
                    format!("UPDATE {requests} SET at = ?2 WHERE {column} = ?1 AND at > ?2"),
                    now,
                ),
                (
                    format!("UPDATE {pauses} SET until = ?2 WHERE {column} = ?1 AND until > ?2"),
                    most,
                ),
            ] {
                tx.execute(&sql, params![id, at]).map_err(db)?;
            }
            let times = format!("SELECT at FROM {requests} WHERE {column} = ?1 ORDER BY id");
            let mut q = tx.prepare_cached(&times).map_err(db)?;
            let times = q.query_map([id], |r| r.get(0)).map_err(db)?;
            let pause = format!("SELECT until FROM {pauses} WHERE {column} = ?1 AND until > ?2");
            Ok(PastRequests {
                times: times.collect::<rusqlite::Result<_>>().map_err(db)?,
                paused_until: tx
                    .query_row(&pause, params![id, now], |r| r.get(0))
                    .optional()
                    .map_err(db)?,
            })
        })
    }

    fn save_request(&self, source: &str, key: Option<&str>, now: i64, keep: usize) -> Result<()> {
        let keep = i64::try_from(keep).unwrap_or(i64::MAX);
        self.change(|tx, _| {
            let run = |sql: &str, id: &str, n: i64| {
                let mut q = tx.prepare_cached(sql).map_err(db)?;
                q.execute(params![id, n]).map_err(db)
            };
            run("INSERT INTO requests(source, at) VALUES(?1, ?2)", source, now)?;
            let old = "DELETE FROM requests WHERE source = ?1 AND id <=
                (SELECT id FROM requests WHERE source = ?1 ORDER BY id DESC LIMIT 1 OFFSET ?2)";
            run(old, source, keep)?;
            if let Some(key) = key {
                run(
                    "INSERT INTO key_requests(credential, at) VALUES(?1, ?2)",
                    key,
                    now,
                )?;
                let old = "DELETE FROM key_requests WHERE credential = ?1 AND at <= ?2";
                run(old, key, now.saturating_sub(DAY))?;
            }
            Ok(())
        })
    }

    fn save_pause(&self, source: &str, key: Option<&str>, until: i64) -> Result<()> {
        self.change(|tx, _| {
            let sql = "INSERT INTO pauses VALUES(?1, ?2)
                ON CONFLICT(source) DO UPDATE SET until = max(until, excluded.until)";
            changed(tx.execute(sql, params![source, until]))?;
            let sql = "INSERT INTO key_pauses VALUES(?1, ?2)
                ON CONFLICT(credential) DO UPDATE SET until = max(until, excluded.until)";
            key.map_or(Ok(()), |k| changed(tx.execute(sql, params![k, until])))
        })
    }

    fn route(&self) -> Result<Route> {
        // Fail instead of falling back to "no proxy".
        self.setting("route")
    }

    fn set_route(&self, route: &Route) -> Result<()> {
        self.set_setting("route", route)
    }

    fn online_map(&self) -> Result<OnlineMap> {
        self.setting("map")
    }

    fn set_online_map(&self, map: &OnlineMap) -> Result<()> {
        self.set_setting("map", map)
    }

    fn recipes(&self) -> Result<Vec<RecipeRow>> {
        Ok(shelf::all(&self.lock(), false)?
            .into_iter()
            .map(recipe_row)
            .collect())
    }

    fn recipe(&self, id: &str) -> Result<RecipeRow> {
        shelf::one(&self.lock(), id).map(recipe_row)
    }

    fn add_recipe(&self, recipe: &Recipe) -> Result<RecipeRow> {
        self.change(|tx, now| shelf::add(tx, recipe, now)).map(recipe_row)
    }

    fn update_recipe(&self, id: &str, base: i64, recipe: &Recipe) -> Result<RecipeRow> {
        self.change(|tx, now| shelf::update(tx, id, base, recipe, now))
            .map(recipe_row)
    }

    fn load_default_recipes(&self) -> Result<u32> {
        let pack = self.pack()?;
        self.change(|tx, now| shelf::give::<Recipe>(tx, now, &pack.recipes))
    }

    fn delete_recipe(&self, id: &str, deleted: bool) -> Result<()> {
        shelf::delete::<Recipe>(&self.lock(), id, deleted)
    }

    fn deleted_recipes(&self) -> Result<Vec<RecipeRow>> {
        Ok(shelf::all(&self.lock(), true)?
            .into_iter()
            .map(recipe_row)
            .collect())
    }

    fn purge_recipe(&self, id: &str) -> Result<()> {
        self.change(|tx, _| shelf::purge::<Recipe>(tx, id))
    }

    fn recipe_history(&self, id: &str) -> Result<Vec<RecipeVersion>> {
        let all = shelf::history(&self.lock(), id)?.into_iter();
        Ok(all
            .map(|(revision, saved_at, recipe)| RecipeVersion {
                revision,
                saved_at,
                recipe,
            })
            .collect())
    }

    fn write_recipe(&self, recipe: &Recipe) -> Result<String> {
        yaml::write(recipe)
    }

    fn read_recipe(&self, text: &str) -> Result<Recipe> {
        yaml::read_any(text)
    }

    fn rules(&self) -> Result<Vec<RuleRow>> {
        Ok(shelf::all(&self.lock(), false)?
            .into_iter()
            .map(rule_row)
            .collect())
    }

    fn add_rule(&self, rule: &Rule) -> Result<RuleRow> {
        self.change(|tx, now| shelf::add(tx, rule, now)).map(rule_row)
    }

    fn update_rule(&self, id: &str, base: i64, rule: &Rule) -> Result<RuleRow> {
        self.change(|tx, now| shelf::update(tx, id, base, rule, now))
            .map(rule_row)
    }

    fn load_default_rules(&self) -> Result<u32> {
        let pack = self.pack()?;
        self.change(|tx, now| shelf::give::<Rule>(tx, now, &pack.rules))
    }

    fn delete_rule(&self, id: &str, deleted: bool) -> Result<()> {
        shelf::delete::<Rule>(&self.lock(), id, deleted)
    }

    fn deleted_rules(&self) -> Result<Vec<RuleRow>> {
        Ok(shelf::all(&self.lock(), true)?
            .into_iter()
            .map(rule_row)
            .collect())
    }

    fn purge_rule(&self, id: &str) -> Result<()> {
        self.change(|tx, _| shelf::purge::<Rule>(tx, id))
    }

    fn rule_history(&self, id: &str) -> Result<Vec<RuleVersion>> {
        let all = shelf::history(&self.lock(), id)?.into_iter();
        Ok(all
            .map(|(revision, saved_at, rule)| RuleVersion {
                revision,
                saved_at,
                rule,
            })
            .collect())
    }

    fn write_rule(&self, rule: &Rule) -> Result<String> {
        yaml::write(rule)
    }

    fn read_rule(&self, text: &str) -> Result<Rule> {
        yaml::read_any(text)
    }

    fn write_yaml(&self, record: &SourceRecord) -> Result<String> {
        yaml::write(record)
    }

    fn read_yaml(&self, text: &str) -> Result<SourceRecord> {
        yaml::read(text)
    }

    fn credentials(&self) -> Result<Vec<Credential>> {
        let c = self.lock();
        let mut q = c
            .prepare_cached("SELECT id, name, together FROM credentials")
            .map_err(db)?;
        let rows = q
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(db)?;
        let mut rows: Vec<(String, String, bool)> = rows.collect::<rusqlite::Result<_>>().map_err(db)?;
        rows.sort_by_cached_key(|(_, name, _)| fold(name));
        let hosts = "SELECT address FROM key_addresses WHERE credential = ?1 ORDER BY address";
        rows.into_iter()
            .map(|(id, name, together)| {
                Ok(Credential {
                    hosts: list_of(&c, hosts, &id)?,
                    id,
                    name,
                    together,
                })
            })
            .collect()
    }

    fn add_credential(&self, name: &str, hosts: &[String]) -> Result<String> {
        let id = random();
        self.change(|tx, _| {
            tx.execute("INSERT INTO credentials(id, name) VALUES(?1, ?2)", [&id, name])
                .map_err(unique)?;
            for h in hosts {
                tx.execute("INSERT OR IGNORE INTO key_addresses VALUES(?1, ?2)", [&id, h])
                    .map_err(db)?;
            }
            Ok(())
        })?;
        Ok(id)
    }

    fn update_credential(
        &self,
        id: &str,
        name: Option<&str>,
        hosts: Option<&[String]>,
        together: Option<bool>,
    ) -> Result<()> {
        if let Some(name) = name {
            self.change(|tx, now| {
                let old = "SELECT name FROM credentials WHERE id = ?1";
                let old: String = tx.query_row(old, [id], |r| r.get(0)).map_err(db)?;
                if old == name {
                    return Ok(());
                }
                tx.execute("UPDATE credentials SET name = ?2 WHERE id = ?1", [id, name])
                    .map_err(unique)?;
                // Update the references in the sources.
                let using: Vec<(String, String)> = {
                    let sql =
                        "SELECT s.id, r.record FROM sources s JOIN revisions r ON r.revision = s.revision
                               WHERE r.record ->> '$.auth.credential' = ?1";
                    let mut q = tx.prepare(sql).map_err(db)?;
                    let rows = q.query_map([&old], |r| Ok((r.get(0)?, r.get(1)?))).map_err(db)?;
                    rows.collect::<rusqlite::Result<_>>().map_err(db)?
                };
                for (source, text) in using {
                    let mut record: SourceRecord =
                        serde_json::from_str(&text).map_err(|_| LibraryError::Damaged)?;
                    if let Some(auth) = &mut record.auth {
                        name.clone_into(&mut auth.credential);
                    }
                    save(tx, &source, &record, now)?;
                }
                Ok(())
            })?;
        }
        let sql = "UPDATE credentials SET together = coalesce(?2, together) WHERE id = ?1";
        changed(self.lock().execute(sql, params![id, together]))?;
        hosts.map_or(Ok(()), |h| self.set_list("key_addresses", id, h))
    }

    fn delete_credential(&self, id: &str) -> Result<()> {
        changed(self.lock().execute("DELETE FROM credentials WHERE id = ?1", [id]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_library_of_version_1_keeps_its_sources_and_gets_a_copy() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("library.sqlite");
        let library = LibraryFile::open(&path).unwrap();
        let sources = library.list(false).unwrap().len();
        let old = "DROP TABLE key_requests; DROP TABLE key_pauses; ALTER TABLE credentials DROP COLUMN together; ALTER TABLE handed_out DROP COLUMN record; DROP TABLE settings; DROP TABLE requests; DROP TABLE pauses; DROP TABLE recipes_given; DROP TABLE rules_given; DROP TABLE recipes_history; DROP TABLE rules_history; DROP TABLE recipes; DROP TABLE rules; DROP TABLE allowed_scripts; ALTER TABLE sources DROP COLUMN favourite; PRAGMA user_version = 1;";
        library.lock().execute_batch(old).unwrap();
        drop(library);

        let library = LibraryFile::open(&path).unwrap();
        assert_eq!(library.list(false).unwrap().len(), sources);
        let had = library.handed_out().unwrap();
        assert!(
            had.iter()
                .all(|h| h.given.as_ref() == h.now.as_ref().map(|n| &n.1))
        );
        assert_eq!(library.route().unwrap(), Route::default());
        assert!(library.list(false).unwrap().iter().all(|s| !s.favourite));
        assert_eq!(library.recipes().unwrap().len(), DEFAULT_RECIPES.len());
        assert_eq!(library.rules().unwrap().len(), DEFAULT_RULES.len());
        let route = Route {
            proxy: Some("http://127.0.0.1:9".to_owned()),
            dns_over_https: None,
        };
        library.set_route(&route).unwrap();
        assert!(!library.online_map().unwrap().on, "nobody is asked for pictures");
        drop(library);
        let copy = Connection::open(folder.path().join("library.version-1.sqlite")).unwrap();
        let version: i64 = copy.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(version, 1);

        let library = LibraryFile::open(&path).unwrap();
        assert_eq!(library.route().unwrap(), route, "it counts after a restart");
        let damage = "UPDATE settings SET value = '{\"proxi\":1}'";
        library.lock().execute_batch(damage).unwrap();
        assert!(library.route().is_err(), "it never turns into no proxy");
    }

    #[test]
    fn recipes_are_changed_deleted_and_brought_back() {
        let folder = tempfile::tempdir().unwrap();
        let library = LibraryFile::open(&folder.path().join("library.sqlite")).unwrap();
        let first = library.recipes().unwrap().remove(0);
        assert!(first.recipe.check().is_empty());
        let named = |name: &str| Recipe {
            name: name.to_owned(),
            ..first.recipe.clone()
        };
        let own = library.add_recipe(&named("Мій рецепт")).unwrap();
        let next = library
            .update_recipe(&own.id, own.revision, &named("Mine"))
            .unwrap();
        assert_eq!(next.recipe.name, "Mine");
        let late = library.update_recipe(&own.id, own.revision, &named("Late"));
        assert!(matches!(late, Err(LibraryError::Changed)));

        library
            .update_recipe(&first.id, first.revision, &named("Edited"))
            .unwrap();
        for id in [&own.id, &first.id] {
            library.delete_recipe(id, true).unwrap();
            assert!(matches!(library.recipe(id), Err(LibraryError::NotFound)));
            assert!(library.delete_recipe(id, true).is_err());
        }
        library.delete_recipe(&own.id, false).unwrap();
        assert_eq!(library.recipe(&own.id).unwrap(), next);
        assert_eq!(library.load_default_recipes().unwrap(), 1);
        assert_eq!(library.recipe(&first.id).unwrap().recipe.name, "Edited");
        assert_eq!(library.load_default_recipes().unwrap(), 0);
    }

    #[test]
    fn rules_are_changed_deleted_and_brought_back() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("library.sqlite");
        let library = LibraryFile::open(&path).unwrap();
        let all = library.rules().unwrap();
        assert_eq!(all.len(), DEFAULT_RULES.len());
        for r in &all {
            assert_eq!(r.rule.check(), [], "{}", r.id);
        }
        let own = library
            .add_rule(&Rule {
                name: osint_model::LocalText::One("Моє правило".to_owned()),
                ..all[0].rule.clone()
            })
            .unwrap();
        let next = library.update_rule(&own.id, own.revision, &all[1].rule).unwrap();
        assert_eq!(next.rule, all[1].rule);
        let late = library.update_rule(&own.id, own.revision, &all[0].rule);
        assert!(matches!(late, Err(LibraryError::Changed)));
        library.delete_rule(&own.id, true).unwrap();
        library.delete_rule(&own.id, false).unwrap();
        library.delete_rule(&all[0].id, true).unwrap();
        assert_eq!(library.rules().unwrap().len(), all.len());

        // Deleted recipes stay deleted after a migration.
        let recipe = library.recipes().unwrap().remove(0).id;
        library.delete_recipe(&recipe, true).unwrap();
        let old = "DROP TABLE key_requests; DROP TABLE key_pauses; ALTER TABLE credentials DROP COLUMN together; DROP TABLE recipes_given; DROP TABLE rules_given; DROP TABLE recipes_history; DROP TABLE rules_history; DROP TABLE rules; DROP TABLE allowed_scripts; PRAGMA user_version = 6;";
        library.lock().execute_batch(old).unwrap();
        drop(library);
        let library = LibraryFile::open(&path).unwrap();
        assert_eq!(library.rules().unwrap(), all);
        assert!(matches!(library.recipe(&recipe), Err(LibraryError::NotFound)));
        assert_eq!(library.load_default_rules().unwrap(), 0);
        library.delete_rule(&all[0].id, true).unwrap();
        assert_eq!(library.load_default_rules().unwrap(), 1);
    }

    #[test]
    fn recipes_and_rules_have_a_history_and_a_trash() {
        struct Fixed(std::sync::atomic::AtomicI64);
        impl Clock for Fixed {
            fn now(&self) -> i64 {
                self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            }
        }
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("library.sqlite");
        let clock = Arc::new(Fixed(1000.into()));
        let open = || LibraryFile::with(&path, clock.clone(), Origin::of_this_app().unwrap()).unwrap();
        let library = open();
        let first = library.recipes().unwrap().remove(0);
        let other = Recipe {
            name: "Other".to_owned(),
            ..first.recipe.clone()
        };
        let next = library.update_recipe(&first.id, 1, &other).unwrap();
        assert_eq!(
            library.update_recipe(&first.id, 2, &other).unwrap(),
            next,
            "nothing changed"
        );
        library.update_recipe(&first.id, 2, &first.recipe).unwrap();
        let all = library.recipe_history(&first.id).unwrap();
        assert_eq!(all.iter().map(|v| v.revision).collect::<Vec<_>>(), [3, 2, 1]);
        assert_eq!(all[0].recipe, all[2].recipe);
        assert_eq!(all[1].recipe, other);
        assert!(all.is_sorted_by(|a, b| a.saved_at > b.saved_at));

        assert!(matches!(
            library.purge_recipe(&first.id),
            Err(LibraryError::NotAllowed)
        ));
        library.delete_recipe(&first.id, true).unwrap();
        assert!(matches!(
            library.recipe_history(&first.id),
            Err(LibraryError::NotFound)
        ));
        drop(library);
        let library = open();
        assert_eq!(library.deleted_recipes().unwrap()[0].recipe, first.recipe);
        library.delete_recipe(&first.id, false).unwrap();
        assert_eq!(
            library.recipe_history(&first.id).unwrap(),
            all,
            "it comes back with its history"
        );
        library.delete_recipe(&first.id, true).unwrap();
        library.purge_recipe(&first.id).unwrap();
        assert_eq!(library.deleted_recipes().unwrap(), []);
        assert!(library.delete_recipe(&first.id, false).is_err());
        assert_eq!(library.load_default_recipes().unwrap(), 1);
        assert_eq!(
            library.recipe_history(&first.id).unwrap().len(),
            1,
            "a default starts anew"
        );

        // The same for rules, in a library from before the history.
        let rule = library.rules().unwrap().remove(0);
        let old = "DROP TABLE key_requests; DROP TABLE key_pauses; ALTER TABLE credentials DROP COLUMN together; DROP TABLE recipes_given; DROP TABLE rules_given; DROP TABLE recipes_history; DROP TABLE rules_history; PRAGMA user_version = 8;";
        library.lock().execute_batch(old).unwrap();
        drop(library);
        let library = open();
        assert!(folder.path().join("library.version-8.sqlite").exists());
        let all = library.rule_history(&rule.id).unwrap();
        assert_eq!((all.len(), all[0].saved_at, &all[0].rule), (1, None, &rule.rule));
        let mut edited = rule.rule.clone();
        edited.at_least += 1;
        library.update_rule(&rule.id, rule.revision, &edited).unwrap();
        let all = library.rule_history(&rule.id).unwrap();
        assert!(all.len() == 2 && all[0].saved_at.is_some() && all[0].rule == edited);
        library.delete_rule(&rule.id, true).unwrap();
        assert_eq!(library.deleted_rules().unwrap()[0].rule, edited);
        library.purge_rule(&rule.id).unwrap();
        assert!(library.deleted_rules().unwrap().is_empty());
    }

    #[test]
    fn a_library_of_version_9_knows_what_was_shipped() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("library.sqlite");
        let library = LibraryFile::open(&path).unwrap();
        let [edited, deleted, ..] = &library.recipes().unwrap()[..] else {
            panic!("no default recipes")
        };
        let own = Recipe {
            name: "Mine".to_owned(),
            ..edited.recipe.clone()
        };
        library.update_recipe(&edited.id, 1, &own).unwrap();
        library.delete_recipe(&deleted.id, true).unwrap();
        let added = library.add_recipe(&own).unwrap();
        let old = "DROP TABLE key_requests; DROP TABLE key_pauses; ALTER TABLE credentials DROP COLUMN together; DROP TABLE recipes_given; DROP TABLE rules_given; PRAGMA user_version = 9;";
        library.lock().execute_batch(old).unwrap();
        drop(library);
        let library = LibraryFile::open(&path).unwrap();
        assert!(folder.path().join("library.version-9.sqlite").exists());
        let all = library.handed_out_recipes().unwrap();
        let of = |id: &str| all.iter().find(|h| h.id == id);
        let h = of(&edited.id).unwrap();
        assert_eq!(
            (h.given.as_ref(), &h.now),
            (Some(&edited.recipe), &Some((2, own)))
        );
        assert_eq!(of(&deleted.id).unwrap().now, None);
        assert_eq!(of(&added.id), None, "not a default");
        let rules = library.handed_out_rules().unwrap();
        assert_eq!(rules.len(), DEFAULT_RULES.len());
        assert!(
            rules
                .iter()
                .all(|h| h.now.as_ref().map(|n| &n.1) == h.given.as_ref())
        );
    }

    #[test]
    fn recipes_and_rules_survive_yaml() {
        let folder = tempfile::tempdir().unwrap();
        let library = LibraryFile::open(&folder.path().join("library.sqlite")).unwrap();
        for r in library.recipes().unwrap() {
            let text = library.write_recipe(&r.recipe).unwrap();
            assert_eq!(library.read_recipe(&text).unwrap(), r.recipe);
            assert!(library.read_rule(&text).is_err(), "a recipe is no rule");
        }
        for r in library.rules().unwrap() {
            let text = library.write_rule(&r.rule).unwrap();
            assert_eq!(library.read_rule(&text).unwrap(), r.rule);
            assert!(library.read_recipe(&text).is_err());
        }
        for bad in [
            "",
            "name: A\ninput: [domain]\nsteps: []\nmore: 1",
            "\u{89}PNG",
            &"a".repeat(300_000),
        ] {
            assert!(matches!(library.read_recipe(bad), Err(LibraryError::Flawed(_))));
        }
    }

    #[test]
    fn default_recipes_fit_the_default_sources() {
        let folder = tempfile::tempdir().unwrap();
        let library = LibraryFile::open(&folder.path().join("library.sqlite")).unwrap();
        for r in library.recipes().unwrap() {
            assert!(r.recipe.check().is_empty(), "{}", r.id);
            for (i, step) in r.recipe.steps.iter().enumerate() {
                let types = if i == 0 { &r.recipe.input } else { &step.types };
                for id in &step.sources {
                    let source = library.get(id).unwrap().row;
                    let place = format!("{} step {} source {id}", r.id, i + 1);
                    assert!(types.iter().any(|t| source.inputs.contains(t)), "{place}");
                    assert!(source.shares.is_empty(), "{place}: no default tells others");
                    assert_eq!(source.contact, osint_model::Contact::Passive, "{place}");
                }
            }
        }
    }

    #[test]
    fn past_requests_are_kept_as_long_as_they_count() {
        const NOW: i64 = 1_800_000_000_000;
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("library.sqlite");
        let library = LibraryFile::open(&path).unwrap();
        let sources = library.list(false).unwrap();
        let (a, b) = (&*sources[0].id, &*sources[1].id);
        for at in [NOW - DAY, NOW - 2, NOW - 1, NOW + 5 * DAY] {
            library.save_request(a, None, at, 10).unwrap();
        }
        library.save_pause(a, None, NOW + 9 * DAY).unwrap();
        library.save_pause(a, None, NOW + 1).unwrap();
        drop(library);

        let library = LibraryFile::open(&path).unwrap();
        let past = library.past_requests(&LogOf::Source(a.to_owned()), NOW).unwrap();
        assert_eq!(past.times, [NOW - 2, NOW - 1, NOW], "a wrong clock is corrected");
        assert_eq!(past.paused_until, Some(NOW + DAY));
        assert_eq!(
            library.past_requests(&LogOf::Source(b.to_owned()), NOW).unwrap(),
            PastRequests::default()
        );
        // Corrected permanently, so it expires after a day.
        let past = library
            .past_requests(&LogOf::Source(a.to_owned()), NOW + DAY)
            .unwrap();
        assert_eq!(past, PastRequests::default());

        for at in NOW..NOW + 5 {
            library.save_request(a, None, at, 2).unwrap();
        }
        assert_eq!(
            library
                .past_requests(&LogOf::Source(a.to_owned()), NOW + 5)
                .unwrap()
                .times,
            [NOW + 3, NOW + 4]
        );
        assert!(library.save_request("none", None, NOW, 2).is_err());
        library.trash(a, true).unwrap();
        library.purge(a).unwrap();
        let left = "SELECT (SELECT count(*) FROM requests) + (SELECT count(*) FROM pauses)";
        assert_eq!(
            library
                .lock()
                .query_row(left, [], |r| r.get::<_, i64>(0))
                .unwrap(),
            0
        );
    }

    #[test]
    fn requests_of_a_key_survive_a_migration_and_the_source() {
        const NOW: i64 = 1_800_000_000_000;
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("library.sqlite");
        let library = LibraryFile::open(&path).unwrap();
        let rows = library.list(false).unwrap();
        // Two sources that share a key, as shipped.
        let first = rows
            .iter()
            .find(|r| {
                r.credential.is_some() && rows.iter().filter(|o| o.credential == r.credential).count() > 1
            })
            .unwrap();
        let second = rows
            .iter()
            .find(|o| o.credential == first.credential && o.id != first.id)
            .unwrap();
        let key = library
            .add_credential(first.credential.as_deref().unwrap(), &[])
            .unwrap();
        library.save_request(&first.id, None, NOW - 2, 1).unwrap();
        library.save_request(&second.id, None, NOW - 3, 1).unwrap();
        library.save_pause(&second.id, None, NOW + 9).unwrap();
        library
            .lock()
            .execute_batch("DROP TABLE key_requests; DROP TABLE key_pauses; ALTER TABLE credentials DROP COLUMN together; PRAGMA user_version = 10;")
            .unwrap();
        drop(library);

        let library = LibraryFile::open(&path).unwrap();
        let of = LogOf::Key(key.clone());
        let past = library.past_requests(&of, NOW).unwrap();
        assert_eq!(
            (past.times, past.paused_until),
            (vec![NOW - 3, NOW - 2], Some(NOW + 9))
        );
        assert!(library.credentials().unwrap()[0].together);
        library.update_credential(&key, None, None, Some(false)).unwrap();
        assert!(!library.credentials().unwrap()[0].together);
        // The log of a source is trimmed to its own limits, that of the key is not.
        for at in [NOW, NOW + 1] {
            library.save_request(&first.id, Some(&key), at, 1).unwrap();
        }
        let own = LogOf::Source(first.id.clone());
        assert_eq!(library.past_requests(&own, NOW + 1).unwrap().times, [NOW + 1]);
        library.trash(&first.id, true).unwrap();
        library.purge(&first.id).unwrap();
        let times = library.past_requests(&of, NOW + 1).unwrap().times;
        assert_eq!(
            times,
            [NOW - 3, NOW - 2, NOW, NOW + 1],
            "the service counted them too"
        );
        library.delete_credential(&key).unwrap();
        assert_eq!(library.past_requests(&of, NOW).unwrap(), PastRequests::default());
    }
}
