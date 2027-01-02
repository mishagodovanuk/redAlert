//! Use cases, scheduler, result mapping and the ports implemented by the adapters.
//!
//! The engine is independent of the UI, the database and the HTTP stack.

mod accounts;
mod blackout;
mod candidates;
mod capture;
mod case;
mod changes;
pub mod date;
mod exchange;
mod files;
mod graph_files;
mod graph_out;
mod inbox;
mod insights;
mod labels;
mod library;
mod lists;
pub mod names;
mod network;
mod ownership;
mod page;
mod paths;
mod places;
mod recipes;
mod releases;
mod report;
mod run;
mod same;
mod scripts;
mod secret;
mod sources;
mod table;
mod tiles;
mod timeline;
mod updates;

pub use accounts::{AccountPair, Tied};
pub use candidates::{Batch, Candidate, Candidates, Choice};
pub use capture::{
    CaptureContent, CaptureKept, CapturePicture, NewCapture, Part, PictureFormat, capture_proof,
    look_at_picture, picture_to_show,
};
pub use case::{
    BackupRow, Case, CaseDetails, CaseError, CaseFiles, CaseInfo, CaseSummary, ChangeKind, Clock, Position,
    RunStart, Saved, SystemClock,
};
pub use changes::{About, Difference, Named, RunChanges, RunClaim, Said, compare_runs, run_history};
pub use exchange::{
    ApartData, CaptureData, CaseData, ClaimData, DismissalData, EntityData, ExportOptions, GraphData,
    LinkData, MOST_REPLIES, MergeData, NoteData, ReplyData, RunData,
};
pub use files::{
    Block, Detail, FileDetail, FileFact, FileFacts, FileKept, FileNote, FilePart, FileRead, FileReader,
    LARGEST_FILE, MOST_DETAILS, MOST_PARTS,
};
pub use graph_files::{
    Arranged, GRAPH_SOURCE, GraphEdge, GraphFacts, GraphItem, GraphKept, GraphRead, GraphSaved, GraphText,
    GraphTrouble, MOST_GRAPH_ITEMS, MOST_GRAPH_LINKS, Misfit,
};
pub use graph_out::export_graph;
pub use inbox::{
    Browser, BrowserLinks, BrowserRow, BrowserState, NotTaken, WaitingContent, WaitingId, WaitingPage,
};
pub use insights::{Dismissal, Insight, Insights, RuleRow, RuleVersion, Thing, insights};
pub use labels::{Label, LabelBy};
pub use library::{
    AllowedScript, Credential, Draft, Kinds, Library, LibraryError, LogOf, PastRequests, Preview,
    RevisionRow, SecretStore, SourceEntry, SourceRow, origin, origin_for_key,
};
pub use lists::ListState;
pub use network::{Dns, DnsAnswer, Http, HttpReply, HttpRequest, Network, Route, is_local_name, is_public};
pub use osint_model::Language;
/// Re-exported because it is part of [`SourceError`].
pub use osint_model::Problem;
use osint_model::{
    Confidence, Entity, EntityId, EntityType, Finding, Found, Identity, InvalidValue, Period, Property,
    with_derived,
};
pub use ownership::{Held, Ownership, Tie, ownership};
pub use page::{PageEntity, PageRead, PageResult, page_address};
pub use paths::{
    Connections, Group, KeyEntity, MOST_STEPS, PathScope, Step, StepLink, Structure, Way, connections,
    structure,
};
pub use places::{Place, Places, Point, Precision, Stated, places};
pub use recipes::{LeftOut, LeftOutBecause, RecipePlan, RecipeRow, RecipeVersion, StepPlan, StepSource};
pub use releases::{Release, Releases};
pub use report::{
    Basis, Citable, Cited, Conclusion, DrawnEntity, DrawnGraph, DrawnLink, DrawnPlace, Exhibit, HiddenFact,
    ListedRun, MOST_DRAWN, Odds, OwnText, Renumber, Report, ReportBuilt, ReportItem, ReportView,
    ShownCapture, ShownClaim, ShownConclusion, ShownEvidence, ShownName, ShownRun, ShownSource, Standing,
    build_report, citable,
};
use run::Runs;
pub use run::{
    Allowance, CacheKey, Context, JobId, JobList, JobState, JobStatus, KnownNumber, Limits, ListEntry,
    ListInfo, ListStore, Pending, Quota, RecipeRunId, RecipeStatus, Reply, ReplyCache, RunOptions, Runner,
    Source, SourceError, SourceNumbers, Sources, Span, TakeEntry, TestFinding, TestReply, TestReport,
};
pub use same::{Apart, Merged, SamePair, SamePairs, same_pairs};
pub use scripts::{
    Consent, ScriptEnd, ScriptFacts, ScriptHost, ScriptJob, ScriptLook, ScriptTemplate, ScriptTrouble,
    TemplateAnswer, TemplateTrouble, WrittenTemplate,
};
pub use secret::Secret;
use std::sync::{
    Arc, Mutex, MutexGuard, PoisonError,
    atomic::{AtomicU64, Ordering},
};
use std::time::Duration;
pub use table::{
    BadRow, Column, Entry, RowFlaw, Separator, Table, TablePlan, TablePreview, TableSaved, export_table,
    preview_table,
};
use tiles::Tiles;
pub use tiles::{OnlineMap, Tile, TileAt};
pub use timeline::{Dated, Timeline, timeline};
pub use updates::{
    FieldChange, HandedOut, LARGEST_PACK, Offer, OfferKind, OfferOf, Pack, Picks, Take, Taken, Updates,
};

