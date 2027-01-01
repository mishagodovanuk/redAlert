//! SQLite case files with undo and backups.

mod act;
mod case;
mod exchange;
mod files;
mod key;
mod lists;
mod read;
mod replies;
mod sound;

pub use case::SqliteCase;
pub use files::CaseFolder;
pub use lists::ListFile;
pub use replies::ReplyFile;

/// Undo and redo of untrusted steps, for fuzzing.
#[cfg(fuzzing)]
#[doc(hidden)]
pub use act::fuzz_steps;

use osint_engine::CaseError;
use osint_sqlite as _;

type Result<T> = std::result::Result<T, CaseError>;

fn db(e: rusqlite::Error) -> CaseError {
    use rusqlite::ErrorCode as C;
    match e.sqlite_error_code() {
        Some(C::NotADatabase | C::DatabaseCorrupt) => CaseError::Damaged,
        Some(C::ReadOnly) => CaseError::ReadOnly,
        _ if e == rusqlite::Error::QueryReturnedNoRows => CaseError::NotFound,
        _ => CaseError::Storage(Box::new(e)),
    }
}

fn io(e: std::io::Error) -> CaseError {
    match e.kind() {
        std::io::ErrorKind::NotFound => CaseError::NotFound,
        std::io::ErrorKind::AlreadyExists => CaseError::Exists,
        _ => CaseError::Storage(Box::new(e)),
    }
}
