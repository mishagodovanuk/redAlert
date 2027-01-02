use super::{
    CacheKey, Context, Reply, ReplyCache, Source, SourceError, Sources,
    context::{Progress, lock},
    gate::{Gate, Gates, Quota},
    numbers::{self, Lookup, SourceNumbers},
    recipe::{RecipeRunId, RecipeStatus, RecipeWork, Step},
    sink::{Kept, RunSink, Sink, TestReport, TestSink},
};
use crate::{Batch, Case, CaseError, Clock, RunStart, library::Access};
use osint_model::{AskedWith, Confidence, Entity, EntityId, Outcome, Problem, RunId};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fmt,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};
use tokio::{
    sync::watch,
    task::spawn_blocking,
    time::{sleep, timeout},
};
use tokio_util::sync::CancellationToken;

/// Finished jobs kept in memory. The case has the full history.
const FINISHED_KEPT: usize = 1000;
const RECIPES_KEPT: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, type = "number"))]
pub struct JobId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum JobState {
    Waiting,
    Running,
    Done,
}

/// State of a lookup. Always complete, not a delta, so missed updates are harmless.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct JobStatus {
    pub job: JobId,
    pub recipe: Option<RecipeRunId>,
    pub entity: EntityId,
    pub source: String,
    pub source_name: String,
    /// Number it uses, if it isn't the one of the entity.
    pub number: Option<String>,
    pub instead_of: Option<String>,
    pub state: JobState,
    pub run: Option<RunId>,
    pub results: u32,
    pub new_claims: u32,
    pub outcome: Option<Outcome>,
    pub problem: Option<Problem>,
    /// Context of the problem, e.g. a host or status code.
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct JobList {
    /// Pass to the next call to get only newer changes.
    pub version: u64,
    pub jobs: Vec<JobStatus>,
    pub recipes: Vec<RecipeStatus>,
    /// Pages waiting in the inbox. A new one also bumps the version.
    pub waiting_pages: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunOptions {
    /// Result limit. The source's own limit still applies.
    pub limit: Option<u32>,
    /// Bypass the cache.
    pub fresh: bool,
    pub params: BTreeMap<String, String>,
    /// Only this number, with its register. By default every one that fits.
    pub number: Option<String>,
}

struct Job {
    status: JobStatus,
    version: u64,
    case: u64,
    stop: CancellationToken,
}

struct RecipeRun {
    status: RecipeStatus,
    version: u64,
    case: u64,
    stop: CancellationToken,
}

#[derive(Default)]
struct Jobs {
    all: BTreeMap<JobId, Job>,
    recipes: BTreeMap<RecipeRunId, RecipeRun>,
    last: u64,
}

/// State shared by all jobs.
pub(crate) struct Runs {
    sources: Option<Box<dyn Sources>>,
    cache: Option<Arc<dyn ReplyCache>>,
    clock: Arc<dyn Clock>,
    access: Arc<Access>,
    gates: Gates,
    jobs: Mutex<Jobs>,
    version: watch::Sender<u64>,
}

impl fmt::Debug for Runs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Runs").finish_non_exhaustive()
    }
}

struct OnlyRead(Arc<dyn ReplyCache>);

impl ReplyCache for OnlyRead {
    fn get(&self, key: &CacheKey, now: i64) -> Option<Reply> {
        self.0.get(key, now)
    }
    fn put(&self, _: &CacheKey, _: &Reply, _: Duration) {}
    fn clear(&self) -> Result<(), CaseError> {
        self.0.clear()
    }
}

struct Work {
    runs: Arc<Runs>,
    job: JobId,
    case: Arc<dyn Case>,
    /// The entity itself, or the one merged into it that has the number.
    id: EntityId,
    input: Entity,
    with: Option<AskedWith>,
    /// Known before anybody is asked.
    problem: Option<Problem>,
    options: RunOptions,
    stop: CancellationToken,
}

type End = (Outcome, Option<SourceError>);