struct Open {
    name: String,
    /// Unique per opened case, even if the same case is opened twice.
    number: u64,
    case: Arc<dyn Case>,
}

/// Adapters injected by the shell. Features without their port are unavailable.
#[derive(Default)]
pub struct Ports {
    pub cases: Option<Box<dyn CaseFiles>>,
    /// Runnable sources, by default the enabled ones of the library.
    pub sources: Option<Box<dyn Sources>>,
    pub library: Option<Arc<dyn Library>>,
    pub kinds: Option<Arc<dyn Kinds>>,
    pub secrets: Option<Arc<dyn SecretStore>>,
    pub network: Option<Arc<dyn Network>>,
    /// Only for pack updates and map tiles. Sources use the client of their kind.
    pub http: Option<Arc<dyn Http>>,
    pub cache: Option<Arc<dyn ReplyCache>>,
    /// Separate from the reply cache, because it is cleared at other times.
    pub map_cache: Option<Arc<dyn ReplyCache>>,
    pub reader: Option<Arc<dyn FileReader>>,
    pub scripts: Option<Arc<dyn ScriptHost>>,
    pub consent: Option<Arc<dyn Consent>>,
    pub browsers: Option<Arc<dyn BrowserLinks>>,
    /// Defaults to the system clock.
    pub clock: Option<Arc<dyn Clock>>,
}

impl std::fmt::Debug for Ports {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ports").finish_non_exhaustive()
    }
}

/// Application core, used by shells through `osint-api`. Holds at most one open case.
pub struct Engine {
    files: Option<Box<dyn CaseFiles>>,
    library: Option<Arc<dyn Library>>,
    kinds: Option<Arc<dyn Kinds>>,
    secrets: Option<Arc<dyn SecretStore>>,
    network: Option<Arc<dyn Network>>,
    http: Option<Arc<dyn Http>>,
    clock: Arc<dyn Clock>,
    open: Mutex<Option<Open>>,
    /// Serialises changes to the open case.
    changing: tokio::sync::Mutex<()>,
    counter: AtomicU64,
    runs: Arc<Runs>,
    tiles: Arc<Tiles>,
    held: Mutex<Option<candidates::Held>>,
    reader: Option<Arc<dyn FileReader>>,
    scripts: Option<Arc<dyn ScriptHost>>,
    consent: Option<Arc<dyn Consent>>,
    /// Held while the user is asked.
    asking: tokio::sync::Mutex<()>,
    held_file: Mutex<Option<files::HeldFile>>,
    held_graph: Mutex<Option<graph_files::HeldGraph>>,
    browsers: Option<Arc<dyn BrowserLinks>>,
    inbox: Mutex<inbox::Inbox>,
}

