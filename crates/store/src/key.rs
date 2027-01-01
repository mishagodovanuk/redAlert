//! Key derivation for protected cases (ADR 0019).
//!
//! We derive the key ourselves, because SQLite's built-in KDF is cheaper to brute force. The salt is the one
//! in the file header, so a case stays a single file.

use crate::{Result, db, io};
use argon2::{Algorithm, Argon2, Params, Version};
use osint_engine::{CaseError, Secret};
use rusqlite::Connection;
use std::{
    fmt::Write as _,
    fs::File,
    io::{ErrorKind, Read},
    path::Path,
};
use unicode_normalization::UnicodeNormalization;
use zeroize::Zeroizing;

/// Attackers can guess offline, so reject short passwords.
const SHORTEST: usize = 10;
const LONGEST: usize = 1024;

/// Argon2id parameters, second recommendation of RFC 9106. They are not stored in the file: changing them
/// locks users out of existing cases.
const MEMORY_KIB: u32 = 64 * 1024;
const ROUNDS: u32 = 3;
const LANES: u32 = 4;

type Salt = [u8; 16];

/// Key of a protected file and its backups.
pub(crate) struct Key {
    key: Zeroizing<[u8; 32]>,
    salt: Salt,
}

/// Salt from the file header, `None` if the file is not encrypted.
fn salt_of(path: &Path) -> Result<Option<Salt>> {
    let mut start = [0; 24];
    match File::open(path).and_then(|mut f| f.read_exact(&mut start)) {
        Err(e) if e.kind() == ErrorKind::UnexpectedEof => return Ok(None),
        other => other.map_err(io)?,
    }
    // Bytes 16 to 23 stay in plain text. The last four are constant: 32 reserved bytes per page, then three
    // fixed values.
    if start.starts_with(b"SQLite format 3\0") || start[20..] != [32, 64, 32, 32] {
        return Ok(None);
    }
    let mut salt = Salt::default();
    salt.copy_from_slice(&start[..16]);
    Ok(Some(salt))
}

pub(crate) fn is_protected(path: &Path) -> Result<bool> {
    salt_of(path).map(|s| s.is_some())
}

impl Key {
    pub fn new(password: &Secret) -> Result<Self> {
        let length = password.reveal().chars().count();
        if !(SHORTEST..=LONGEST).contains(&length) || password.reveal().trim().is_empty() {
            return Err(CaseError::WeakPassword);
        }
        let salt = Connection::open_in_memory()
            .and_then(|c| c.query_row("SELECT randomblob(16)", [], |r| r.get(0)))
            .map_err(db)?;
        Self::make(password, salt)
    }

    /// Derives the key for a file. Whether it is correct only shows on the first read.
    pub fn of_file(path: &Path, password: Option<&Secret>) -> Result<Option<Self>> {
        match (salt_of(path)?, password) {
            (None, None) => Ok(None),
            (Some(_), None) => Err(CaseError::NeedsPassword),
            // The protected file may have been swapped for another one.
            (None, Some(_)) => Err(CaseError::WrongPassword),
            (Some(salt), Some(p)) => Self::make(p, salt).map(Some),
        }
    }

    fn make(password: &Secret, salt: Salt) -> Result<Self> {
        let failed = |e: argon2::Error| CaseError::Storage(Box::new(e));
        // NFC, since keyboards differ in how they compose characters.
        let text: Zeroizing<String> = Zeroizing::new(password.reveal().nfc().collect());
        let params = Params::new(MEMORY_KIB, ROUNDS, LANES, Some(32)).map_err(failed)?;
        let mut key = Zeroizing::new([0; 32]);
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_into(text.as_bytes(), &salt, key.as_mut_slice())
            .map_err(failed)?;
        Ok(Self { key, salt })
    }

    /// Cheap check by salt only.
    pub fn fits(&self, path: &Path) -> Result<bool> {
        Ok(salt_of(path)? == Some(self.salt))
    }

    /// Raw key and salt in SQLite syntax.
    fn written(&self) -> Zeroizing<String> {
        let mut text = Zeroizing::new(String::with_capacity(8 + 96));
        text.push_str("raw:hex:");
        for byte in self.key.iter().chain(&self.salt) {
            let _ = write!(text, "{byte:02x}"); // infallible for String
        }
        text
    }

    /// Must run before the first read.
    pub fn unlock(&self, c: &Connection) -> Result<()> {
        c.pragma_update(None, "key", self.written().as_str())
            .map_err(db)?;
        match c
            .query_row("SELECT count(*) FROM sqlite_schema", [], |_| Ok(()))
            .map_err(db)
        {
            // Also returned if the first page is damaged.
            Err(CaseError::Damaged) => Err(CaseError::WrongPassword),
            other => other,
        }
    }
}

/// Rekeys an open database.
pub(crate) fn change(c: &Connection, new: Option<&Key>) -> Result<()> {
    let text = new.map_or_else(Zeroizing::default, Key::written);
    c.pragma_update(None, "rekey", text.as_str()).map_err(db)
}
