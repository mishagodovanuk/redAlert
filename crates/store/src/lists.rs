//! Cache database for downloaded lists. Can be deleted at any time.

use crate::{db, io};
use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use osint_engine::{
    CaseError, ListEntry, ListInfo, ListStore, Problem, SourceError, TakeEntry, names::Known,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

const MAX_ENTRY: u64 = 8 << 20;

const SCHEMA: &str = "
    PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA temp_store=MEMORY; PRAGMA foreign_keys=ON;
    CREATE TABLE IF NOT EXISTS lists(
        id INTEGER PRIMARY KEY, mark TEXT NOT NULL UNIQUE, owner TEXT NOT NULL, fetched INTEGER NOT NULL,
        dated TEXT, entries INTEGER NOT NULL
    ) STRICT;
    CREATE TABLE IF NOT EXISTS entries(
        list INTEGER NOT NULL REFERENCES lists(id) ON DELETE CASCADE, at INTEGER NOT NULL,
        known TEXT NOT NULL, body BLOB NOT NULL, PRIMARY KEY(list, at)
    ) STRICT, WITHOUT ROWID;";

#[derive(Debug)]
pub struct ListFile {
    read: Mutex<Connection>,
    write: Mutex<Connection>,
}

fn prepare(path: &Path) -> rusqlite::Result<Connection> {
    let c = Connection::open(path)?;
    c.busy_timeout(Duration::from_secs(5))?;
    c.execute_batch(SCHEMA)?;
    Ok(c)
}

fn lock(c: &Mutex<Connection>) -> MutexGuard<'_, Connection> {
    c.lock().unwrap_or_else(PoisonError::into_inner)
}

fn failed<E>(_: E) -> SourceError {
    SourceError::with(Problem::NotSaved, "list")
}

fn info(c: &Connection, mark: &str) -> rusqlite::Result<Option<(i64, ListInfo)>> {
    c.prepare_cached("SELECT id, dated, fetched, entries FROM lists WHERE mark = ?1")?
        .query_row([mark], |r| {
            Ok((
                r.get(0)?,
                ListInfo {
                    dated: r.get(1)?,
                    fetched_at: r.get(2)?,
                    entries: r.get(3)?,
                },
            ))
        })
        .optional()
}

impl ListFile {
    /// Opens or creates the database. Recreates it if it is damaged.
    pub fn open(path: &Path) -> Result<Self, CaseError> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).map_err(io)?;
        }
        let first = match prepare(path).map_err(db) {
            Err(CaseError::Damaged) => {
                fs::remove_file(path).map_err(io)?;
                prepare(path).map_err(db)?
            }
            other => other?,
        };
        Ok(Self {
            read: Mutex::new(first),
            write: Mutex::new(prepare(path).map_err(db)?),
        })
    }
}

fn pack(body: &str) -> std::io::Result<Vec<u8>> {
    let mut z = ZlibEncoder::new(Vec::new(), Compression::fast());
    z.write_all(body.as_bytes())?;
    z.finish()
}

fn unpack(packed: &[u8]) -> std::io::Result<String> {
    let mut body = String::new();
    ZlibDecoder::new(packed)
        .take(MAX_ENTRY)
        .read_to_string(&mut body)?;
    Ok(body)
}

impl ListStore for ListFile {
    fn info(&self, mark: &str) -> Result<Option<ListInfo>, SourceError> {
        Ok(info(&lock(&self.read), mark).map_err(failed)?.map(|(_, i)| i))
    }

