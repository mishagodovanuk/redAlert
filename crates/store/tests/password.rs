//! Protected cases and permanent deletion.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed test should stop")]

use osint_engine::{Case, CaseDetails, CaseError, CaseFiles, Clock, Secret};
use osint_model::{Confidence, Entity, EntityType, Finding, Found};
use osint_store::CaseFolder;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    },
};

const DAY: i64 = 86_400_000;
/// Marker to search for in unprotected files.
const MARK: &str = "marked-7781.example";

struct Hand(AtomicI64);
impl Clock for Hand {
    fn now(&self) -> i64 {
        self.0.load(Ordering::Relaxed)
    }
}

struct Place {
    dir: tempfile::TempDir,
    clock: Arc<Hand>,
    files: CaseFolder,
}

fn place() -> Place {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(Hand(AtomicI64::new(20_000 * DAY)));
    let files = CaseFolder::with_clock(dir.path().to_owned(), Arc::<Hand>::clone(&clock));
    Place { dir, clock, files }
}

fn all_files(folder: &Path) -> Vec<PathBuf> {
    fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().path())
        .flat_map(|p| if p.is_dir() { all_files(&p) } else { vec![p] })
        .collect()
}

impl Place {
    fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join(format!("{name}.osint-case"))
    }
    fn readable(&self) -> Vec<PathBuf> {
        let holds = |p: &PathBuf| {
            // Lock files can't be read while held. They are always empty.
            let bytes = fs::read(p).unwrap_or_default();
            bytes.windows(MARK.len()).any(|w| w == MARK.as_bytes())
        };
        all_files(self.dir.path()).into_iter().filter(holds).collect()
    }
    fn next_day(&self) {
        self.clock.0.fetch_add(DAY, Ordering::Relaxed);
    }
    /// Case with the marker as a name and two backups.
    fn with_backups(&self, password: Option<&Secret>) {
        add(&*self.files.create("a", password).unwrap(), MARK);
        for n in 0..2 {
            self.next_day();
            add(
                &*self.files.open("a", password).unwrap(),
                &format!("d{n}.example"),
            );
        }
        assert_eq!(self.files.backups("a").unwrap().len(), 2);
    }
    fn protected_backups(&self) -> Vec<bool> {
        let all = self.files.backups("a").unwrap();
        all.into_iter().map(|b| b.protected).collect()
    }
}

fn secret(s: &str) -> Secret {
    Secret::new(s.to_owned())
}
fn add(c: &dyn Case, name: &str) {
    let e = Entity::new(EntityType::DOMAIN, name).unwrap();
    c.add(&[Finding::new(Found::Entity(e), Confidence::Confirmed)])
        .unwrap();
}
fn count(c: &dyn Case) -> u32 {
    c.info().unwrap().entities
}
fn error<T>(r: Result<T, CaseError>) -> CaseError {
    r.err().unwrap()
}

#[test]
fn a_protected_case_opens_only_with_its_password() {
    let p = place();
    let right = secret("four words nobody guesses");
    let c = p.files.create("a", Some(&right)).unwrap();
    assert!(c.is_protected() && c.info().unwrap().protected);
    add(&*c, MARK);
    assert_eq!(p.readable(), [] as [PathBuf; 0], "while it is open");
    drop(c);
    assert_eq!(p.readable(), [] as [PathBuf; 0], "and closed");
    assert!(p.files.list().unwrap()[0].protected);

    assert!(matches!(error(p.files.open("a", None)), CaseError::NeedsPassword));
    for wrong in ["four words nobody guesses ", "Four words nobody guesses", ""] {
        let e = error(p.files.open("a", Some(&secret(wrong))));
        assert!(matches!(e, CaseError::WrongPassword), "{wrong:?} {e:?}");
        assert!(matches!(
            error(p.files.check("a", Some(&secret(wrong)))),
            CaseError::WrongPassword
        ));
    }
    p.files.check("a", Some(&right)).unwrap();
    let c = p.files.open("a", Some(&right)).unwrap();
    assert_eq!(c.search("marked", 10).unwrap().len(), 1, "search still works");
    c.undo().unwrap();
    assert_eq!(count(&*c), 0);
    let second = p.files.open("a", Some(&right)).unwrap();
    assert!(second.info().unwrap().read_only);
}

#[test]
fn a_password_works_however_its_letters_are_written() {
    let p = place();
    // Composed and decomposed: "й" and "ї".
    let (one, two) = ("\u{439}оржик і \u{457}жак", "и\u{306}оржик і і\u{308}жак");
    assert_ne!(one, two);
    drop(p.files.create("a", Some(&secret(one))).unwrap());
    p.files.open("a", Some(&secret(two))).unwrap();
}

