//! Case files on disk: locking, backups, crashes and untrusted files.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed test should stop")]

use osint_engine::{Case, CaseError, CaseFiles, Clock, RunStart};
use osint_model::{Confidence, Entity, EntityId, EntityType, Finding, Found, Outcome};
use osint_store::CaseFolder;
use rusqlite::Connection;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    },
    time::{Duration, Instant},
};

const DAY: i64 = 86_400_000;

/// Manual clock.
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
    let files = CaseFolder::with_clock(dir.path().join("cases"), Arc::<Hand>::clone(&clock));
    Place { dir, clock, files }
}

impl Place {
    fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join("cases").join(format!("{name}.osint-case"))
    }
}

fn domain(name: &str) -> Finding {
    let e = Entity::new(EntityType::DOMAIN, name).unwrap();
    Finding::new(Found::Entity(e), Confidence::Confirmed)
}
fn add(c: &dyn Case, name: &str) -> EntityId {
    c.add(&[domain(name)]).unwrap().entities[0]
}
fn names(c: &dyn Case) -> Vec<String> {
    c.entities(None, 100)
        .unwrap()
        .into_iter()
        .map(|e| e.value)
        .collect()
}
fn start(input: EntityId) -> RunStart {
    RunStart {
        asked_with: None,
        source: "s".into(),
        source_name: "S".into(),
        revision: 1,
        origin: None,
        input,
    }
}
fn error<T>(r: Result<T, CaseError>) -> CaseError {
    r.err().unwrap()
}

#[test]
fn a_closed_case_is_one_file_with_everything_in_it() {
    let p = place();
    let c = p.files.create("Справа 1", None).unwrap();
    add(&*c, "example.com");
    drop(c);
    let folder = std::fs::read_dir(p.dir.path().join("cases")).unwrap();
    let beside: Vec<_> = folder.map(|e| e.unwrap().file_name()).collect();
    assert!(
        !beside.iter().any(|n| n.to_string_lossy().contains("-wal")),
        "{beside:?}"
    );
    assert_eq!(p.files.list().unwrap()[0].name, "Справа 1");
    let c = p.files.open("Справа 1", None).unwrap();
    assert_eq!(names(&*c), ["example.com"]);
    assert!(c.undo().unwrap().is_some(), "undo survives closing");
}

#[test]
fn an_existing_case_is_never_overwritten() {
    let p = place();
    add(&*p.files.create("a", None).unwrap(), "example.com");
    assert!(matches!(error(p.files.create("a", None)), CaseError::Exists));
    assert_eq!(names(&*p.files.open("a", None).unwrap()), ["example.com"]);
    assert!(matches!(error(p.files.open("b", None)), CaseError::NotFound));
}

#[test]
fn the_second_program_can_only_read() {
    let p = place();
    let first = p.files.create("a", None).unwrap();
    add(&*first, "one.example");
    let second = p.files.open("a", None).unwrap();
    assert!(second.info().unwrap().read_only);
    assert!(matches!(
        error(second.add(&[domain("two.example")])),
        CaseError::ReadOnly
    ));
    assert!(matches!(error(second.undo()), CaseError::ReadOnly));
    add(&*first, "three.example");
    assert_eq!(
        names(&*second),
        ["one.example", "three.example"],
        "it sees what the first one does"
    );
    drop(first);
    drop(second);
    assert!(!p.files.open("a", None).unwrap().info().unwrap().read_only);
}

#[test]
fn names_cannot_leave_the_folder() {
    let p = place();
    for bad in [
        "",
        " a",
        "../a",
        "a/b",
        "a\\b",
        "C:a",
        "nul",
        "COM1.x",
        ".hidden",
        "a.",
        "a\u{202E}b",
        "a\nb",
        "x?",
    ] {
        assert!(
            matches!(error(p.files.create(bad, None)), CaseError::BadName),
            "{bad:?}"
        );
        assert!(
            matches!(error(p.files.open(bad, None)), CaseError::BadName),
            "{bad:?}"
        );
        assert!(
            matches!(error(p.files.backups(bad)), CaseError::BadName),
            "{bad:?}"
        );
    }
}

#[test]
fn a_changed_case_is_backed_up_once_a_day_and_five_are_kept() {
    let p = place();
    drop(p.files.create("a", None).unwrap());
    assert!(
        p.files.backups("a").unwrap().is_empty(),
        "an empty case needs none"
    );
    // The first open of a day backs up the changes of the previous day.
    for day in 1..=8 {
        p.clock.0.store((20_000 + day) * DAY + 1000, Ordering::Relaxed);
        // Nothing changed since the backup of day 7.
        for part in 0..if day == 8 { 1 } else { 2 } {
            let c = p.files.open("a", None).unwrap();
            if day != 7 {
                add(&*c, &format!("d{day}-{part}.example"));
            }
        }
    }
    let all: Vec<String> = p
        .files
        .backups("a")
        .unwrap()
        .into_iter()
        .map(|b| b.name)
        .collect();
    assert_eq!(all.len(), 5, "{all:?}");
    assert!(all.is_sorted_by(|a, b| a > b));
    assert_eq!(all[0].get(..10), Some("2024-10-11"), "day 7 is {:?}", all[0]);
    let restored = p.files.restore("a", &all[0]).unwrap();
    assert_eq!(names(&*p.files.open(&restored, None).unwrap()).len(), 12);
    assert_eq!(
        names(&*p.files.open("a", None).unwrap()).len(),
        13,
        "the current case is untouched"
    );
    assert!(matches!(error(p.files.restore("a", "../a")), CaseError::NotFound));
    assert!(matches!(error(p.files.restore("a", &all[0])), CaseError::Exists));
}