impl Default for Engine {
    /// Engine without ports, for tests and for reading the version.
    fn default() -> Self {
        Self::new(Ports::default())
    }
}

impl std::fmt::Debug for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Engine").finish_non_exhaustive()
    }
}

impl Engine {
    #[must_use]
    pub fn new(ports: Ports) -> Self {
        let clock = ports.clock.unwrap_or_else(|| Arc::new(SystemClock));
        let access = library::Access {
            library: ports.library.clone(),
            secrets: ports.secrets.clone(),
            scripts: ports.scripts.clone(),
        };
        let from_library = || {
            let (library, kinds) = ports.library.clone().zip(ports.kinds.clone())?;
            Some(Box::new(library::LibrarySources { library, kinds }) as Box<dyn Sources>)
        };
        let sources = ports.sources.or_else(from_library);
        if let Some((library, network)) = ports.library.as_ref().zip(ports.network.as_ref()) {
            // Fail closed: without a known route, a direct request could leak the user's address.
            if library.route().and_then(|r| network.follow(&r)).is_err() {
                network.stop();
            }
        }
        Self {
            files: ports.cases,
            library: ports.library,
            kinds: ports.kinds,
            secrets: ports.secrets,
            network: ports.network,
            http: ports.http,
            clock: Arc::clone(&clock),
            open: Mutex::default(),
            changing: tokio::sync::Mutex::default(),
            counter: AtomicU64::new(0),
            tiles: Arc::new(Tiles::new(ports.map_cache)),
            held: Mutex::default(),
            reader: ports.reader,
            scripts: ports.scripts,
            consent: ports.consent,
            asking: tokio::sync::Mutex::default(),
            held_file: Mutex::default(),
            held_graph: Mutex::default(),
            browsers: ports.browsers,
            inbox: Mutex::default(),
            runs: Arc::new(Runs::new(sources, ports.cache, clock, access)),
        }
    }

