//! Running sources against real case files, with simulated time.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed test should stop")]

use osint_engine::{
    CaseError, Clock, Context, Engine, JobId, JobState, JobStatus, Limits, Pending, Ports, RecipePlan,
    RecipeRunId, RecipeStatus, RunOptions, Runner, Secret, Source, SourceError, Sources, StepPlan,
    StepSource,
};
use osint_model::{
    Confidence, Entity, EntityId, EntityType as T, Finding, Found, Identity, Outcome as O, Problem as P,
};
use osint_store::{CaseFolder, ReplyFile};
use std::{
    collections::HashMap,
    num::NonZeroU32,
    sync::{
        Arc, Mutex,
        atomic::{AtomicI64, AtomicUsize, Ordering::SeqCst},
    },
    time::Duration,
};
use tokio::time::{Instant, sleep};

const SECOND: Duration = Duration::from_secs(1);

/// Next response of the fake provider.
#[derive(Clone)]
enum Say {
    Names(&'static str),
    Fail(P),
    Wait(u64),
    Hang,
    Panic,
}

/// Plays back a script and repeats the last entry. Each domain is linked to the input.
struct Fake {
    script: Mutex<Vec<Say>>,
    asked: Mutex<Vec<Instant>>,
    busy: AtomicUsize,
    most_busy: AtomicUsize,
    steps: usize,
}

impl Fake {
    fn new(script: &[Say]) -> Arc<Self> {
        Self::steps(script, 1)
    }
    fn steps(script: &[Say], steps: usize) -> Arc<Self> {
        Arc::new(Self {
            script: Mutex::new(script.to_vec()),
            asked: Mutex::default(),
            busy: AtomicUsize::new(0),
            most_busy: AtomicUsize::new(0),
            steps,
        })
    }
    fn times(&self) -> Vec<Instant> {
        self.asked.lock().unwrap().clone()
    }
    async fn request(&self) -> Result<Vec<u8>, SourceError> {
        self.asked.lock().unwrap().push(Instant::now());
        let say = {
            let mut script = self.script.lock().unwrap();
            if script.len() > 1 {
                script.remove(0)
            } else {
                script[0].clone()
            }
        };
        self.most_busy
            .fetch_max(self.busy.fetch_add(1, SeqCst) + 1, SeqCst);
        sleep(Duration::from_millis(100)).await;
        self.busy.fetch_sub(1, SeqCst);
        match say {
            Say::Names(n) => Ok(n.into()),
            Say::Fail(p) => Err(p.into()),
            Say::Wait(s) => Err(SourceError {
                problem: P::RateLimited,
                retry_after: Some(SECOND * u32::try_from(s).unwrap()),
                detail: None,
            }),
            Say::Hang => std::future::pending().await,
            Say::Panic => Ok(b"panic".to_vec()),
        }
    }
}

impl Runner for Fake {
    fn run<'a>(&'a self, input: &'a Entity, context: &'a Context) -> Pending<'a, Result<(), SourceError>> {
        Box::pin(async move {
            for step in 0..self.steps {
                let reply = context.fetch(&format!("step {step}"), || self.request()).await?;
                let text = String::from_utf8_lossy(&reply.body).into_owned();
                assert_ne!(text, "panic");
                let findings = text
                    .lines()
                    .map(|name| {
                        let found = Found::Link {
                            from: input.clone(),
                            to: Entity::new(T::DOMAIN, name).unwrap(),
                            relation: "subdomain".to_owned(),
                            share: None,
                        };
                        Finding::new(found, Confidence::Likely)
                    })
                    .collect();
                context.found(findings, Some(&reply)).await?;
            }
            Ok(())
        })
    }
}

#[derive(Clone, Default)]
struct Library(Arc<Mutex<HashMap<String, Source>>>);

impl Sources for Library {
    fn source(&self, id: &str) -> Option<Source> {
        self.0.lock().unwrap().get(id).cloned()
    }
}

impl Library {
    fn add(&self, id: &str, runner: &Arc<Fake>, edit: impl FnOnce(&mut Source)) {
        let limits = Limits {
            per_second: None,
            ..Limits::default()
        };
        let mut source = Source {
            id: id.to_owned(),
            name: id.to_uppercase(),
            revision: 1,
            origin: None,
            inputs: vec![T::DOMAIN],
            active: false,
            shares: Vec::new(),
            limits,
            fallback: None,
            credential: None,
            runner: Arc::clone(runner) as Arc<dyn Runner>,
        };
        edit(&mut source);
        self.0.lock().unwrap().insert(id.to_owned(), source);
    }
}