    fn replace(
        &self,
        mark: &str,
        owner: &str,
        fetched_at: i64,
        fill: &mut dyn FnMut(&mut TakeEntry<'_>) -> Result<Option<String>, SourceError>,
    ) -> Result<ListInfo, SourceError> {
        let mut c = lock(&self.write);
        // Rolls back on drop.
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(failed)?;
        tx.execute("DELETE FROM lists WHERE mark = ?1 OR owner = ?2", [mark, owner])
            .map_err(failed)?;
        tx.execute(
            "INSERT INTO lists(mark, owner, fetched, entries) VALUES(?1, ?2, ?3, 0)",
            params![mark, owner, fetched_at],
        )
        .map_err(failed)?;
        let id = tx.last_insert_rowid();
        let mut entries: u32 = 0;
        let dated = {
            let mut add = tx
                .prepare("INSERT INTO entries VALUES(?1, ?2, ?3, ?4)")
                .map_err(failed)?;
            fill(&mut |e: ListEntry| {
                let known = serde_json::to_string(&e.known).map_err(failed)?;
                let body = pack(&e.body).map_err(failed)?;
                add.execute(params![id, entries, known, body]).map_err(failed)?;
                entries += 1;
                Ok(())
            })?
        };
        tx.execute(
            "UPDATE lists SET dated = ?2, entries = ?3 WHERE id = ?1",
            params![id, dated, entries],
        )
        .map_err(failed)?;
        tx.commit().map_err(failed)?;
        Ok(ListInfo {
            dated,
            fetched_at,
            entries,
        })
    }

    fn known(&self, mark: &str) -> Result<Option<(ListInfo, Vec<Known>)>, SourceError> {
        let mut c = lock(&self.read);
        // One transaction, so the list can't be replaced in between.
        let tx = c.transaction().map_err(failed)?;
        let Some((id, info)) = info(&tx, mark).map_err(failed)? else {
            return Ok(None);
        };
        let mut all = tx
            .prepare_cached("SELECT known FROM entries WHERE list = ?1 ORDER BY at")
            .map_err(failed)?;
        let rows = all.query_map([id], |r| r.get::<_, String>(0)).map_err(failed)?;
        let known: Result<Vec<Known>, SourceError> = rows
            .map(|r| serde_json::from_str(&r.map_err(failed)?).map_err(failed))
            .collect();
        Ok(Some((info, known?)))
    }

    fn bodies(&self, mark: &str, fetched_at: i64, at: &[usize]) -> Result<Vec<String>, SourceError> {
        let c = lock(&self.read);
        let mut one = c
            .prepare_cached(
                "SELECT body FROM entries JOIN lists ON lists.id = list
                 WHERE mark = ?1 AND fetched = ?2 AND at = ?3",
            )
            .map_err(failed)?;
        at.iter()
            .map(|n| {
                let n = i64::try_from(*n).map_err(failed)?;
                let packed: Vec<u8> = one
                    .query_row(params![mark, fetched_at, n], |r| r.get(0))
                    .map_err(failed)?;
                unpack(&packed).map_err(failed)
            })
            .collect()
    }

    fn forget(&self, owner: &str) -> Result<(), SourceError> {
        let c = lock(&self.write);
        c.execute("DELETE FROM lists WHERE owner = ?1", [owner])
            .map_err(failed)
            .map(drop)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed test should stop")]

    use super::*;
    use osint_model::NameMeans;

    fn entry(name: &str) -> ListEntry {
        ListEntry {
            known: Known {
                names: vec![(NameMeans::Name, name.to_owned())],
                ..Known::default()
            },
            body: format!("{{\"n\":\"{name}\"}}"),
        }
    }

    fn put(f: &ListFile, mark: &str, owner: &str, at: i64, names: &[&str]) -> ListInfo {
        f.replace(mark, owner, at, &mut |take| {
            names.iter().try_for_each(|n| take(entry(n)))?;
            Ok(Some("today".to_owned()))
        })
        .unwrap()
    }

    #[test]
    fn a_list_is_swapped_whole_or_not_at_all() {
        let folder = tempfile::tempdir().unwrap();
        let f = ListFile::open(&folder.path().join("x").join("lists.sqlite")).unwrap();
        assert_eq!(f.info("a").unwrap(), None);
        let first = put(&f, "a", "one", 5, &["Ada", "Bo"]);
        assert_eq!((first.entries, first.fetched_at), (2, 5));
        assert_eq!(f.bodies("a", 5, &[1]).unwrap(), ["{\"n\":\"Bo\"}"]);

        let broken = f.replace("a", "one", 6, &mut |take| {
            take(entry("Cy"))?;
            Err(Problem::BadReply.into())
        });
        assert_eq!(broken.unwrap_err().problem, Problem::BadReply);
        let (info, known) = f.known("a").unwrap().unwrap();
        assert_eq!(info, first);
        assert_eq!(known[0].names[0].1, "Ada");

        put(&f, "a", "one", 7, &["Di"]);
        assert_eq!(f.known("a").unwrap().unwrap().1.len(), 1);
        assert!(f.bodies("a", 5, &[1]).is_err(), "that state is gone");
    }

    #[test]
    fn an_owner_has_one_list() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("lists.sqlite");
        let f = ListFile::open(&path).unwrap();
        put(&f, "a", "one", 1, &["Ada"]);
        put(&f, "b", "two", 1, &["Bo"]);
        put(&f, "c", "one", 2, &["Cy"]); // changed address or rules
        let there = |m: &str| f.info(m).unwrap().is_some();
        assert_eq!((there("a"), there("b"), there("c")), (false, true, true));
        f.forget("two").unwrap();
        assert!(!there("b") && there("c"));
        let left: i64 = lock(&f.read)
            .query_row("SELECT count(*) FROM entries", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 1);
        drop(f);
        assert!(ListFile::open(&path).unwrap().info("c").unwrap().is_some());
        fs::write(
            &path,
            "this is no database, but text that is long enough to look at",
        )
        .unwrap();
        fs::remove_file(path.with_extension("sqlite-wal")).ok();
        assert!(ListFile::open(&path).unwrap().info("c").unwrap().is_none());
    }
}
