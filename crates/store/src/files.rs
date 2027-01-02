//! Case folder: `<name>.osint-case` files with their backups.

use crate::{
    Result, SqliteCase, db, exchange, io,
    key::{self, Key},
    sound,
};
use osint_engine::{
    BackupRow, Case, CaseData, CaseError, CaseFiles, CaseSummary, Clock, Secret, SystemClock,
};
use osint_model::tidy;
use rusqlite::Connection;
use std::{
    fs::{self, File, TryLockError},
    path::{Path, PathBuf},
    sync::Arc,
};

const EXTENSION: &str = "osint-case";
const BACKUPS_KEPT: usize = 5;
/// Suffix of unfinished files in the backup folder, removed when the case is opened.
const UNFINISHED: &str = "unfinished";
/// Folders of the lock files.
const WRITER: &str = ".locks";
const READERS: &str = ".readers";

pub struct CaseFolder {
    folder: PathBuf,
    clock: Arc<dyn Clock>,
}

impl std::fmt::Debug for CaseFolder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CaseFolder").finish_non_exhaustive()
    }
}

/// Accepts names that are valid on Windows, Linux and macOS and can't leave the folder.
fn checked(name: &str) -> Result<String> {
    let tidied = tidy(name);
    let first = tidied
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_lowercase();
    let device = matches!(
        first.as_str(),
        "con" | "prn" | "aux" | "nul" | "conin$" | "conout$"
    ) || first
        .strip_prefix("com")
        .or_else(|| first.strip_prefix("lpt"))
        .is_some_and(|n| {
            matches!(
                n,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "\u{b9}" | "\u{b2}" | "\u{b3}"
            )
        });
    let ok = tidied == name
        && !name.is_empty()
        && name.len() <= 160
        && !name.starts_with('.')
        && !name.ends_with('.')
        && !name.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*'])
        && !device;
    if ok { Ok(tidied) } else { Err(CaseError::BadName) }
}

/// UTC timestamp, sortable as a file name.
fn stamp(ms: i64) -> String {
    let t = time::OffsetDateTime::from_unix_timestamp(ms.div_euclid(1000))
        .unwrap_or(time::OffsetDateTime::UNIX_EPOCH);
    let (h, m, s) = t.to_hms();
    format!(
        "{:04}-{:02}-{:02} {h:02}-{m:02}-{s:02}",
        t.year(),
        u8::from(t.month()),
        t.day()
    )
}

/// Succeeds if the file doesn't exist.
fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(in_use(e)),
        _ => Ok(()),
    }
}

/// Windows can't replace or delete a file that is open elsewhere.
fn in_use(e: std::io::Error) -> CaseError {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ResourceBusy => CaseError::ReadOnly,
        _ => io(e),
    }
}

/// Checks for other programs that use the file, such as a backup tool. Unix has no such check.
#[cfg(windows)]
fn is_free(path: &Path) -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    const DELETE: u32 = 0x0001_0000;
    const SHARE_ALL: u32 = 7;
    File::options()
        .access_mode(DELETE)
        .share_mode(SHARE_ALL)
        .open(path)
        .map(drop)
        .map_err(|e| match e.raw_os_error() {
            Some(32) => CaseError::ReadOnly, // ERROR_SHARING_VIOLATION
            _ => in_use(e),
        })
}
#[cfg(not(windows))]
#[expect(clippy::unnecessary_wraps, reason = "the same as on Windows")]
const fn is_free(_: &Path) -> Result<()> {
    Ok(())
}

/// Whether the lock was free.
fn taken(lock: std::result::Result<(), TryLockError>) -> Result<bool> {
    match lock {
        Ok(()) => Ok(true),
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(e)) => Err(io(e)),
    }
}

/// SQLite's `-wal` and `-shm` files.
fn beside(path: &Path, what: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(what);
    name.into()
}

/// Copies a database with a different key (or none) and verifies the copy.
fn rewrite(from: &Path, old: Option<&Key>, to: &Path, new: Option<&Key>) -> Result<()> {
    remove(to)?;
    let target = to.to_str().ok_or(CaseError::BadName)?;
    sound::reader(from, old)?
        .execute("VACUUM INTO ?1", [target])
        .map_err(db)?;
    let c = sound::lone_writer(to, old)?;
    key::change(&c, new)?;
    drop(c);
    if key::is_protected(to)? != new.is_some() {
        return Err(CaseError::Damaged);
    }
    sound::inspect(&sound::reader(to, new)?)?;
    let file = File::options().write(true).open(to).map_err(io)?;
    file.sync_all().map_err(io)
}