    #[must_use]
    pub const fn version(&self) -> &'static str {
        env!("CARGO_PKG_VERSION")
    }

    #[must_use]
    pub const fn languages(&self) -> &'static [Language] {
        &Language::ALL
    }

    pub fn files(&self) -> Result<&dyn CaseFiles, CaseError> {
        self.files.as_deref().ok_or(CaseError::NoFolder)
    }

    // The mutex only guards which case is open, so a poisoned lock is still consistent.
    fn current(&self) -> MutexGuard<'_, Option<Open>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn case(&self) -> Result<Arc<dyn Case>, CaseError> {
        let current = self.current();
        let open = current.as_ref().ok_or(CaseError::NoneOpen)?;
        Ok(Arc::clone(&open.case))
    }

    pub async fn create_case(&self, name: &str, password: Option<&Secret>) -> Result<CaseInfo, CaseError> {
        let _changing = self.changing.lock().await;
        self.switch(name, self.files()?.create(name, password)?).await
    }

    /// Replaces the open case and stops its jobs. On failure the current case stays open.
    pub async fn open_case(&self, name: &str, password: Option<&Secret>) -> Result<CaseInfo, CaseError> {
        let _changing = self.changing.lock().await;
        // Reopening would hit our own lock and end up read-only.
        let same = self
            .current()
            .as_ref()
            .filter(|o| o.name == name)
            .map(|o| Arc::clone(&o.case));
        if let Some(case) = same {
            return case.info();
        }
        self.switch(name, self.files()?.open(name, password)?).await
    }

    async fn switch(&self, name: &str, case: Arc<dyn Case>) -> Result<CaseInfo, CaseError> {
        let info = case.info()?;
        let next = Open {
            name: name.to_owned(),
            number: self.counter.fetch_add(1, Ordering::Relaxed),
            case,
        };
        let old = self.current().replace(next);
        if let Some(old) = old {
            self.retire(old).await;
        }
        Ok(info)
    }

    /// Releases a case. Returns once its file is free.
    async fn retire(&self, old: Open) {
        self.runs.end_all(old.number).await;
        *self.held.lock().unwrap_or_else(PoisonError::into_inner) = None;
        *self.held_file.lock().unwrap_or_else(PoisonError::into_inner) = None;
        *self.held_graph.lock().unwrap_or_else(PoisonError::into_inner) = None;
        self.tiles.close();
        // A reader or a worker thread may still hold a reference.
        for _ in 0..500 {
            if Arc::strong_count(&old.case) == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    pub async fn close_case(&self) -> Result<(), CaseError> {
        let _changing = self.changing.lock().await;
        let old = self.current().take().ok_or(CaseError::NoneOpen)?;
        self.retire(old).await;
        Ok(())
    }

    /// Changes the password of the open case and its backups. Stops its jobs.
    ///
    /// Setting a password also clears the reply cache, which could reveal what the case is about.
    pub async fn protect_case(
        &self,
        old: Option<&Secret>,
        new: Option<&Secret>,
    ) -> Result<CaseInfo, CaseError> {
        let _changing = self.changing.lock().await;
        let files = self.files()?;
        let name = {
            let current = self.current();
            let open = current.as_ref().ok_or(CaseError::NoneOpen)?;
            if open.case.is_read_only() {
                return Err(CaseError::ReadOnly);
            }
            open.name.clone()
        };
        // Verify first: after closing we couldn't reopen with a wrong password.
        files.check(&name, old)?;
        let open = self.current().take();
        if let Some(open) = open {
            self.retire(open).await;
        }
        // Clear the cache before changing the file, so an error means the old password still holds.
        let result = match new {
            Some(_) => self.forget_kept().await,
            None => Ok(()),
        }
        .and_then(|()| files.protect(&name, old, new));
        // Either password may be the valid one now.
        let case = files.open(&name, new).or_else(|_| files.open(&name, old))?;
        let info = self.switch(&name, case).await?;
        result.map(|()| info)
    }

    /// Clears the reply and tile caches.
    async fn forget_kept(&self) -> Result<(), CaseError> {
        self.runs.forget_replies().await?;
        self.tiles.forget()
    }

    /// Deletes a case with its backups and cached replies. Closes it first if needed.
    pub async fn delete_case(&self, name: &str) -> Result<(), CaseError> {
        let _changing = self.changing.lock().await;
        let files = self.files()?;
        let open = {
            let mut current = self.current();
            if current
                .as_ref()
                .is_some_and(|o| o.name == name && o.case.is_read_only())
            {
                return Err(CaseError::ReadOnly);
            }
            current.take_if(|o| o.name == name)
        };
        if let Some(open) = open {
            self.retire(open).await;
        }
        // Delete the file last, so a failed attempt can be repeated.
        self.forget_kept().await?;
        files.delete(name)
    }

    /// Queues a lookup and returns immediately, with one job per number it uses. Progress comes through
    /// [`Engine::jobs`].
    pub fn start_run(
        &self,
        source: &str,
        entity: EntityId,
        options: &RunOptions,
    ) -> Result<Vec<JobId>, CaseError> {
        // Held until the job is registered, so closing the case can't miss it.
        let current = self.current();
        let open = current.as_ref().ok_or(CaseError::NoneOpen)?;
        self.runs
            .start((open.number, Arc::clone(&open.case)), source, entity, options)
    }

    /// Register numbers these sources would use. Skips sources and entities for which numbers don't matter.
    pub fn source_numbers(
        &self,
        sources: &[String],
        entities: &[EntityId],
    ) -> Result<Vec<SourceNumbers>, CaseError> {
        let case = self.case()?;
        let mut rows = case.rows(entities)?;
        rows.retain(|e| e.kind.needs_identity());
        let mut all = Vec::new();
        for source in sources.iter().filter(|_| !rows.is_empty()) {
            for e in &rows {
                match self.runs.numbers(&*case, source, e.id)? {
                    Some(n) => all.push(n),
                    None => break,
                }
            }
        }
        Ok(all)
    }

    /// Saved results are kept.
    pub fn cancel_run(&self, job: JobId) -> Result<(), CaseError> {
        self.runs.cancel(job)
    }

    /// Jobs changed since this version. Long polls up to `wait`.
    pub async fn jobs(&self, after: u64, wait: Duration) -> JobList {
        let mut list = self.runs.changed(after, wait).await;
        list.waiting_pages = u32::try_from(self.waiting_pages().len()).unwrap_or(u32::MAX);
        list
    }

    /// Waits for a job to finish or for the timeout.
    pub async fn wait_for(&self, job: JobId, wait: Duration) -> Result<JobStatus, CaseError> {
        self.runs.ended(job, wait).await
    }

    /// Remaining quota. Sources that can't run are skipped.
    pub async fn quotas(&self, sources: &[String]) -> Vec<Quota> {
        self.runs.quotas(sources).await
    }

    fn new_scope(&self) -> String {
        // Start time separates processes, the counter separates calls.
        format!(
            "user-{}-{}",
            self.clock.now(),
            self.counter.fetch_add(1, Ordering::Relaxed)
        )
    }

    /// Plain text, even if the case has a password.
    pub fn export_case(&self, options: ExportOptions) -> Result<String, CaseError> {
        self.case()?.export(options)?.write()
    }

    /// Renders the report for a reader.
    pub fn build_report(&self, report: Report) -> Result<ReportBuilt, CaseError> {
        build_report(&*self.case()?, report, self.clock.now())
    }

    /// Creates a case from an export and opens it.
    pub async fn import_case(
        &self,
        name: &str,
        password: Option<&Secret>,
        text: &str,
    ) -> Result<CaseInfo, CaseError> {
        let data = CaseData::read(text)?;
        let _changing = self.changing.lock().await;
        self.switch(name, self.files()?.import(name, password, &data)?)
            .await
    }

    /// Imports table rows as one undoable step. Invalid rows are skipped. The same name within a table is the
    /// same person or company.
    pub fn import_table(&self, text: &str, plan: TablePlan) -> Result<TableSaved, CaseError> {
        table::import_table(&*self.case()?, text, plan, &self.new_scope())
    }

    /// Adds an entity and whatever can be derived from its value.
    ///
    /// `official` is a register and number. Without it, a person or company is always new, since names are
    /// not unique.
    pub fn add_entity(
        &self,
        kind: EntityType,
        text: &str,
        official: Option<(&str, &str)>,
    ) -> Result<Saved, CaseError> {
        let case = self.case()?;
        let entity = match (kind.needs_identity(), official) {
            (false, None) => Entity::new(kind, text)?,
            (false, Some(_)) => return Err(InvalidValue.into()),
            (true, Some((register, number))) => {
                Entity::named(kind, text, Identity::Official { register, number })?
            }
            (true, None) => Entity::named(kind, text, Identity::Within(&self.new_scope()))?,
        };
        let stated = Finding::new(Found::Entity(entity), Confidence::Confirmed);
        case.add(&with_derived(vec![stated]))
    }

    pub fn ownership(&self, about: EntityId, past: bool) -> Result<Ownership, CaseError> {
        ownership(&*self.case()?, about, past, self.clock.now())
    }

    pub fn add_property(
        &self,
        of: EntityId,
        name: &str,
        value: &str,
        confidence: Confidence,
        period: Period,
    ) -> Result<(), CaseError> {
        let tidied = date::tidied(name, value);
        let property = Property::new(name, tidied.as_deref().unwrap_or(value)).ok_or(InvalidValue)?;
        self.case()?.add_property(of, &property, confidence, period)
    }
}