fn not_checked(p: impl Into<SourceError>) -> End {
    (Outcome::CouldNotCheck, Some(p.into()))
}

fn end(result: Result<(), SourceError>, any: bool) -> End {
    match (result, any) {
        (Ok(()), true) => (Outcome::Found, None),
        (Ok(()), false) => (Outcome::NothingFound, None),
        (Err(e), true) => (Outcome::PartlyDone, Some(e)),
        (Err(e), false) => (Outcome::CouldNotCheck, Some(e)),
    }
}

impl Runs {
    pub fn new(
        sources: Option<Box<dyn Sources>>,
        cache: Option<Arc<dyn ReplyCache>>,
        clock: Arc<dyn Clock>,
        access: Access,
    ) -> Self {
        Self {
            sources,
            cache,
            gates: Gates::new(Arc::clone(&clock), access.library.clone()),
            clock,
            access: Arc::new(access),
            jobs: Mutex::default(),
            version: watch::Sender::new(0),
        }
    }

    fn jobs(&self) -> MutexGuard<'_, Jobs> {
        self.jobs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reply cache. Read-only for protected cases.
    fn cache_for(&self, quiet: bool) -> Option<Arc<dyn ReplyCache>> {
        let cache = self.cache.clone()?;
        Some(if quiet { Arc::new(OnlyRead(cache)) } else { cache })
    }