#[test]
fn a_run_that_was_cut_off_keeps_its_results_and_can_be_undone() {
    let p = place();
    let c = p.files.create("a", None).unwrap();
    let run = c.start_run(&start(add(&*c, "example.com"))).unwrap();
    c.save(run, &[domain("www.example.com")], None, 1).unwrap();
    drop(c); // simulated crash
    let c = p.files.open("a", None).unwrap();
    assert_eq!(names(&*c), ["example.com", "www.example.com"]);
    c.undo().unwrap();
    assert_eq!(names(&*c), ["example.com"]);
}

/// Tampers with a closed file and expects it to be rejected.
fn refuses(change: &str) -> CaseError {
    let p = place();
    add(&*p.files.create("a", None).unwrap(), "example.com");
    let raw = Connection::open(p.file("a")).unwrap();
    raw.pragma_update(None, "foreign_keys", false).unwrap();
    raw.execute_batch(change).unwrap();
    drop(raw);
    error(p.files.open("a", None))
}

#[test]
fn altered_files_are_refused() {
    for change in [
        "CREATE TRIGGER t AFTER INSERT ON entities BEGIN DELETE FROM claims; END;",
        "CREATE VIEW v AS SELECT 1;",
        "ALTER TABLE notes ADD COLUMN extra TEXT;",
        "DROP TABLE tags;",
        "UPDATE claims SET entity = 77;",
        "PRAGMA application_id = 1;",
    ] {
        let e = refuses(change);
        assert!(matches!(e, CaseError::Damaged), "{change} {e:?}");
    }
    assert!(matches!(
        refuses("PRAGMA user_version = 99;"),
        CaseError::NewerVersion
    ));
}

#[test]
fn undo_steps_from_a_stranger_are_only_data() {
    for steps in [
        r#"[{"do":"insert","table":"entities","id":1,"row":[]}]"#,
        r#"[{"do":"insert","table":"notes; DROP TABLE notes","id":1,"row":[]}]"#,
        r#"[{"do":"delete","table":"notes","id":1,"row":["x"]}]"#,
        r#"[{"do":"sql","text":"DELETE FROM claims"}]"#,
        "nonsense",
    ] {
        let p = place();
        add(&*p.files.create("a", None).unwrap(), "example.com");
        Connection::open(p.file("a"))
            .unwrap()
            .execute("UPDATE changes SET steps = ?1", [steps])
            .unwrap();
        let c = p.files.open("a", None).unwrap();
        assert!(matches!(error(c.undo()), CaseError::Damaged), "{steps}");
        assert_eq!(names(&*c), ["example.com"], "nothing changed");
    }
}

#[test]
fn files_that_are_no_cases_are_refused() {
    let p = place();
    drop(p.files.create("a", None).unwrap());
    let sound = std::fs::read(p.file("a")).unwrap();
    std::fs::write(
        p.file("text"),
        "long enough to have a header of one hundred bytes ".repeat(9),
    )
    .unwrap();
    std::fs::write(p.file("empty"), "").unwrap();
    std::fs::write(p.file("half"), &sound[..sound.len() / 2]).unwrap();
    for name in ["text", "empty", "half"] {
        let e = error(p.files.open(name, None));
        assert!(matches!(e, CaseError::Damaged), "{name} {e:?}");
    }
}

/// `cargo test --release -p osint-store --test files -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, only meaningful in a release build"]
#[expect(clippy::print_stdout, reason = "it reports measurements")]
fn how_fast_is_a_large_case() {
    let p = place();
    let c = p.files.create("large", None).unwrap();
    let input = add(&*c, "example.com");
    let host = |i: usize| Entity::new(EntityType::DOMAIN, &format!("h{i}.example.com")).unwrap();
    let run = c.start_run(&start(input)).unwrap();
    let t = Instant::now();
    let mut slowest = Duration::ZERO;
    for batch in (0..20_000).collect::<Vec<usize>>().chunks(50) {
        let link = |i: &usize| Found::Link {
            from: host(i % 9_999),
            to: host((i * 7919 + i / 9_999 + 13) % 9_999),
            relation: "knows".into(),
            share: None,
        };
        let found: Vec<_> = batch
            .iter()
            .map(|i| Finding::new(link(i), Confidence::Likely))
            .collect();
        let one = Instant::now();
        c.save(run, &found, Some(format!("reply {}", batch[0]).as_bytes()), 1)
            .unwrap();
        slowest = slowest.max(one.elapsed());
    }
    println!(
        "save 20,000 links in batches of 50: {:?}, slowest batch {slowest:?}",
        t.elapsed()
    );
    c.finish_run(run, Outcome::Found, None).unwrap();
    drop(c);
    let t = Instant::now();
    let c = p.files.open("large", None).unwrap();
    println!("open and check: {:?}", t.elapsed());
    let t = Instant::now();
    let (n, m) = (
        c.entities(None, 100_000).unwrap().len(),
        c.links(None, 100_000).unwrap().len(),
    );
    println!("read {n} entities and {m} links: {:?}", t.elapsed());
    let measure = |what: &str, f: &dyn Fn()| {
        let t = Instant::now();
        f();
        println!("{what}: {:?}", t.elapsed());
    };
    measure("info", &|| drop(c.info().unwrap()));
    measure("one entity", &|| drop(c.entity(input).unwrap()));
    measure("search", &|| drop(c.search("h99", 50).unwrap()));
    measure("tag one entity", &|| c.set_tag(&[input], "x", true).unwrap());
    measure("undo the tag", &|| assert!(c.undo().unwrap().is_some()));
    measure("undo the run", &|| assert!(c.undo().unwrap().is_some()));
}
