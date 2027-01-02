//! Lookups with the register numbers known about a company.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed test should stop")]

use osint_engine::{
    CaseError, Context, Engine, JobState, JobStatus, Limits, Pending, Ports, RunOptions, Runner, Source,
    SourceError, Sources, compare_runs,
};
use osint_model::{
    ClaimRow, Confidence as C, Entity, EntityId, EntityType as T, Finding, Found, Maker, Outcome as O,
    Period, Problem as P, Property,
};
use osint_store::CaseFolder;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

/// Answers every number of its registers with one fact about the input.
struct Register {
    names: &'static [&'static str],
    asked: Mutex<Vec<String>>,
}

impl Runner for Register {
    fn run<'a>(&'a self, input: &'a Entity, context: &'a Context) -> Pending<'a, Result<(), SourceError>> {
        Box::pin(async move {
            let number = context.official().value().to_owned();
            self.asked.lock().unwrap().push(number.clone());
            let fact = Property::new("entry", &number).unwrap();
            let found = Finding::new(Found::Property(input.clone(), fact), C::Likely);
            context.found(vec![found], None).await
        })
    }
    fn registers(&self, _: &T) -> Vec<String> {
        self.names.iter().map(|&r| r.to_owned()).collect()
    }
    fn fits(&self, _: &str, number: &str) -> bool {
        number.bytes().all(|b| b.is_ascii_digit())
    }
}

struct Library(Arc<Register>);

impl Sources for Library {
    fn source(&self, id: &str) -> Option<Source> {
        (id == "s").then(|| Source {
            id: id.to_owned(),
            name: "S".to_owned(),
            revision: 1,
            origin: None,
            inputs: vec![T::COMPANY, T::PERSON],
            active: false,
            shares: Vec::new(),
            limits: Limits {
                per_second: None,
                ..Limits::default()
            },
            fallback: None,
            credential: None,
            runner: Arc::clone(&self.0) as Arc<dyn Runner>,
        })
    }
}

struct Lab {
    engine: Engine,
    register: Arc<Register>,
    _folder: tempfile::TempDir,
}

async fn lab(names: &'static [&'static str]) -> Lab {
    let folder = tempfile::tempdir().unwrap();
    let register = Arc::new(Register {
        names,
        asked: Mutex::default(),
    });
    let engine = Engine::new(Ports {
        cases: Some(Box::new(CaseFolder::new(folder.path().to_owned()))),
        sources: Some(Box::new(Library(Arc::clone(&register)))),
        ..Ports::default()
    });
    engine.create_case("a", None).await.unwrap();
    Lab {
        engine,
        register,
        _folder: folder,
    }
}

impl Lab {
    fn add(&self, kind: T, official: Option<(&str, &str)>) -> EntityId {
        let saved = self.engine.add_entity(kind, "Harbour Goods", official);
        saved.unwrap().entities[0]
    }
    fn state(&self, e: EntityId, name: &str, value: &str, c: C) {
        let period = Period::default();
        self.engine.add_property(e, name, value, c, period).unwrap();
    }
    async fn run_with(&self, e: EntityId, number: Option<&str>) -> Vec<JobStatus> {
        let options = RunOptions {
            number: number.map(str::to_owned),
            fresh: true,
            ..RunOptions::default()
        };
        let mut ends = Vec::new();
        for job in self.engine.start_run("s", e, &options).unwrap() {
            let end = self.engine.wait_for(job, Duration::from_secs(60)).await.unwrap();
            assert_eq!(end.state, JobState::Done);
            ends.push(end);
        }
        ends
    }
    async fn run(&self, e: EntityId) -> Vec<JobStatus> {
        self.run_with(e, None).await
    }
    fn asked(&self) -> Vec<String> {
        let mut all = std::mem::take(&mut *self.register.asked.lock().unwrap());
        all.sort();
        all
    }
    fn entries(&self, e: EntityId) -> Vec<ClaimRow> {
        let mut claims = self.engine.case().unwrap().entity(e).unwrap().claims;
        claims.retain(|c| c.property.as_deref() == Some("entry"));
        claims.sort_by(|a, b| a.value.cmp(&b.value));
        claims
    }
    fn lookups(&self, e: EntityId) -> (usize, u32, bool) {
        let all = self.engine.source_numbers(&["s".to_owned()], &[e]).unwrap();
        let [n] = &*all else { panic!("{all:?}") };
        (n.numbers.len(), n.lookups, n.pick)
    }
}