struct Now(AtomicI64);
impl Clock for Now {
    fn now(&self) -> i64 {
        self.0.load(SeqCst)
    }
}

struct Lab {
    engine: Engine,
    library: Library,
    clock: Arc<Now>,
    input: EntityId,
    folder: tempfile::TempDir,
}

async fn lab() -> Lab {
    let folder = tempfile::tempdir().unwrap();
    let library = Library::default();
    let clock = Arc::new(Now(AtomicI64::new(1_800_000_000_000)));
    let engine = Engine::new(Ports {
        cases: Some(Box::new(CaseFolder::with_clock(
            folder.path().to_owned(),
            Arc::clone(&clock) as Arc<dyn Clock>,
        ))),
        sources: Some(Box::new(library.clone())),
        cache: Some(Arc::new(
            ReplyFile::open(&folder.path().join("replies.sqlite")).unwrap(),
        )),
        clock: Some(Arc::clone(&clock) as Arc<dyn Clock>),
        ..Ports::default()
    });
    engine.create_case("a", None).await.unwrap();
    let input = engine
        .add_entity(T::DOMAIN, "example.com", None)
        .unwrap()
        .entities[0];
    Lab {
        engine,
        library,
        clock,
        input,
        folder,
    }
}

impl Lab {
    fn start(&self, source: &str) -> JobId {
        self.start_with(source, &RunOptions::default())
    }
    fn start_with(&self, source: &str, options: &RunOptions) -> JobId {
        self.engine.start_run(source, self.input, options).unwrap()[0]
    }
    async fn end(&self, job: JobId) -> JobStatus {
        let mut version = 0;
        loop {
            let list = self.engine.jobs(version, SECOND * 1000).await;
            version = list.version;
            let done = |j: &JobStatus| j.job == job && j.state == JobState::Done;
            if let Some(j) = list.jobs.into_iter().find(done) {
                return j;
            }
        }
    }
    async fn run(&self, source: &str) -> JobStatus {
        self.end(self.start(source)).await
    }
    fn fresh_start(&self, source: &str) -> JobId {
        let fresh = RunOptions {
            fresh: true,
            ..RunOptions::default()
        };
        self.start_with(source, &fresh)
    }
    async fn fresh(&self, source: &str) -> JobStatus {
        self.end(self.fresh_start(source)).await
    }
    fn names(&self) -> usize {
        self.engine.case().unwrap().entities(None, 5000).unwrap().len()
    }
}

fn ended(j: &JobStatus) -> (O, Option<P>) {
    (j.outcome.unwrap(), j.problem)
}