#[test]
fn weak_passwords_are_refused_and_leave_nothing_behind() {
    let p = place();
    for weak in ["", "short", "          ", &"x".repeat(2000)] {
        let e = error(p.files.create("a", Some(&secret(weak))));
        assert!(matches!(e, CaseError::WeakPassword), "{e:?}");
    }
    assert!(p.files.list().unwrap().is_empty());
    drop(p.files.create("a", None).unwrap());
    let e = error(p.files.protect("a", None, Some(&secret("short"))));
    assert!(matches!(e, CaseError::WeakPassword));
    p.files.open("a", None).unwrap();
}

#[test]
fn an_open_file_in_place_of_a_protected_one_is_noticed() {
    let p = place();
    drop(p.files.create("a", None).unwrap());
    let e = error(p.files.open("a", Some(&secret("the password it had"))));
    assert!(matches!(e, CaseError::WrongPassword));
}

#[test]
fn setting_a_password_protects_the_backups_too() {
    let p = place();
    p.with_backups(None);
    assert_eq!(p.readable().len(), 3);
    let (first, second) = (secret("the first password"), secret("the second password"));

    p.files.protect("a", None, Some(&first)).unwrap();
    assert_eq!(p.readable(), [] as [PathBuf; 0]);
    assert_eq!(p.protected_backups(), [true, true]);
    let c = p.files.open("a", Some(&first)).unwrap();
    assert_eq!(count(&*c), 3);
    assert!(c.undo().unwrap().is_some(), "its steps are kept");
    c.redo().unwrap();
    drop(c);

    // Backups keep their own password after a change.
    p.files.protect("a", Some(&first), Some(&second)).unwrap();
    assert!(matches!(
        error(p.files.open("a", Some(&first))),
        CaseError::WrongPassword
    ));
    let oldest = p.files.backups("a").unwrap().pop().unwrap().name;
    let copy = p.files.restore("a", &oldest).unwrap();
    assert!(matches!(
        error(p.files.open(&copy, Some(&first))),
        CaseError::WrongPassword
    ));
    assert_eq!(count(&*p.files.open(&copy, Some(&second)).unwrap()), 1);

    p.files.protect("a", Some(&second), None).unwrap();
    assert_eq!(p.protected_backups(), [false, false]);
    assert_eq!(count(&*p.files.open("a", None).unwrap()), 3);
    let rest: Vec<_> = all_files(&p.dir.path().join("Backups"))
        .into_iter()
        .filter(|f| f.extension().is_none_or(|e| e != "osint-case"))
        .collect();
    assert_eq!(rest, [] as [PathBuf; 0], "nothing unfinished stays");
}

#[test]
fn a_wrong_password_changes_nothing() {
    let p = place();
    let right = secret("the right password");
    p.with_backups(Some(&right));
    let before: Vec<_> = all_files(p.dir.path())
        .iter()
        .map(|f| (f.clone(), fs::read(f).unwrap()))
        .collect();
    for old in [None, Some(secret("a wrong password"))] {
        let e = error(p.files.protect("a", old.as_ref(), None));
        assert!(matches!(e, CaseError::NeedsPassword | CaseError::WrongPassword));
    }
    let after: Vec<_> = all_files(p.dir.path())
        .iter()
        .map(|f| (f.clone(), fs::read(f).unwrap()))
        .collect();
    assert!(before == after);
}

#[test]
fn a_case_that_is_open_elsewhere_is_not_touched() {
    let p = place();
    p.with_backups(None);
    let open = p.files.open("a", None).unwrap();
    let e = error(p.files.protect("a", None, Some(&secret("a new password"))));
    assert!(matches!(e, CaseError::ReadOnly), "{e:?}");
    assert!(matches!(error(p.files.delete("a")), CaseError::ReadOnly));
    let reader = p.files.open("a", None).unwrap();
    assert!(reader.info().unwrap().read_only);
    drop(open);
    // No writer, but still a reader.
    let e = error(p.files.protect("a", None, Some(&secret("a new password"))));
    assert!(matches!(e, CaseError::ReadOnly), "{e:?}");
    #[cfg(windows)]
    assert!(matches!(error(p.files.delete("a")), CaseError::ReadOnly));
    drop(reader);
    assert_eq!(p.files.backups("a").unwrap().len(), 2);
    assert_eq!(count(&*p.files.open("a", None).unwrap()), 3);
}