#[tokio::test]
async fn a_stated_number_is_used_and_named_in_the_evidence() {
    let lab = lab(&["reg_a"]).await;
    let e = lab.add(T::COMPANY, None);
    assert_eq!(lab.lookups(e), (0, 1, false));
    lab.state(e, "reg_a", "12 34", C::Possible);
    lab.state(e, "reg_b", "99", C::Confirmed);
    lab.state(e, "reg_a", "none yet", C::Confirmed);
    assert_eq!(
        lab.lookups(e),
        (1, 1, false),
        "other registers and bad forms do not count"
    );

    let ends = lab.run(e).await;
    assert_eq!(ends.len(), 1);
    assert_eq!(ends[0].number.as_deref(), Some("reg_a:1234"));
    assert_eq!(lab.asked(), ["reg_a:1234"]);
    let claims = lab.entries(e);
    assert_eq!(claims.len(), 1);
    assert_eq!(claims[0].maker, Maker::Source);
    assert_eq!(claims[0].confidence, C::Possible, "no surer than the number");
    let with = claims[0].asked_with.as_ref().unwrap();
    assert_eq!(
        (&*with.number, with.by_user, with.by.len()),
        ("reg_a:1234", true, 0)
    );
}

#[tokio::test]
async fn two_stated_numbers_are_for_the_user_to_pick() {
    let lab = lab(&["reg_a"]).await;
    let e = lab.add(T::COMPANY, None);
    lab.state(e, "reg_a", "1", C::Confirmed);
    lab.state(e, "reg_a", "2", C::Confirmed);
    assert_eq!(lab.lookups(e), (2, 1, true));
    let end = &lab.run(e).await[0];
    assert_eq!(
        (end.outcome, end.problem),
        (Some(O::CouldNotCheck), Some(P::NeedsNumber))
    );
    assert!(lab.asked().is_empty());

    lab.run_with(e, Some("reg_a:2")).await;
    lab.run_with(e, Some("reg_a:1")).await;
    lab.run_with(e, Some("reg_a:2")).await;
    assert_eq!(lab.asked(), ["reg_a:1", "reg_a:2", "reg_a:2"]);
    let options = RunOptions {
        number: Some("reg_a:3".to_owned()),
        ..RunOptions::default()
    };
    let unknown = lab.engine.start_run("s", e, &options);
    assert!(matches!(unknown, Err(CaseError::NotAllowed)));

    // Lookups with different numbers are not two looks at the same entry.
    let case = lab.engine.case().unwrap();
    let mut runs = case.runs(None, 3, None).unwrap();
    runs.reverse();
    let compare = |a: usize, b: usize| compare_runs(&*case, runs[a].id, runs[b].id);
    assert!(matches!(compare(0, 1), Err(CaseError::NotAllowed)));
    assert_eq!(compare(0, 2).unwrap().changed_count, 0);
}

#[tokio::test]
async fn joined_companies_are_asked_for_with_every_number_once() {
    let lab = lab(&["reg_a", "reg_b"]).await;
    let one = lab.add(T::COMPANY, Some(("reg_a", "1")));
    let two = lab.add(T::COMPANY, Some(("reg_b", "2")));
    let three = lab.add(T::COMPANY, Some(("reg_c", "3")));
    lab.state(one, "reg_b", "2", C::Likely);
    let case = lab.engine.case().unwrap();
    case.merge(three, one, "").unwrap();
    let merge = case.merge(three, two, "").unwrap();
    assert_eq!(lab.lookups(three), (2, 2, false));
    assert_eq!(lab.run(three).await.len(), 2);
    assert_eq!(lab.asked(), ["reg_a:1", "reg_b:2"]);
    let entries = lab.entries(three);
    assert!(
        entries
            .iter()
            .all(|c| c.confidence == C::Likely && c.asked_with.is_some())
    );
    assert_eq!(entries.len(), 2);

    // Apart again, each keeps its own evidence.
    case.unmerge(merge).unwrap();
    let values = |e| -> Vec<_> { lab.entries(e).into_iter().filter_map(|c| c.value).collect() };
    assert_eq!(values(two), ["reg_b:2"]);
    assert_eq!(values(three), ["reg_a:1"]);
}

#[tokio::test]
async fn numbers_of_people_are_not_followed() {
    let lab = lab(&["reg_a"]).await;
    let e = lab.add(T::PERSON, None);
    lab.state(e, "reg_a", "1", C::Confirmed);
    assert_eq!(lab.lookups(e), (0, 1, false));
    assert_eq!(lab.run(e).await[0].number, None);
}