    /// Clears the reply cache, including writes in progress.
    pub async fn forget_replies(&self) -> Result<(), CaseError> {
        let Some(cache) = &self.cache else {
            return Ok(());
        };
        for _ in 0..100 {
            if Arc::strong_count(cache) == 1 {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
        cache.clear()
    }

    fn gate(&self, source: &Source) -> Arc<Gate> {
        let key = self.access.sent(source);
        self.gates.of(&source.id, &source.limits, key.as_ref())
    }

    fn source(&self, id: &str) -> Option<Source> {
        self.sources.as_ref()?.source(id)
    }

    /// Queues a lookup, one job per number. `case` is the serial of the open case, used to stop its jobs.
    ///
    /// Must be called within a Tokio runtime.
    pub fn start(
        self: &Arc<Self>,
        case: (u64, Arc<dyn Case>),
        source: &str,
        entity: EntityId,
        options: &RunOptions,
    ) -> Result<Vec<JobId>, CaseError> {
        self.queue(case, source, entity, options, None)
    }

    /// Like [`Runs::start`]. `part` is the recipe it belongs to, with its cancel token.
    pub(super) fn queue(
        self: &Arc<Self>,
        case: (u64, Arc<dyn Case>),
        source: &str,
        entity: EntityId,
        options: &RunOptions,
        part: Option<(RecipeRunId, &CancellationToken)>,
    ) -> Result<Vec<JobId>, CaseError> {
        let source = self.source(source).ok_or(CaseError::NotFound)?;
        let (case_number, case) = case;
        if case.is_read_only() {
            return Err(CaseError::ReadOnly);
        }
        let row = case.entity(entity)?.entity;
        if !source.inputs.contains(&row.kind) || options.limit == Some(0) {
            return Err(CaseError::NotAllowed);
        }
        let lookups = numbers::lookups(&*case, &*source.runner, &row, options.number.as_deref())?;
        let case = (case_number, case);
        let each = lookups
            .into_iter()
            .map(|l| self.queue_one(&case, &source, row.id, l, options, part));
        Ok(each.collect())
    }

    fn queue_one(
        self: &Arc<Self>,
        (case_number, case): &(u64, Arc<dyn Case>),
        source: &Source,
        entity: EntityId,
        lookup: Lookup,
        options: &RunOptions,
        part: Option<(RecipeRunId, &CancellationToken)>,
    ) -> JobId {
        let stop = part.map_or_else(CancellationToken::new, |p| p.1.child_token());
        let job = {
            let mut jobs = self.jobs();
            jobs.last += 1;
            let job = JobId(jobs.last);
            let status = JobStatus {
                job,
                recipe: part.map(|p| p.0),
                entity,
                source: source.id.clone(),
                source_name: source.name.clone(),
                number: lookup.with.as_ref().map(|w| w.number.clone()),
                instead_of: None,
                state: JobState::Waiting,
                run: None,
                results: 0,
                new_claims: 0,
                outcome: None,
                problem: None,
                detail: None,
            };
            let entry = Job {
                status,
                version: 0,
                case: *case_number,
                stop: stop.clone(),
            };
            jobs.all.insert(job, entry);
            job
        };
        self.update(job, |_| ());
        let work = Work {
            runs: Arc::clone(self),
            job,
            case: Arc::clone(case),
            id: lookup.input,
            input: lookup.entity,
            with: lookup.with,
            problem: lookup.problem,
            options: options.clone(),
            stop,
        };
        tokio::spawn(work.go(source.clone()));
        job
    }

    /// Numbers a source would use for an entity. `None` if numbers make no difference.
    pub fn numbers(
        &self,
        case: &dyn Case,
        source: &str,
        entity: EntityId,
    ) -> Result<Option<SourceNumbers>, CaseError> {
        let Some(source) = self.source(source) else {
            return Ok(None);
        };
        let row = case.entity(entity)?.entity;
        if !source.inputs.contains(&row.kind) {
            return Ok(None);
        }
        numbers::numbers(case, &source, &row)
    }

    fn update(&self, job: JobId, change: impl FnOnce(&mut JobStatus)) {
        let mut jobs = self.jobs();
        // Bump under the lock, so a version is never visible without its change.
        let version = *self.version.borrow() + 1;
        if let Some(j) = jobs.all.get_mut(&job) {
            change(&mut j.status);
            j.version = version;
        }
        let done: Vec<JobId> = jobs
            .all
            .values()
            .filter(|j| j.status.state == JobState::Done)
            // The recipe still needs the results.
            .filter(|j| {
                let recipe = j.status.recipe.and_then(|r| jobs.recipes.get(&r));
                recipe.is_none_or(|r| r.status.state == JobState::Done)
            })
            .map(|j| j.status.job)
            .collect();
        for old in done.iter().take(done.len().saturating_sub(FINISHED_KEPT)) {
            jobs.all.remove(old);
        }
        self.version.send_replace(version);
    }

    /// Jobs changed after `after`. Waits up to `wait` if there are none.
    pub async fn changed(&self, after: u64, wait: Duration) -> JobList {
        let mut version = self.version.subscribe();
        // The sender lives as long as `self`, so only the timeout can fail.
        let _ = timeout(wait, version.wait_for(|v| *v > after)).await;
        let jobs = self.jobs();
        JobList {
            version: *self.version.borrow(),
            jobs: jobs
                .all
                .values()
                .filter(|j| j.version > after)
                .map(|j| j.status.clone())
                .collect(),
            recipes: jobs
                .recipes
                .values()
                .filter(|r| r.version > after)
                .map(|r| r.status.clone())
                .collect(),
            waiting_pages: 0,
        }
    }

    pub fn wake(&self) {
        let _jobs = self.jobs();
        self.version.send_modify(|v| *v += 1);
    }

    /// Waits for a job to finish or for the timeout.
    pub async fn ended(&self, job: JobId, wait: Duration) -> Result<JobStatus, CaseError> {
        let find = || self.jobs().all.get(&job).map(|j| j.status.clone());
        let done = async {
            let mut version = self.version.subscribe();
            // Not `wait_for`: it locks the version before the jobs, and `update` does the reverse (deadlock).
            while find().is_some_and(|j| j.state != JobState::Done) && version.changed().await.is_ok() {}
        };
        let _ = timeout(wait, done).await;
        find().ok_or(CaseError::NotFound)
    }

    /// Starts a recipe. Must be called within a Tokio runtime.
    pub fn start_recipe(
        self: &Arc<Self>,
        case: (u64, Arc<dyn Case>),
        name: &str,
        steps: Vec<Step>,
        entities: Vec<EntityId>,
        options: RunOptions,
    ) -> Result<RecipeRunId, CaseError> {
        let (case_number, case) = case;
        if case.is_read_only() {
            return Err(CaseError::ReadOnly);
        }
        if steps.is_empty() || entities.is_empty() {
            return Err(CaseError::NotAllowed);
        }
        let stop = CancellationToken::new();
        let run = {
            let mut jobs = self.jobs();
            jobs.last += 1;
            let run = RecipeRunId(jobs.last);
            let entry = RecipeRun {
                status: RecipeStatus {
                    run,
                    name: name.to_owned(),
                    state: JobState::Running,
                    step: 1,
                    steps: u32::try_from(steps.len()).unwrap_or(u32::MAX),
                    lookups: 0,
                    left: 0,
                    shared: 0,
                    problem: None,
                },
                version: 0,
                case: case_number,
                stop: stop.clone(),
            };
            jobs.recipes.insert(run, entry);
            run
        };
        self.update_recipe(run, |_| ());
        let work = RecipeWork {
            runs: Arc::clone(self),
            run,
            case_number,
            case,
            steps,
            options,
            stop,
        };
        tokio::spawn(work.go(entities));
        Ok(run)
    }

    pub(super) fn update_recipe(&self, run: RecipeRunId, change: impl FnOnce(&mut RecipeStatus)) {
        let mut jobs = self.jobs();
        let version = *self.version.borrow() + 1;
        if let Some(r) = jobs.recipes.get_mut(&run) {
            change(&mut r.status);
            r.version = version;
        }
        let done = |r: &&RecipeRun| r.status.state == JobState::Done;
        let done: Vec<_> = jobs.recipes.values().filter(done).map(|r| r.status.run).collect();
        for old in done.iter().take(done.len().saturating_sub(RECIPES_KEPT)) {
            jobs.recipes.remove(old);
        }
        self.version.send_replace(version);
    }

    pub fn cancel_recipe(&self, run: RecipeRunId) -> Result<(), CaseError> {
        let jobs = self.jobs();
        jobs.recipes.get(&run).ok_or(CaseError::NotFound)?.stop.cancel();
        Ok(())
    }

    pub(super) async fn done(&self, job: JobId) {
        let mut version = self.version.subscribe();
        let running = || {
            let jobs = self.jobs();
            jobs.all
                .get(&job)
                .is_some_and(|j| j.status.state != JobState::Done)
        };
        while running() && version.changed().await.is_ok() {}
    }

    /// Run id of a job, once it has one.
    pub(super) fn run_of(&self, job: JobId) -> Option<RunId> {
        self.jobs().all.get(&job)?.status.run
    }

    /// Test run without a case. Nothing is saved or retried.
    ///
    /// `quiet` is set while a protected case is open.
    pub async fn test(
        &self,
        mut source: Source,
        input: Entity,
        options: RunOptions,
        quiet: bool,
    ) -> TestReport {
        source.limits.retries = 0; // the user is watching and can press the button again
        let gate = self.gate(&source);
        let sink = Arc::new(TestSink::default());
        let limit = options.limit.unwrap_or(u32::MAX).min(source.limits.results.get());
        let progress = Arc::new(Mutex::new(Progress::default()));
        let runner = Arc::clone(&source.runner);
        let context = Context {
            source: Arc::new(source),
            gate,
            cache: self.cache_for(quiet),
            clock: Arc::clone(&self.clock),
            access: Arc::clone(&self.access),
            sink: Arc::clone(&sink) as Arc<dyn Sink>,
            test: Some(Arc::clone(&sink)),
            choosing: false,
            input: input.clone(),
            asked: None,
            params: options.params,
            said: Vec::new(),
            fresh: true,
            limit: usize::try_from(limit).unwrap_or(usize::MAX),
            progress,
            saved: Box::new(|_, _| ()),
        };
        // Own task, so a parser panic only fails this test. Aborted with the caller.
        let mut task = tokio::task::JoinSet::new();
        task.spawn(async move { runner.run(&input, &context).await });
        let result = match task.join_next().await {
            Some(Ok(r)) => r,
            _ => Err(Problem::BadReply.into()),
        };
        let found = std::mem::take(&mut *sink.found.lock().unwrap_or_else(PoisonError::into_inner));
        let replies = std::mem::take(&mut *sink.replies.lock().unwrap_or_else(PoisonError::into_inner));
        let (outcome, error) = end(result, !found.is_empty());
        TestReport {
            outcome,
            problem: error.as_ref().map(|e| e.problem),
            detail: error.and_then(|e| e.detail),
            found,
            replies,
        }
    }

    /// Name search. The caller holds the result.
    pub(crate) async fn candidates(
        &self,
        source: &str,
        (id, input): (EntityId, Entity),
        options: RunOptions,
        quiet: bool,
    ) -> Result<(RunStart, Vec<Batch>, End), CaseError> {
        let source = self.source(source).ok_or(CaseError::NotFound)?;
        if !source.inputs.contains(input.kind()) || !source.runner.finds_candidates() {
            return Err(CaseError::NotAllowed);
        }
        let start = RunStart {
            source: source.id.clone(),
            source_name: source.name.clone(),
            revision: source.revision,
            origin: source.origin.clone(),
            input: id,
            asked_with: None,
        };
        let sink = Arc::new(Kept::default());
        let limit = options.limit.unwrap_or(u32::MAX).min(source.limits.results.get());
        let runner = Arc::clone(&source.runner);
        let context = Context {
            gate: self.gate(&source),
            source: Arc::new(source),
            cache: self.cache_for(quiet),
            clock: Arc::clone(&self.clock),
            access: Arc::clone(&self.access),
            sink: Arc::clone(&sink) as Arc<dyn Sink>,
            test: None,
            choosing: true,
            input: input.clone(),
            asked: None,
            params: options.params,
            said: Vec::new(),
            fresh: options.fresh,
            limit: usize::try_from(limit).unwrap_or(usize::MAX),
            progress: Arc::default(),
            saved: Box::new(|_, _| ()),
        };
        // Own task, as in `test`.
        let mut task = tokio::task::JoinSet::new();
        task.spawn(async move { runner.run(&input, &context).await });
        let result = match task.join_next().await {
            Some(Ok(r)) => r,
            _ => Err(Problem::BadReply.into()),
        };
        let batches = std::mem::take(&mut *sink.0.lock().unwrap_or_else(PoisonError::into_inner));
        let end = end(result, !batches.is_empty());
        Ok((start, batches, end))
    }

    pub(crate) async fn update_list(&self, source: Source, quiet: bool) -> Result<(), SourceError> {
        let about = Entity::new(osint_model::EntityType::URL, "https://list.invalid/")
            .map_err(|_| Problem::NotAccepted)?;
        let runner = Arc::clone(&source.runner);
        let context = Context {
            gate: self.gate(&source),
            source: Arc::new(source),
            cache: self.cache_for(quiet),
            clock: Arc::clone(&self.clock),
            access: Arc::clone(&self.access),
            sink: Arc::new(Kept::default()) as Arc<dyn Sink>,
            test: None,
            choosing: false,
            input: about,
            asked: None,
            params: BTreeMap::new(),
            said: Vec::new(),
            fresh: true,
            limit: 0,
            progress: Arc::default(),
            saved: Box::new(|_, _| ()),
        };
        let mut task = tokio::task::JoinSet::new();
        task.spawn(async move { runner.update_list(&context).await });
        match task.join_next().await {
            Some(Ok(r)) => r,
            _ => Err(Problem::BadReply.into()),
        }
    }

    pub async fn quotas(&self, sources: &[String]) -> Vec<Quota> {
        let mut quotas = Vec::with_capacity(sources.len());
        let listed = self.access.library.as_ref().and_then(|l| l.list(false).ok());
        let all = listed.unwrap_or_default();
        for source in sources.iter().filter_map(|id| self.source(id)) {
            let mut quota = self.gate(&source).quota().await;
            quota.shared_with = quota
                .key
                .as_ref()
                .map(|key| {
                    let others = all.iter().filter(|s| s.enabled && s.id != source.id);
                    let others = others.filter(|s| s.credential.as_ref() == Some(key));
                    others.map(|s| s.name.clone()).collect()
                })
                .unwrap_or_default();
            quotas.push(quota);
        }
        quotas
    }

    pub fn cancel(&self, job: JobId) -> Result<(), CaseError> {
        let jobs = self.jobs();
        jobs.all.get(&job).ok_or(CaseError::NotFound)?.stop.cancel();
        Ok(())
    }

    /// Cancels all jobs of a case, waits for pending writes and removes the jobs.
    pub async fn end_all(&self, case: u64) {
        let mut version = self.version.subscribe();
        {
            let jobs = self.jobs();
            // Recipes first, so they don't queue more lookups.
            for r in jobs.recipes.values().filter(|r| r.case == case) {
                r.stop.cancel();
            }
            for j in jobs.all.values().filter(|j| j.case == case) {
                j.stop.cancel();
            }
        }
        loop {
            // Mark as seen before checking, so a change in between wakes us up.
            version.borrow_and_update();
            {
                let mut jobs = self.jobs();
                let mut own = jobs.all.values().filter(|j| j.case == case);
                let mut recipes = jobs.recipes.values().filter(|r| r.case == case);
                if own.all(|j| j.status.state == JobState::Done)
                    && recipes.all(|r| r.status.state == JobState::Done)
                {
                    jobs.all.retain(|_, j| j.case != case);
                    jobs.recipes.retain(|_, r| r.case != case);
                    return;
                }
            }
            if version.changed().await.is_err() {
                return;
            }
        }
    }
}

/// Runs a blocking case operation off the async threads.
pub(super) async fn on_thread<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, CaseError> + Send + 'static,
) -> Result<T, CaseError> {
    let done = spawn_blocking(work).await;
    done.unwrap_or_else(|e| Err(CaseError::Storage(Box::new(e))))
}

impl Work {
    async fn go(self, source: Source) {
        let fallback = source.fallback.clone();
        let source = Arc::new(source);
        let mut end = self.attempt(Arc::clone(&source)).await;
        // Use the fallback only for outages. Bad keys and broken records need the user.
        let down = end.0 == Outcome::CouldNotCheck
            && matches!(
                end.1.as_ref().map(|e| e.problem),
                Some(Problem::Unavailable | Problem::TimedOut | Problem::RateLimited)
            );
        let other = fallback
            .filter(|id| down && *id != source.id)
            .and_then(|id| self.runs.source(&id))
            .filter(|s| s.inputs.contains(self.input.kind()))
            // The user agreed to the exposure of the first source, so the fallback must not be more visible.
            .filter(|s| s.as_quiet_as(&source, self.input.kind()));
        if let Some(other) = other {
            self.runs.update(self.job, |s| {
                s.source.clone_from(&other.id);
                s.source_name.clone_from(&other.name);
                s.instead_of = Some(source.name.clone());
                s.state = JobState::Waiting;
                s.run = None;
            });
            end = self.attempt(Arc::new(other)).await;
        }
        self.runs.update(self.job, |s| {
            s.state = JobState::Done;
            s.outcome = Some(end.0);
            s.problem = end.1.as_ref().map(|e| e.problem);
            s.detail = end.1.and_then(|e| e.detail);
        });
    }