impl CaseFolder {
    /// The folder is created with the first case.
    #[must_use]
    pub fn new(folder: PathBuf) -> Self {
        Self::with_clock(folder, Arc::new(SystemClock))
    }

    #[must_use]
    pub fn with_clock(folder: PathBuf, clock: Arc<dyn Clock>) -> Self {
        Self { folder, clock }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.join(format!("{name}.{EXTENSION}"))
    }

    fn backup_folder(&self, name: &str) -> PathBuf {
        self.folder.join("Backups").join(name)
    }

    fn lock_file(&self, kind: &str, name: &str) -> Result<File> {
        let folder = self.folder.join(kind);
        fs::create_dir_all(&folder).map_err(io)?;
        File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(folder.join(name))
            .map_err(io)
    }

    /// Write lock, `None` if another process holds it.
    fn lock(&self, name: &str) -> Result<Option<File>> {
        let file = self.lock_file(WRITER, name)?;
        Ok(taken(file.try_lock())?.then_some(file))
    }

    /// Shared lock of a window that only reads.
    fn lock_reading(&self, name: &str) -> Result<File> {
        let file = self.lock_file(READERS, name)?;
        if taken(file.try_lock_shared())? {
            Ok(file)
        } else {
            Err(CaseError::ReadOnly)
        }
    }

    /// Keeps readers out while the file is replaced or deleted. Replacing a database in use can damage it, and
    /// only Windows prevents that by itself.
    fn lock_out_readers(&self, name: &str) -> Result<File> {
        let file = self.lock_file(READERS, name)?;
        if taken(file.try_lock())? {
            Ok(file)
        } else {
            Err(CaseError::ReadOnly)
        }
    }

    /// Backs up before migrations, and once a day if the case has changed. Backups use the same password.
    fn back_up_if_due(&self, name: &str, c: &Connection, upgrade: bool) -> Result<()> {
        let now = stamp(self.clock.now());
        let newest = self.backups(name)?.into_iter().next();
        let changed: i64 = c
            .query_row(
                "SELECT ifnull(max(value), 0) FROM meta WHERE key = 'changed'",
                [],
                |r| r.get(0),
            )
            .map_err(db)?;
        // "<=": the change may have happened within the second of the backup.
        let due = newest
            .as_ref()
            .is_none_or(|b| b.name.get(..10) != now.get(..10) && b.name <= stamp(changed));
        if !upgrade && (changed == 0 || !due) {
            return Ok(());
        }
        let folder = self.backup_folder(name);
        fs::create_dir_all(&folder).map_err(io)?;
        let (part, done) = (folder.join(UNFINISHED), folder.join(format!("{now}.{EXTENSION}")));
        remove(&part)?;
        c.execute("VACUUM INTO ?1", [part.to_str().ok_or(CaseError::BadName)?])
            .map_err(db)?;
        fs::rename(&part, &done).map_err(io)?;
        for old in self.backups(name)?.into_iter().skip(BACKUPS_KEPT) {
            remove(&self.backup(name, &old.name))?;
        }
        Ok(())
    }

    fn backup(&self, name: &str, backup: &str) -> PathBuf {
        self.backup_folder(name).join(format!("{backup}.{EXTENSION}"))
    }

    /// Removes leftovers of interrupted operations. They might be unencrypted copies.
    fn sweep(&self, name: &str) -> Result<()> {
        let entries = match fs::read_dir(self.backup_folder(name)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            other => other.map_err(io)?,
        };
        for entry in entries {
            let entry = entry.map_err(io)?;
            if entry.file_name().to_string_lossy().starts_with(UNFINISHED) {
                remove(&entry.path())?;
            }
        }
        Ok(())
    }

    /// Encrypts backups left unprotected by an interrupted password change. Failures show up as unprotected
    /// in the list.
    fn protect_leftovers(&self, name: &str, key: &Key) -> Result<()> {
        for old in self.backups(name)?.iter().filter(|b| !b.protected) {
            let (from, part) = (
                self.backup(name, &old.name),
                self.backup_folder(name).join(UNFINISHED),
            );
            if rewrite(&from, None, &part, Some(key)).is_ok() {
                let _ = fs::rename(&part, &from);
            }
        }
        self.sweep(name)
    }