#[test]
fn what_an_interrupted_change_left_is_cleaned_up() {
    let p = place();
    let right = secret("the right password");
    p.with_backups(None);
    let backups = p.dir.path().join("Backups").join("a");
    let plain = fs::read(p.file("a")).unwrap();
    let names: Vec<_> = p
        .files
        .backups("a")
        .unwrap()
        .into_iter()
        .map(|b| b.name)
        .collect();
    let old = fs::read(backups.join(format!("{}.osint-case", names[0]))).unwrap();
    p.files.protect("a", None, Some(&right)).unwrap();
    // Simulates a crash before the final steps.
    fs::write(backups.join("unfinished 0"), plain).unwrap();
    fs::write(backups.join(format!("{}.osint-case", names[0])), old).unwrap();
    assert_eq!(p.readable().len(), 2);
    assert_eq!(p.protected_backups(), [false, true], "the list tells");

    drop(p.files.open("a", Some(&right)).unwrap());
    assert_eq!(p.readable(), [] as [PathBuf; 0]);
    assert_eq!(p.protected_backups(), [true, true]);
    let copy = p.files.restore("a", &names[0]).unwrap();
    p.files.open(&copy, Some(&right)).unwrap();
}

#[test]
fn a_damaged_protected_file_is_refused() {
    let p = place();
    let right = secret("the right password");
    add(&*p.files.create("a", Some(&right)).unwrap(), MARK);
    let sound = fs::read(p.file("a")).unwrap();
    for at in [100, 5000, sound.len() - 100] {
        let mut bytes = sound.clone();
        bytes[at] ^= 1;
        fs::write(p.file("a"), &bytes).unwrap();
        let e = error(p.files.open("a", Some(&right)));
        assert!(
            matches!(e, CaseError::WrongPassword | CaseError::Damaged),
            "one altered bit at {at}: {e:?}"
        );
    }
}

#[test]
fn a_deleted_case_leaves_no_file() {
    for password in [None, Some(secret("the right password"))] {
        let p = place();
        p.with_backups(password.as_ref());
        add(&*p.files.create("b", None).unwrap(), "other.example");
        p.files.delete("a").unwrap();
        let names: Vec<_> = p.files.list().unwrap().into_iter().map(|c| c.name).collect();
        assert_eq!(names, ["b"]);
        assert!(p.files.backups("a").unwrap().is_empty());
        assert_eq!(p.readable(), [] as [PathBuf; 0]);
        let left = all_files(p.dir.path());
        assert!(left.iter().all(|f| f.file_stem().unwrap() == "b"), "{left:?}");
        assert!(matches!(error(p.files.delete("a")), CaseError::NotFound));
        assert!(matches!(error(p.files.delete("../b")), CaseError::BadName));
    }
}

#[test]
fn deleting_a_case_spares_other_files_of_the_user() {
    let p = place();
    p.with_backups(None);
    let own = p.dir.path().join("Backups").join("a").join("my notes.txt");
    fs::write(&own, "mine").unwrap();
    p.files.delete("a").unwrap();
    assert!(own.exists());
}

#[test]
fn the_details_are_kept_and_backed_up() {
    let p = place();
    let details = CaseDetails {
        purpose: "Is this shop real?\nAsked by a friend.".into(),
        out_of_scope: "The owner's family".into(),
        review: Some(20_100 * DAY),
    };
    let c = p.files.create("a", None).unwrap();
    assert_eq!(c.info().unwrap().details, CaseDetails::default());
    c.describe(&details).unwrap();
    assert!(c.info().unwrap().undo.is_none(), "it is no step in the graph");
    assert!(matches!(
        error(c.describe(&CaseDetails {
            purpose: "x".repeat(20_000),
            ..CaseDetails::default()
        })),
        CaseError::NotAllowed
    ));
    drop(c);
    p.next_day();
    let c = p.files.open("a", None).unwrap();
    assert_eq!(c.info().unwrap().details, details);
    assert_eq!(p.files.backups("a").unwrap().len(), 1);
    c.describe(&CaseDetails::default()).unwrap();
    assert_eq!(c.info().unwrap().details, CaseDetails::default());
}

/// `cargo test --release -p osint-store --test password -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, only meaningful in a release build"]
#[expect(clippy::print_stdout, reason = "it reports measurements")]
fn how_long_does_a_password_take() {
    let p = place();
    let right = secret("the right password");
    drop(p.files.create("a", Some(&right)).unwrap());
    for _ in 0..5 {
        let t = std::time::Instant::now();
        p.files.check("a", Some(&right)).unwrap();
        println!("one try: {:?}", t.elapsed());
    }
}