    fn asked(&self) -> Option<(Entity, Confidence)> {
        let with = self.with.as_ref().filter(|w| w.is_stated())?;
        let entity = numbers::official(self.input.kind(), self.input.display(), &with.number)?;
        Some((entity, with.confidence))
    }

    /// One attempt with one source, up to its recorded result.
    async fn attempt(&self, source: Arc<Source>) -> End {
        let gate = self.runs.gate(&source);
        let turn = self
            .stop
            .run_until_cancelled(Arc::clone(&gate.lookups).acquire_owned())
            .await;
        let Some(Ok(_turn)) = turn else {
            return not_checked(Problem::Cancelled);
        };
        let start = RunStart {
            source: source.id.clone(),
            source_name: source.name.clone(),
            revision: source.revision,
            origin: source.origin.clone(),
            input: self.id,
            asked_with: self.with.clone(),
        };
        let case = Arc::clone(&self.case);
        // Parameters are optional.
        let begin = move || {
            let said = case.entity(start.input).map(|d| d.claims).unwrap_or_default();
            let said = said
                .into_iter()
                .filter_map(|c| Some((c.property?, c.value?, c.confidence)));
            // The user joined these, so their names are sure.
            let joined = case.merged()?.into_iter().filter(|m| m.into == start.input);
            let said = said.chain(joined.map(|m| ("name".to_owned(), m.display, Confidence::Confirmed)));
            Ok::<_, CaseError>((case.start_run(&start)?, said.collect()))
        };
        let Ok(Ok((run, said))) = spawn_blocking(begin).await else {
            return not_checked(Problem::NotSaved);
        };
        self.runs.update(self.job, |s| {
            s.state = JobState::Running;
            s.run = Some(run);
        });
        let most = source.limits.results.get();
        let limit = self.options.limit.map_or(most, |n| n.min(most));
        let progress = Arc::new(Mutex::new(Progress::default()));
        let (runs, job) = (Arc::clone(&self.runs), self.job);
        let runner = Arc::clone(&source.runner);
        let context = Context {
            source,
            gate,
            cache: self.runs.cache_for(self.case.is_protected()),
            clock: Arc::clone(&self.runs.clock),
            access: Arc::clone(&self.runs.access),
            sink: Arc::new(RunSink {
                case: Arc::clone(&self.case),
                run,
            }),
            test: None,
            choosing: false,
            input: self.input.clone(),
            asked: self.asked(),
            params: self.options.params.clone(),
            said,
            fresh: self.options.fresh,
            limit: usize::try_from(limit).unwrap_or(usize::MAX),
            progress: Arc::clone(&progress),
            saved: Box::new(move |results, new| {
                runs.update(job, |s| {
                    s.results = u32::try_from(results).unwrap_or(u32::MAX);
                    s.new_claims = s.new_claims.saturating_add(new);
                });
            }),
        };
        if let Some(p) = self.problem {
            return self.close(run, &progress, Err(p.into())).await;
        }
        let (input, stop) = (self.input.clone(), self.stop.clone());
        // Own task, so a parser panic only fails this run.
        let task =
            tokio::spawn(async move { stop.run_until_cancelled(runner.run(&input, &context)).await }).await;
        let result = match task {
            Ok(Some(r)) => r,
            Ok(None) => Err(SourceError::from(Problem::Cancelled)),
            Err(_) => Err(Problem::BadReply.into()),
        };
        self.close(run, &progress, result).await
    }

    async fn close(
        &self,
        run: RunId,
        progress: &Arc<Mutex<Progress>>,
        result: Result<(), SourceError>,
    ) -> End {
        let (case, progress) = (Arc::clone(&self.case), Arc::clone(progress));
        let closed = spawn_blocking(move || {
            let mut progress = lock(&progress);
            progress.closed = true;
            // Use the number actually saved. A batch in flight may have been dropped.
            let any = case.has_results(run).map_err(|_| Problem::NotSaved)?;
            let end = end(result, any);
            case.finish_run(run, end.0, end.1.as_ref().map(|e| e.problem))
                .map_err(|_| Problem::NotSaved)?;
            Ok::<_, Problem>(end)
        });
        match closed.await {
            Ok(Ok(end)) => end,
            Ok(Err(p)) => not_checked(p),
            Err(_) => not_checked(Problem::NotSaved),
        }
    }
}