    fn open_checked(&self, name: String, key: Option<&Key>) -> Result<Arc<dyn Case>> {
        let path = self.path(&name);
        if !path.is_file() {
            return Err(CaseError::NotFound);
        }
        let lock = self.lock(&name)?;
        let writes = lock.is_some();
        let lock = match lock {
            Some(lock) => lock,
            None => self.lock_reading(&name)?,
        };
        let c = sound::reader(&path, key)?;
        let old = sound::inspect(&c)?;
        if writes {
            self.sweep(&name)?;
            if let Some(key) = key {
                self.protect_leftovers(&name, key)?;
            }
            self.back_up_if_due(&name, &c, old)?;
        } else if old {
            // Another process is about to migrate it.
            return Err(CaseError::ReadOnly);
        }
        drop(c);
        if old {
            sound::upgrade(&mut sound::writer(&path, key)?)?;
        }
        Ok(Arc::new(SqliteCase::open(
            name,
            &path,
            key,
            Arc::clone(&self.clock),
            writes,
            lock,
        )?))
    }

    fn make(
        &self,
        name: &str,
        password: Option<&Secret>,
        fill: impl FnOnce(&mut Connection) -> Result<()>,
    ) -> Result<Arc<dyn Case>> {
        let name = checked(name)?;
        let key = password.map(Key::new).transpose()?;
        fs::create_dir_all(&self.folder).map_err(io)?;
        let path = self.path(&name);
        // `create_new`, so an existing case is never overwritten.
        File::create_new(&path).map_err(io)?;
        let made = sound::writer(&path, key.as_ref()).and_then(|mut c| {
            sound::upgrade(&mut c)?;
            fill(&mut c)
        });
        if let Err(e) = made {
            let _ = fs::remove_file(&path); // only the file created above
            return Err(e);
        }
        self.open_checked(name, key.as_ref())
    }
}

/// Case files with their modification time.
fn list(folder: &Path) -> Result<Vec<CaseSummary>> {
    let entries = match fs::read_dir(folder) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        other => other.map_err(io)?,
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.map_err(io)?;
        let path = entry.path();
        if path.extension().is_none_or(|e| e != EXTENSION) || !path.is_file() {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let modified = entry.metadata().and_then(|m| m.modified()).map_err(io)?;
        let ms = modified
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        found.push(CaseSummary {
            name: name.to_owned(),
            modified: i64::try_from(ms).unwrap_or(0),
            // The error is reported when it is opened.
            protected: key::is_protected(&path).unwrap_or(false),
        });
    }
    Ok(found)
}

