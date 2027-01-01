//! Reply cache database. Can be deleted at any time.

use crate::{db, io};
use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use osint_engine::{CacheKey, CaseError, Reply, ReplyCache};
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    sync::{Mutex, PoisonError},
    time::Duration,
};

/// Compressed size. Oldest replies are evicted first.
const MAX_TOTAL: i64 = 256 << 20;
const MAX_REPLY: u64 = 64 << 20;

const SCHEMA: &str = "
    PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA temp_store=MEMORY; PRAGMA secure_delete=ON;
    CREATE TABLE IF NOT EXISTS replies(
        key BLOB PRIMARY KEY, fetched INTEGER NOT NULL, expires INTEGER NOT NULL, body BLOB NOT NULL
    ) STRICT;
    CREATE INDEX IF NOT EXISTS replies_expires ON replies(expires);
    CREATE INDEX IF NOT EXISTS replies_size ON replies(fetched, length(body));";

#[derive(Debug)]
pub struct ReplyFile(Mutex<Connection>);

fn prepare(path: &Path) -> rusqlite::Result<Connection> {
    let c = Connection::open(path)?;
    c.busy_timeout(Duration::from_secs(2))?;
    c.execute_batch(SCHEMA)?;
    Ok(c)
}

/// Keys are hashed, so the file doesn't reveal what was looked up.
fn hash(key: &CacheKey) -> Vec<u8> {
    let mut h = Sha256::new();
    h.update(key.revision.to_le_bytes());
    for part in [&key.source, key.kind.as_str(), &key.value, &key.request] {
        // Length prefix, so that the parts can't run into each other.
        h.update((part.len() as u64).to_le_bytes());
        h.update(part);
    }
    h.finalize().to_vec()
}

impl ReplyFile {
    /// Opens or creates the database. Recreates it if it is damaged.
    pub fn open(path: &Path) -> Result<Self, CaseError> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).map_err(io)?;
        }
        let c = match prepare(path).map_err(db) {
            Err(CaseError::Damaged) => {
                fs::remove_file(path).map_err(io)?;
                prepare(path).map_err(db)?
            }
            other => other?,
        };
        Ok(Self(Mutex::new(c)))
    }

    fn read(&self, key: &CacheKey, now: i64) -> rusqlite::Result<Option<(i64, Vec<u8>)>> {
        let c = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // "fetched <= now": after the clock is set back, replies would be valid for too long.
        c.prepare_cached(
            "SELECT fetched, body FROM replies WHERE key = ?1 AND expires > ?2 AND fetched <= ?2",
        )?
        .query_row(params![hash(key), now], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
    }

    fn write(&self, key: &CacheKey, reply: &Reply, packed: &[u8], expires: i64) -> rusqlite::Result<()> {
        let mut c = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM replies WHERE expires <= ?1", [reply.fetched_at])?;
        tx.execute(
            "REPLACE INTO replies VALUES(?1, ?2, ?3, ?4)",
            params![hash(key), reply.fetched_at, expires, packed],
        )?;
        tx.execute(
            "DELETE FROM replies WHERE key IN (SELECT key FROM (
                SELECT key, sum(length(body)) OVER (ORDER BY fetched DESC, key) AS total FROM replies)
             WHERE total > ?1)",
            [MAX_TOTAL],
        )?;
        tx.commit()
    }
}

impl ReplyCache for ReplyFile {
    fn get(&self, key: &CacheKey, now: i64) -> Option<Reply> {
        let (fetched_at, packed) = self.read(key, now).ok()??;
        let mut body = Vec::new();
        ZlibDecoder::new(packed.as_slice())
            .take(MAX_REPLY)
            .read_to_end(&mut body)
            .ok()?;
        Some(Reply {
            body: body.into(),
            fetched_at,
        })
    }

    fn put(&self, key: &CacheKey, reply: &Reply, keep: Duration) {
        if reply.body.len() as u64 >= MAX_REPLY {
            return;
        }
        let keep = i64::try_from(keep.as_millis()).unwrap_or(i64::MAX);
        let mut z = ZlibEncoder::new(Vec::new(), Compression::fast());
        if let Ok(packed) = z.write_all(&reply.body).and_then(|()| z.finish()) {
            // Losing a cache entry is harmless.
            let _ = self.write(key, reply, &packed, reply.fetched_at.saturating_add(keep));
        }
    }

    fn clear(&self) -> Result<(), CaseError> {
        let c = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // `secure_delete` overwrites the pages, but they are still in the WAL until the checkpoint.
        c.execute("DELETE FROM replies", []).map_err(db)?;
        c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get::<_, i64>(0))
            .map_err(db)
            .map(drop)
    }
}