#[tokio::test(start_paused = true)]
async fn results_arrive_with_their_evidence_and_can_be_undone() {
    let lab = lab().await;
    lab.library.add(
        "s",
        &Fake::new(&[Say::Names("www.example.com\nm.example.com")]),
        |s| {
            s.origin = Some("logs".to_owned());
        },
    );
    let job = lab.run("s").await;
    assert_eq!(ended(&job), (O::Found, None));
    // Two names, each with a link and both ends.
    assert_eq!((job.results, job.new_claims), (2, 5));

    let case = lab.engine.case().unwrap();
    let link = case.links(None, 10).unwrap()[0].id;
    let claim = &case.link_claims(link).unwrap()[0];
    assert_eq!(claim.source.as_deref(), Some("S"));
    assert_eq!(claim.origin.as_deref(), Some("logs"));
    assert_eq!(&*case.reply(claim.id).unwrap(), b"www.example.com\nm.example.com");
    let run = &case.runs(None, 10, None).unwrap()[0];
    assert_eq!((Some(run.id), run.outcome), (job.run, Some(O::Found)));

    case.undo().unwrap();
    assert_eq!(lab.names(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_passing_failure_is_repeated_and_a_lasting_one_is_not() {
    let lab = lab().await;
    let flaky = Fake::new(&[
        Say::Fail(P::Unavailable),
        Say::Hang,
        Say::Names("www.example.com"),
    ]);
    lab.library.add("flaky", &flaky, |_| ());
    assert_eq!(ended(&lab.run("flaky").await), (O::Found, None));
    assert_eq!(flaky.times().len(), 3);

    let down = Fake::new(&[Say::Fail(P::Unavailable)]);
    lab.library.add("down", &down, |_| ());
    assert_eq!(
        ended(&lab.run("down").await),
        (O::CouldNotCheck, Some(P::Unavailable))
    );
    assert_eq!(down.times().len(), 4, "once and three more times");
    let gaps: Vec<_> = down.times().windows(2).map(|w| w[1] - w[0]).collect();
    assert!(gaps[0] >= SECOND / 2 && gaps[2] >= 2 * SECOND, "{gaps:?}");

    let silent = Fake::new(&[Say::Hang]);
    lab.library.add("silent", &silent, |s| s.limits.retries = 0);
    assert_eq!(
        ended(&lab.run("silent").await),
        (O::CouldNotCheck, Some(P::TimedOut))
    );

    for p in [P::BadKey, P::NeedsKey, P::BadReply, P::ReplyTooLarge] {
        let broken = Fake::new(&[Say::Fail(p)]);
        lab.library.add("broken", &broken, |_| ());
        assert_eq!(ended(&lab.run("broken").await), (O::CouldNotCheck, Some(p)));
        assert_eq!(broken.times().len(), 1, "{p:?} does not go away by itself");
    }
}

#[tokio::test(start_paused = true)]
async fn finding_nothing_is_an_answer() {
    let lab = lab().await;
    lab.library.add("s", &Fake::new(&[Say::Names("")]), |_| ());
    assert_eq!(ended(&lab.run("s").await), (O::NothingFound, None));
    let runs = lab.engine.case().unwrap().runs(None, 10, None).unwrap();
    assert_eq!(
        runs[0].outcome,
        Some(O::NothingFound),
        "a report can list it as checked"
    );
}

#[tokio::test(start_paused = true)]
async fn the_wait_a_source_asks_for_holds_for_all_its_lookups() {
    let lab = lab().await;
    let s = Fake::new(&[Say::Wait(30), Say::Names("www.example.com")]);
    lab.library.add("s", &s, |s| {
        s.limits.parallel = NonZeroU32::new(2).unwrap();
        s.limits.keep_replies = Duration::ZERO;
    });
    let first = lab.start("s");
    sleep(SECOND).await;
    let second = lab.start("s");
    assert_eq!(ended(&lab.end(first).await), (O::Found, None));
    assert_eq!(ended(&lab.end(second).await), (O::Found, None));
    let t = s.times();
    assert_eq!(t.len(), 3);
    assert!(t[1] - t[0] >= 30 * SECOND && t[2] - t[0] >= 30 * SECOND);
}

#[tokio::test(start_paused = true)]
async fn a_very_long_wait_ends_the_lookup_and_the_next_ones() {
    let lab = lab().await;
    let s = Fake::new(&[Say::Wait(u64::from(u32::MAX)), Say::Names("www.example.com")]);
    lab.library.add("s", &s, |_| ());
    let start = Instant::now();
    for _ in 0..2 {
        assert_eq!(
            ended(&lab.run("s").await),
            (O::CouldNotCheck, Some(P::RateLimited))
        );
    }
    assert!(start.elapsed() < SECOND);
    assert_eq!(s.times().len(), 1, "it was not asked again");
    // A source can't lock itself out for more than a day.
    sleep(SECOND * 86_400).await;
    assert_eq!(ended(&lab.run("s").await), (O::Found, None));
}

#[tokio::test(start_paused = true)]
async fn limits_hold_for_every_request_and_survive_an_edit() {
    let lab = lab().await;
    let s = Fake::steps(&[Say::Names("www.example.com")], 3);
    let limits = |per_second, parallel| {
        move |s: &mut Source| {
            s.limits.per_second = NonZeroU32::new(per_second);
            s.limits.per_minute = NonZeroU32::new(12);
            s.limits.parallel = NonZeroU32::new(parallel).unwrap();
            s.limits.keep_replies = Duration::ZERO;
        }
    };
    lab.library.add("s", &s, limits(2, 4));
    let mut jobs: Vec<_> = (0..4).map(|_| lab.start("s")).collect();
    sleep(SECOND).await;
    lab.library.add("s", &s, limits(3, 5));
    jobs.extend((0..2).map(|_| lab.start("s")));
    for j in jobs {
        assert_eq!(ended(&lab.end(j).await), (O::Found, None));
    }
    let t = s.times();
    assert_eq!(t.len(), 18);
    assert!(t.windows(4).all(|w| w[3] - w[0] >= SECOND), "never 4 in a second");
    assert!(
        t.windows(13).all(|w| w[12] - w[0] >= 60 * SECOND),
        "never 13 in a minute"
    );
}

#[tokio::test(start_paused = true)]
async fn at_most_sixteen_requests_run_at_once() {
    let lab = lab().await;
    let s = Fake::new(&[Say::Names("www.example.com")]);
    let mut jobs = Vec::new();
    for i in 0..5 {
        let id = format!("s{i}");
        lab.library.add(&id, &s, |s| {
            s.limits.parallel = NonZeroU32::new(8).unwrap();
            s.limits.keep_replies = Duration::ZERO;
        });
        jobs.extend((0..8).map(|_| lab.start(&id)));
    }
    for j in jobs {
        lab.end(j).await;
    }
    assert_eq!(s.times().len(), 40);
    assert_eq!(s.most_busy.load(SeqCst), 16);
}

#[tokio::test(start_paused = true)]
async fn the_stand_in_is_named_and_used_only_when_the_source_is_down() {
    let lab = lab().await;
    let other = Fake::new(&[Say::Names("www.example.com")]);
    lab.library
        .add("other", &other, |s| s.fallback = Some("s".to_owned()));
    let with = |s: &mut Source| s.fallback = Some("other".to_owned());

    lab.library.add("s", &Fake::new(&[Say::Fail(P::BadKey)]), with);
    assert_eq!(ended(&lab.run("s").await), (O::CouldNotCheck, Some(P::BadKey)));
    assert!(other.times().is_empty());

    lab.library
        .add("s", &Fake::new(&[Say::Fail(P::Unavailable)]), with);
    let job = lab.run("s").await;
    assert_eq!(ended(&job), (O::Found, None));
    assert_eq!(
        (job.source_name.as_str(), job.instead_of.as_deref()),
        ("OTHER", Some("S"))
    );
    let case = lab.engine.case().unwrap();
    let link = case.links(None, 10).unwrap()[0].id;
    assert_eq!(
        case.link_claims(link).unwrap()[0].source.as_deref(),
        Some("OTHER")
    );
    let runs = case.runs(None, 2, None).unwrap();
    assert_eq!(
        (runs[0].outcome, runs[1].outcome),
        (Some(O::Found), Some(O::CouldNotCheck))
    );
    assert_eq!(runs[1].problem, Some(P::Unavailable));
    let failed = case.runs(None, 1, Some(O::CouldNotCheck)).unwrap();
    assert_eq!(failed, runs[1..]);
    let earlier = case.runs(Some(failed[0].id), 10, Some(O::CouldNotCheck)).unwrap();
    assert!(earlier.iter().all(|r| r.id < failed[0].id && r.problem.is_some()));

    // Mutual fallbacks must not loop.
    lab.library
        .add("other", &Fake::new(&[Say::Fail(P::Unavailable)]), |s| {
            s.fallback = Some("s".to_owned());
            s.revision = 2; // otherwise the cached reply would answer
        });
    assert_eq!(
        ended(&lab.run("s").await),
        (O::CouldNotCheck, Some(P::Unavailable))
    );
}

#[tokio::test(start_paused = true)]
async fn a_stand_in_never_tells_more_people_than_the_source_would() {
    let lab = lab().await;
    type Edit = fn(&mut Source);
    let edits: [(Edit, usize); 4] = [
        (|s| s.active = true, 0),
        (|s| s.shares = vec![T::DOMAIN], 0),
        (|s| s.shares = vec![T::IP], 1), // expects a domain
        (|_| (), 1),
    ];
    for (i, (edit, asked)) in edits.into_iter().enumerate() {
        let (id, other) = (format!("other{i}"), Fake::new(&[Say::Names("www.example.com")]));
        lab.library.add(&id, &other, edit);
        lab.library
            .add("s", &Fake::new(&[Say::Fail(P::Unavailable)]), |s| {
                s.fallback = Some(id.clone());
                s.revision = i64::try_from(i).unwrap() + 1;
            });
        let job = lab.run("s").await;
        assert_eq!(other.times().len(), asked, "{i}");
        assert_eq!(job.problem, (asked == 0).then_some(P::Unavailable), "{i}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_kept_reply_is_used_until_it_is_old_or_the_source_is_edited() {
    let lab = lab().await;
    let s = Fake::new(&[Say::Names("www.example.com")]);
    let day = |s: &mut Source| s.limits.keep_replies = SECOND * 86_400;
    lab.library.add("s", &s, day);
    let fetched = lab.clock.now();
    lab.run("s").await;
    lab.clock.0.fetch_add(3_600_000, SeqCst);
    let again = lab.run("s").await;
    assert_eq!(s.times().len(), 1);
    assert_eq!(ended(&again), (O::Found, None));
    let case = lab.engine.case().unwrap();
    let link = case.links(None, 1).unwrap()[0].id;
    let claims = case.link_claims(link).unwrap();
    assert_eq!(claims.len(), 2);
    assert!(
        claims.iter().all(|c| c.fetched_at == fetched),
        "an old reply does not look new"
    );

    lab.fresh("s").await;
    assert_eq!(s.times().len(), 2, "asked for");
    lab.library.add("s", &s, |s| {
        day(s);
        s.revision = 2;
    });
    lab.run("s").await;
    assert_eq!(s.times().len(), 3, "edited");
    lab.clock.0.fetch_add(86_400_000, SeqCst);
    lab.run("s").await;
    assert_eq!(s.times().len(), 4, "too old");
    lab.clock.0.fetch_sub(86_400_000 / 2, SeqCst);
    lab.run("s").await;
    assert_eq!(s.times().len(), 5, "from the future");
}

#[tokio::test(start_paused = true)]
async fn a_case_with_a_password_leaves_no_reply_outside() {
    let lab = lab().await;
    let s = Fake::new(&[Say::Names("www.example.com")]);
    let day = |s: &mut Source| s.limits.keep_replies = SECOND * 86_400;
    lab.library.add("s", &s, day);
    lab.run("s").await;
    lab.run("s").await;
    assert_eq!(s.times().len(), 1, "kept");

    let password = Secret::new("the right password".to_owned());
    let info = lab.engine.protect_case(None, Some(&password)).await.unwrap();
    assert!(info.protected && !info.read_only);
    lab.run("s").await;
    assert_eq!(s.times().len(), 2, "what was kept is forgotten");
    lab.run("s").await;
    assert_eq!(s.times().len(), 3, "and nothing is added");

    // A wrong password leaves the case open and unchanged.
    let wrong = Secret::new("a wrong password".to_owned());
    let e = lab.engine.protect_case(Some(&wrong), None).await.unwrap_err();
    assert!(matches!(e, CaseError::WrongPassword));
    assert!(lab.engine.case().unwrap().is_protected());
    assert!(
        !lab.engine
            .protect_case(Some(&password), None)
            .await
            .unwrap()
            .protected
    );
    lab.run("s").await;
    lab.run("s").await;
    assert_eq!(s.times().len(), 4, "kept again");
}

#[tokio::test(start_paused = true)]
async fn deleting_the_open_case_stops_its_lookups_and_forgets_replies() {
    let lab = lab().await;
    let s = Fake::new(&[Say::Names("www.example.com"), Say::Hang]);
    lab.library
        .add("s", &s, |s| s.limits.keep_replies = SECOND * 86_400);
    lab.run("s").await;
    lab.fresh_start("s");
    while s.times().len() < 2 {
        sleep(Duration::from_millis(10)).await;
    }
    lab.engine.delete_case("a").await.unwrap();
    assert!(matches!(lab.engine.case(), Err(CaseError::NoneOpen)));
    assert!(lab.engine.files().unwrap().list().unwrap().is_empty());
    lab.engine.create_case("b", None).await.unwrap();
    lab.engine.add_entity(T::DOMAIN, "example.com", None).unwrap();
    lab.start("s");
    while s.times().len() < 3 {
        sleep(Duration::from_millis(10)).await; // nothing cached, so it has to ask
    }
}

#[tokio::test(start_paused = true)]
async fn failures_are_never_kept() {
    let lab = lab().await;
    let s = Fake::new(&[Say::Fail(P::BadReply), Say::Names("www.example.com")]);
    lab.library.add("s", &s, |_| ());
    assert_eq!(ended(&lab.run("s").await), (O::CouldNotCheck, Some(P::BadReply)));
    assert_eq!(ended(&lab.run("s").await), (O::Found, None));
}

#[tokio::test(start_paused = true)]
async fn stopping_keeps_what_was_saved() {
    let lab = lab().await;
    let s = Fake::steps(&[Say::Names("www.example.com"), Say::Hang], 2);
    lab.library.add("s", &s, |_| ());
    let (first, waiting) = (lab.start("s"), lab.start("s"));
    while s.times().len() < 2 {
        sleep(Duration::from_millis(10)).await;
    }
    lab.engine.cancel_run(waiting).unwrap();
    let j = lab.end(waiting).await;
    assert_eq!(
        (ended(&j), j.run),
        ((O::CouldNotCheck, Some(P::Cancelled)), None),
        "it never started"
    );
    lab.engine.cancel_run(first).unwrap();
    assert_eq!(ended(&lab.end(first).await), (O::PartlyDone, Some(P::Cancelled)));
    assert_eq!(lab.names(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_stumbling_reader_ends_only_its_own_run() {
    let lab = lab().await;
    lab.library.add("bad", &Fake::new(&[Say::Panic]), |_| ());
    lab.library
        .add("good", &Fake::new(&[Say::Names("www.example.com")]), |_| ());
    let (bad, good) = (lab.start("bad"), lab.start("good"));
    assert_eq!(ended(&lab.end(bad).await), (O::CouldNotCheck, Some(P::BadReply)));
    assert_eq!(ended(&lab.end(good).await), (O::Found, None));
}

#[tokio::test(start_paused = true)]
async fn too_many_results_are_cut_and_said_so() {
    let lab = lab().await;
    let names: String = (0..300).map(|i| format!("n{i}.example.com\n")).collect();
    let s = Fake::new(&[Say::Names(names.leak())]);
    lab.library.add("s", &s, |s| {
        s.limits.results = NonZeroU32::new(200).unwrap();
    });
    for (asked, got) in [(Some(120), 120), (Some(9999), 200), (None, 200)] {
        let options = RunOptions {
            limit: asked,
            fresh: false,
            ..RunOptions::default()
        };
        let job = lab.end(lab.start_with("s", &options)).await;
        assert_eq!(ended(&job), (O::PartlyDone, Some(P::ResultLimit)));
        assert_eq!((job.results, lab.names()), (got, got as usize + 1));
    }
    assert_eq!(s.times().len(), 1, "more results come from the kept reply");
}

#[tokio::test(start_paused = true)]
async fn closing_a_case_stops_its_lookups_and_frees_the_file() {
    let lab = lab().await;
    let s = Fake::steps(&[Say::Names("www.example.com"), Say::Hang], 2);
    lab.library.add("s", &s, |s| {
        s.limits.parallel = NonZeroU32::new(3).unwrap();
        s.limits.keep_replies = Duration::ZERO;
    });
    for _ in 0..5 {
        lab.start("s");
    }
    while s.times().len() < 4 {
        sleep(Duration::from_millis(10)).await;
    }
    lab.engine.close_case().await.unwrap();
    assert!(lab.engine.jobs(0, Duration::ZERO).await.jobs.is_empty());
    let info = lab.engine.open_case("a", None).await.unwrap();
    assert!(!info.read_only, "we must not lock ourselves out");
    let runs = lab.engine.case().unwrap().runs(None, 10, None).unwrap();
    assert!(
        runs.iter()
            .all(|r| r.finished.is_some() && r.problem == Some(P::Cancelled)),
        "{runs:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_lookup_that_makes_no_sense_does_not_start() {
    let lab = lab().await;
    lab.library
        .add("s", &Fake::new(&[Say::Names("")]), |s| s.inputs = vec![T::IP]);
    let start = |source: &str, entity, limit| {
        lab.engine
            .start_run(
                source,
                entity,
                &RunOptions {
                    limit,
                    ..RunOptions::default()
                },
            )
            .unwrap_err()
    };
    assert!(matches!(start("s", lab.input, None), CaseError::NotAllowed));
    assert!(matches!(start("none", lab.input, None), CaseError::NotFound));
    lab.library.add("s", &Fake::new(&[Say::Names("")]), |_| ());
    assert!(matches!(start("s", EntityId(999), None), CaseError::NotFound));
    assert!(matches!(start("s", lab.input, Some(0)), CaseError::NotAllowed));

    let other = Engine::new(Ports {
        cases: Some(Box::new(CaseFolder::new(lab.folder.path().to_owned()))),
        sources: Some(Box::new(lab.library.clone())),
        ..Ports::default()
    });
    assert!(other.open_case("a", None).await.unwrap().read_only);
    let e = other
        .start_run("s", lab.input, &RunOptions::default())
        .unwrap_err();
    assert!(matches!(e, CaseError::ReadOnly));
}

/// Real threads and real time, to provoke races.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn many_lookups_at_once_lose_nothing() {
    let lab = lab().await;
    let names: String = (0..120).map(|i| format!("n{i}.example.com\n")).collect();
    let s = Fake::new(&[Say::Names(names.leak())]);
    for i in 0..6 {
        lab.library.add(&format!("s{i}"), &s, |s| {
            s.limits.parallel = NonZeroU32::new(4).unwrap();
        });
    }
    for round in 0..3 {
        let jobs: Vec<_> = (0..24).map(|i| lab.start(&format!("s{}", i % 6))).collect();
        for j in jobs {
            assert_eq!(ended(&lab.end(j).await), (O::Found, None));
        }
        assert_eq!(lab.names(), 121);
        // Close while lookups are in flight.
        for i in 0..12 {
            lab.start(&format!("s{}", i % 6));
        }
        sleep(Duration::from_millis(40 * round)).await;
        lab.engine.close_case().await.unwrap();
        assert!(!lab.engine.open_case("a", None).await.unwrap().read_only);
    }
}

#[test]
fn stored_entities_are_rebuilt_or_refused() {
    let company = |id| Entity::named(T::COMPANY, "Example: Ltd", id).unwrap();
    let number = Identity::Official {
        register: "a:b",
        number: "c:1",
    };
    for e in [
        company(number),
        company(Identity::Within("user-1:2")),
        Entity::new(T::DOMAIN, "приклад.укр").unwrap(),
        Entity::new(T::URL, "https://example.com/a?b=c#d").unwrap(),
    ] {
        let again = Entity::stored(e.kind().clone(), e.value(), e.display()).unwrap();
        assert_eq!((again.kind(), again.value()), (e.kind(), e.value()));
    }
    for (kind, value) in [
        (T::DOMAIN, "Example.com"),
        (T::COMPANY, "Example"),
        (T::COMPANY, "?x:other"),
        (T::IP, "x"),
    ] {
        assert!(Entity::stored(kind, value, "Example").is_err(), "{value}");
    }
}

impl Lab {
    /// Starts a recipe. Each step is its sources and its entity limit.
    fn recipe(&self, steps: &[(&[&str], u32)]) -> RecipeRunId {
        let source = |id: &&str| StepSource {
            source: (*id).to_owned(),
            requests: 1,
        };
        let step = |s: &(&[&str], u32)| StepPlan {
            types: vec![T::DOMAIN],
            most: s.1,
            sources: s.0.iter().map(source).collect(),
        };
        let plan = RecipePlan {
            name: "R".to_owned(),
            steps: steps.iter().map(step).collect(),
            hosts: Vec::new(),
            credentials: Vec::new(),
            left_out: Vec::new(),
        };
        self.engine
            .start_recipe(&plan, vec![self.input], RunOptions::default())
            .unwrap()
    }
    async fn recipe_end(&self, run: RecipeRunId) -> RecipeStatus {
        let mut version = 0;
        loop {
            let list = self.engine.jobs(version, SECOND * 1000).await;
            version = list.version;
            let done = |r: &RecipeStatus| r.run == run && r.state == JobState::Done;
            if let Some(r) = list.recipes.into_iter().find(done) {
                return r;
            }
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_recipe_stops_at_its_limit() {
    let lab = lab().await;
    let many = Fake::new(&[Say::Names(
        "a.example.com\nb.example.com\nc.example.com\nd.example.com",
    )]);
    let one = Fake::new(&[Say::Names("z.example.com")]);
    let next = Fake::new(&[Say::Names("more.example.com")]);
    for (id, fake) in [("many", &many), ("one", &one), ("next", &next)] {
        lab.library.add(id, fake, |_| ());
    }
    let run = lab.recipe(&[(&["many", "one"], 1), (&["next"], 2)]);
    let r = lab.recipe_end(run).await;
    assert_eq!((r.step, r.steps, r.lookups, r.left), (2, 2, 4, 3));
    assert_eq!(r.problem, None);
    assert_eq!(next.times().len(), 2);

    // Both sources got their turn, and every lookup refers to the recipe.
    let list = lab.engine.jobs(0, Duration::ZERO).await;
    assert!(list.jobs.iter().all(|j| j.recipe == Some(run)));
    let case = lab.engine.case().unwrap();
    let asked: Vec<_> = list
        .jobs
        .iter()
        .filter(|j| j.source == "next")
        .map(|j| case.rows(&[j.entity]).unwrap()[0].value.clone())
        .collect();
    assert!(asked.contains(&"z.example.com".to_owned()), "{asked:?}");
}

#[tokio::test(start_paused = true)]
async fn a_recipe_ends_early_when_a_step_finds_nothing_or_fails() {
    let lab = lab().await;
    let next = Fake::new(&[Say::Names("a.example.com")]);
    lab.library.add("next", &next, |_| ());
    for say in [Say::Names(""), Say::Fail(P::BadKey), Say::Panic] {
        lab.library.add("first", &Fake::new(&[say]), |s| {
            s.limits.keep_replies = Duration::ZERO
        });
        let r = lab
            .recipe_end(lab.recipe(&[(&["first"], 1), (&["next"], 9)]))
            .await;
        assert_eq!((r.step, r.lookups, r.problem), (1, 1, None));
    }
    // Deleted sources are skipped.
    lab.library
        .add("first", &Fake::new(&[Say::Names("a.example.com")]), |_| ());
    let run = lab.recipe(&[(&["gone", "first"], 1), (&["next"], 9)]);
    let r = lab.recipe_end(run).await;
    assert_eq!((r.step, r.lookups), (2, 2));
}

#[tokio::test(start_paused = true)]
async fn a_recipe_can_be_stopped_at_any_time() {
    let lab = lab().await;
    let next = Fake::new(&[Say::Names("a.example.com")]);
    lab.library.add("next", &next, |_| ());
    lab.library
        .add("first", &Fake::new(&[Say::Names("a.example.com")]), |_| ());
    lab.library.add("slow", &Fake::new(&[Say::Hang]), |_| ());
    let run = lab.recipe(&[(&["first", "slow"], 1), (&["next"], 9)]);
    sleep(SECOND).await;
    let start = Instant::now();
    lab.engine.cancel_recipe(run).unwrap();
    let r = lab.recipe_end(run).await;
    assert_eq!((r.step, r.problem), (1, Some(P::Cancelled)));
    assert!(start.elapsed() < SECOND);
    assert!(next.times().is_empty());
    assert_eq!(lab.names(), 2, "what was found stays");

    let run = lab.recipe(&[(&["slow"], 1), (&["next"], 9)]);
    sleep(SECOND).await;
    lab.engine.close_case().await.unwrap();
    assert!(lab.engine.jobs(0, Duration::ZERO).await.recipes.is_empty());
    assert!(matches!(lab.engine.cancel_recipe(run), Err(CaseError::NotFound)));
    assert!(next.times().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_recipe_does_not_go_on_from_what_many_use() {
    let lab = lab().await;
    let first = Fake::new(&[Say::Names("shared.example.com\nown.example.com")]);
    let next = Fake::new(&[Say::Names("a.example.com")]);
    lab.library.add("first", &first, |_| ());
    lab.library.add("next", &next, |_| ());
    let many = lab
        .engine
        .add_entity(T::DOMAIN, "shared.example.com", None)
        .unwrap()
        .entities[0];
    // The start entity may be shared infrastructure.
    for id in [many, lab.input] {
        lab.engine
            .add_property(
                id,
                osint_model::USED_BY_MANY,
                "yes",
                Confidence::Confirmed,
                osint_model::Period::default(),
            )
            .unwrap();
    }
    let r = lab
        .recipe_end(lab.recipe(&[(&["first"], 1), (&["next"], 9)]))
        .await;
    assert_eq!((r.lookups, r.shared, r.left), (2, 1, 0));
    assert_eq!(next.times().len(), 1);
}