impl CaseFiles for CaseFolder {
    fn list(&self) -> Result<Vec<CaseSummary>> {
        let mut cases = list(&self.folder)?;
        cases.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.cmp(&b.name)));
        Ok(cases)
    }

    fn create(&self, name: &str, password: Option<&Secret>) -> Result<Arc<dyn Case>> {
        self.make(name, password, |_| Ok(()))
    }

    fn import(&self, name: &str, password: Option<&Secret>, data: &CaseData) -> Result<Arc<dyn Case>> {
        self.make(name, password, |c| exchange::fill(c, data))
    }

    fn open(&self, name: &str, password: Option<&Secret>) -> Result<Arc<dyn Case>> {
        let name = checked(name)?;
        let key = Key::of_file(&self.path(&name), password)?;
        self.open_checked(name, key.as_ref())
    }

    fn check(&self, name: &str, password: Option<&Secret>) -> Result<()> {
        let path = self.path(&checked(name)?);
        sound::reader(&path, Key::of_file(&path, password)?.as_ref()).map(drop)
    }

    fn protect(&self, name: &str, old: Option<&Secret>, new: Option<&Secret>) -> Result<()> {
        let name = checked(name)?;
        let path = self.path(&name);
        let new = new.map(Key::new).transpose()?;
        let old_key = Key::of_file(&path, old)?;
        let _lock = self.lock(&name)?.ok_or(CaseError::ReadOnly)?;
        // Checkpoints the WAL. Files that remain belong to another process.
        drop(sound::writer(&path, old_key.as_ref())?);
        let wal = beside(&path, "-wal");
        if fs::metadata(&wal).is_ok_and(|m| m.len() > 0) {
            return Err(CaseError::ReadOnly);
        }
        let _alone = self.lock_out_readers(&name)?;
        is_free(&path)?;
        // Stale WAL files must not be applied to the new database. An empty one may remain after closing.
        remove(&wal)?;
        remove(&beside(&path, "-shm"))?;
        let folder = self.backup_folder(&name);
        fs::create_dir_all(&folder).map_err(io)?;
        self.sweep(&name)?;

        // Write all new files first, then rename. A failure before the renames changes nothing.
        let part = |n: usize| folder.join(format!("{UNFINISHED} {n}"));
        let ready = || -> Result<Vec<(PathBuf, PathBuf)>> {
            rewrite(&path, old_key.as_ref(), &part(0), new.as_ref())?;
            let mut ready = vec![(part(0), path.clone())];
            for (n, b) in self.backups(&name)?.into_iter().enumerate() {
                let from = self.backup(&name, &b.name);
                let made = match &old_key {
                    _ if !b.protected => rewrite(&from, None, &part(n + 1), new.as_ref()),
                    Some(key) if key.fits(&from)? => rewrite(&from, Some(key), &part(n + 1), new.as_ref()),
                    _ => continue, // has its own password, leave it
                };
                match made {
                    Ok(()) => ready.push((part(n + 1), from)),
                    // Unusable as a backup, but its content could still be read.
                    Err(CaseError::Damaged) if !b.protected && new.is_some() => remove(&from)?,
                    Err(CaseError::Damaged | CaseError::WrongPassword) => {}
                    Err(e) => return Err(e),
                }
            }
            Ok(ready)
        };
        let moved = ready().and_then(|ready| {
            let mut ready = ready.into_iter();
            if let Some((from, to)) = ready.next() {
                fs::rename(from, to).map_err(in_use)?;
            }
            // The case already has the new key. Backups that failed are retried on the next open.
            for (from, to) in ready {
                let _ = fs::rename(from, to);
            }
            Ok(())
        });
        // Leftovers are removed on the next open. Report which password is valid.
        let _ = self.sweep(&name);
        moved
    }

    fn backups(&self, name: &str) -> Result<Vec<BackupRow>> {
        let mut all: Vec<BackupRow> = list(&self.backup_folder(&checked(name)?))?
            .into_iter()
            .map(|c| BackupRow {
                name: c.name,
                protected: c.protected,
            })
            .collect();
        all.sort_unstable_by(|a, b| b.name.cmp(&a.name));
        Ok(all)
    }

    fn restore(&self, name: &str, backup: &str) -> Result<String> {
        // Only names from our own listing, so no path traversal.
        if !self.backups(name)?.iter().any(|b| b.name == backup) {
            return Err(CaseError::NotFound);
        }
        let new = checked(&format!("{name} {backup}"))?;
        let from = self.backup(name, backup);
        // Encrypted backups are verified when they are opened.
        if !key::is_protected(&from)? {
            sound::inspect(&sound::reader(&from, None)?)?;
        }
        let mut source = File::open(&from).map_err(io)?;
        let mut target = File::create_new(self.path(&new)).map_err(io)?;
        std::io::copy(&mut source, &mut target).map_err(io)?;
        target.sync_all().map_err(io)?;
        Ok(new)
    }

    fn delete(&self, name: &str) -> Result<()> {
        let name = checked(name)?;
        let path = self.path(&name);
        if !path.is_file() {
            return Err(CaseError::NotFound);
        }
        let lock = self.lock(&name)?.ok_or(CaseError::ReadOnly)?;
        let alone = self.lock_out_readers(&name)?;
        is_free(&path)?;
        // Delete the case last, so a failed attempt can be repeated.
        self.sweep(&name)?;
        for b in self.backups(&name)? {
            remove(&self.backup(&name, &b.name))?;
        }
        // Keeps the folder if it contains other files.
        let _ = fs::remove_dir(self.backup_folder(&name));
        for what in ["-wal", "-shm", "-journal"] {
            remove(&beside(&path, what))?;
        }
        remove(&path)?;
        drop((lock, alone));
        for kind in [WRITER, READERS] {
            let _ = fs::remove_file(self.folder.join(kind).join(&name));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_case_is_backed_up_and_upgraded() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Old.osint-case");
        File::create_new(&path).unwrap();
        sound::first_version(&mut sound::writer(&path, None).unwrap()).unwrap();

        let files = CaseFolder::new(folder.path().to_owned());
        assert!(
            files
                .open("Old", None)
                .unwrap()
                .runs(None, 10, None)
                .unwrap()
                .is_empty()
        );
        assert_eq!(files.backups("Old").unwrap().len(), 1);
        assert!(
            !sound::inspect(&sound::reader(&path, None).unwrap()).unwrap(),
            "it is current now"
        );
    }

    #[test]
    fn an_older_case_learns_which_lookups_were_whole() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Old.osint-case");
        File::create_new(&path).unwrap();
        let mut old = sound::writer(&path, None).unwrap();
        sound::version_before(&mut old, 7).unwrap();
        old.execute_batch(
            "INSERT INTO entities(id, type, value, display) VALUES(1, 'domain', 'example.com', 'example.com');
            INSERT INTO claims(entity, maker, confidence, fetched) VALUES(1, 'user', 3, 5);
            INSERT INTO runs(source, source_name, revision, input, started, finished, outcome, page) VALUES
                ('asked', 'A', 1, 1, 5, 6, 'found', NULL),
                ('picked', 'P', 1, 1, 7, 7, 'found', NULL),
                ('read', 'R', 1, 1, 8, 8, 'found', 'https://a.example/');",
        )
        .unwrap();
        drop(old);
        let case = CaseFolder::new(folder.path().to_owned())
            .open("Old", None)
            .unwrap();
        let whole = |r: osint_model::RunRow| r.whole.then_some(r.source);
        let runs = case.runs(None, 10, None).unwrap();
        assert_eq!(runs.into_iter().filter_map(whole).collect::<Vec<_>>(), ["asked"]);
    }

    /// Undo steps contain whole rows, which had fewer columns before version 3.
    #[test]
    fn a_step_of_an_older_case_can_still_be_taken() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Old.osint-case");
        File::create_new(&path).unwrap();
        let mut old = sound::writer(&path, None).unwrap();
        sound::first_version(&mut old).unwrap();
        old.execute_batch(
            r#"INSERT INTO entities(id, type, value, display) VALUES(1, 'domain', 'example.com', 'example.com');
            INSERT INTO claims(entity, maker, confidence, fetched) VALUES(1, 'user', 3, 5);
            INSERT INTO changes(kind, at, undone, steps) VALUES('add', 6, 1,
                '[{"do":"insert","table":"claims","id":9,"row":[1,null,"registrar","One","user",null,2,null,null,6,null]}]');"#,
        )
        .unwrap();
        drop(old);
        let case = CaseFolder::new(folder.path().to_owned())
            .open("Old", None)
            .unwrap();
        case.redo().unwrap();
        let claims = case.entity(osint_model::EntityId(1)).unwrap().claims;
        let said: Vec<_> = claims.iter().map(|c| (c.value.as_deref(), c.verdict)).collect();
        assert_eq!(said, [(None, false), (Some("One"), false)]);
    }

    #[test]
    fn lookups_of_an_older_case_name_no_number() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Old.osint-case");
        File::create_new(&path).unwrap();
        let mut old = sound::writer(&path, None).unwrap();
        sound::version_before(&mut old, 9).unwrap();
        old.execute_batch(
            "INSERT INTO entities(id, type, value, display) VALUES(1, 'domain', 'example.com', 'example.com');
            INSERT INTO runs(source, source_name, revision, input, started, whole) VALUES('s', 'S', 1, 1, 5, 1);",
        )
        .unwrap();
        drop(old);
        let case = CaseFolder::new(folder.path().to_owned())
            .open("Old", None)
            .unwrap();
        let runs = case.runs(None, 9, None).unwrap();
        assert_eq!((runs.len(), runs[0].asked_with.as_ref()), (1, None));
    }

    #[test]
    fn dates_of_an_older_case_stay_exact() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Old.osint-case");
        File::create_new(&path).unwrap();
        let mut old = sound::writer(&path, None).unwrap();
        sound::version_before(&mut old, 8).unwrap();
        old.execute_batch(
            r#"INSERT INTO entities(id, type, value, display) VALUES(1, 'domain', 'example.com', 'example.com');
            INSERT INTO claims(entity, property, value, maker, confidence, valid_from, valid_to, fetched)
                VALUES(1, 'registrar', 'One', 'user', 3, 1546300800000, 1577750400000, 5);
            INSERT INTO changes(kind, at, undone, steps) VALUES('add', 6, 1,
                '[{"do":"insert","table":"claims","id":9,"row":[1,null,"registrar","Two","user",null,2,86400000,null,6,null,0]}]');"#,
        )
        .unwrap();
        drop(old);
        let case = CaseFolder::new(folder.path().to_owned())
            .open("Old", None)
            .unwrap();
        case.redo().unwrap();
        let claims = case.entity(osint_model::EntityId(1)).unwrap().claims;
        let exact = |from, to| osint_model::Period {
            from,
            to,
            ..Default::default()
        };
        assert_eq!(
            claims.iter().map(|c| c.period).collect::<Vec<_>>(),
            [
                exact(Some(1_546_300_800_000), Some(1_577_750_400_000)),
                exact(Some(86_400_000), None)
            ]
        );
    }
}
