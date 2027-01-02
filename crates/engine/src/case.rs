//! Port for case files.

use crate::{
    Apart, CaptureContent, CaptureKept, CaseData, Choice, Dated, Dismissal, Entry, ExportOptions, FileKept,
    GraphKept, GraphSaved, Label, LabelBy, Merged, PageRead, Report, RunClaim, Secret, Stated,
};
use osint_model::{
    AskedWith, CaptureId, CaptureRow, ClaimId, ClaimRow, Confidence, Entity, EntityDetails, EntityId,
    EntityRow, Finding, GraphId, GraphRow, InvalidValue, LinkId, LinkRow, MergeId, NoteId, Outcome, Period,
    Problem, Property, RunId, RunRow, Share,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub trait Clock: Send + Sync {
    /// Unix ms.
    fn now(&self) -> i64;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
    }
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum CaseError {
    #[error("not found")]
    NotFound,
    /// Open for writing in another process.
    #[error("the case is open elsewhere and can only be read")]
    ReadOnly,
    #[error("a case with this name exists")]
    Exists,
    /// Not a valid file name on every platform.
    #[error("the name cannot be used")]
    BadName,
    #[error("the case was made by a newer version")]
    NewerVersion,
    #[error("the file is not a sound case")]
    Damaged,
    #[error("the case needs its password")]
    NeedsPassword,
    /// Wrong password. A damaged header looks the same.
    #[error("the password does not open the case")]
    WrongPassword,
    #[error("the password is too short or too long")]
    WeakPassword,
    #[error("the text is no exported case")]
    BadExport,
    #[error("too large")]
    TooLarge,
    /// Invalid operation, e.g. merging an entity with itself.
    #[error("not allowed")]
    NotAllowed,
    #[error(transparent)]
    InvalidValue(#[from] InvalidValue),
    #[error("no case is open")]
    NoneOpen,
    /// No case folder configured.
    #[error("there is no folder for cases")]
    NoFolder,
    #[error("storage failed")]
    Storage(#[source] Box<dyn std::error::Error + Send + Sync>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[non_exhaustive]
pub enum ChangeKind {
    Add,
    Delete,
    Merge,
    Unmerge,
    Note,
    Capture,
    Tag,
    Dismiss,
    Move,
    Graph,
    Run,
    WithdrawRun,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct CaseSummary {
    pub name: String,
    /// Unix ms.
    pub modified: i64,
    pub protected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct BackupRow {
    /// Creation time in UTC, doubles as its name.
    pub name: String,
    pub protected: bool,
}

/// Case details. Not part of the undo history.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct CaseDetails {
    pub purpose: String,
    pub out_of_scope: String,
    /// Review date: start of the day, Unix ms, UTC.
    pub review: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct CaseInfo {
    pub name: String,
    pub read_only: bool,
    pub protected: bool,
    pub details: CaseDetails,
    pub entities: u32,
    pub links: u32,
    pub undo: Option<ChangeKind>,
    pub redo: Option<ChangeKind>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Saved {
    /// In order of the findings, deduplicated.
    pub entities: Vec<EntityId>,
    /// In order of the findings, deduplicated.
    pub links: Vec<LinkId>,
    /// Claims that are new to the case.
    pub new_claims: u32,
    /// Entities the user deleted earlier. They stay hidden.
    pub hidden: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Position {
    pub entity: EntityId,
    pub x: f64,
    pub y: f64,
    pub pinned: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunStart {
    pub source: String,
    /// Copied, so evidence stays readable after the source is deleted.
    pub source_name: String,
    pub revision: i64,
    pub origin: Option<String>,
    pub input: EntityId,
    pub asked_with: Option<AskedWith>,
}

/// An open case. Every change is one transaction, and user actions can be undone. Reads don't block on
/// writes.
pub trait Case: Send + Sync {
    /// Another process holds the write lock.
    fn is_read_only(&self) -> bool;
    /// Nothing of a protected case may be cached outside its file.
    fn is_protected(&self) -> bool;
    fn info(&self) -> Result<CaseInfo, CaseError>;
    fn entities(&self, after: Option<EntityId>, limit: u32) -> Result<Vec<EntityRow>, CaseError>;
    fn links(&self, after: Option<LinkId>, limit: u32) -> Result<Vec<LinkRow>, CaseError>;
    fn entity(&self, id: EntityId) -> Result<EntityDetails, CaseError>;
    /// The entity and everything merged into it, the entity first.
    fn parts(&self, id: EntityId) -> Result<Vec<(EntityId, Entity)>, CaseError>;
    fn link_claims(&self, id: LinkId) -> Result<Vec<ClaimRow>, CaseError>;
    /// Claims of several links. Hidden links are skipped.
    fn claims_of_links(&self, ids: &[LinkId]) -> Result<Vec<(LinkId, ClaimRow)>, CaseError>;
    /// Claims with a period or a date-like value, in insertion order. Merges are resolved.
    fn dated(&self, after: Option<ClaimId>, limit: u32) -> Result<Vec<Dated>, CaseError>;
    /// Claims about these properties, in insertion order, merges resolved. `*` is a wildcard.
    fn stated(&self, properties: &[&str]) -> Result<Vec<Stated>, CaseError>;
    fn labels(&self, by: LabelBy) -> Result<Vec<Label>, CaseError>;
    /// Dismissed insights, newest first, merges resolved.
    fn dismissals(&self) -> Result<Vec<Dismissal>, CaseError>;
    /// Pairs marked as different, newest first, no duplicates.
    fn apart(&self) -> Result<Vec<Apart>, CaseError>;
    fn merged(&self) -> Result<Vec<Merged>, CaseError>;
    /// Prefix search over values, properties and notes. All words must match.
    fn search(&self, text: &str, limit: u32) -> Result<Vec<EntityRow>, CaseError>;
    fn claim_row(&self, claim: ClaimId) -> Result<ClaimRow, CaseError>;
    fn reply(&self, claim: ClaimId) -> Result<Vec<u8>, CaseError>;
    fn graphs(&self) -> Result<Vec<GraphRow>, CaseError>;
    /// The main graph covers the whole case, including entities without a position. Other graphs contain
    /// exactly the entities placed in them.
    fn positions(&self, graph: GraphId) -> Result<Vec<Position>, CaseError>;
    /// Resolves merges, drops duplicates and hidden entities.
    fn rows(&self, entities: &[EntityId]) -> Result<Vec<EntityRow>, CaseError>;
    /// Finished runs on an entity and everything merged into it, newest first, without withdrawn ones.
    fn looks(&self, entity: EntityId) -> Result<Vec<RunRow>, CaseError>;
    /// A run with its claims on visible entities.
    fn run(&self, run: RunId) -> Result<(RunRow, Vec<RunClaim>), CaseError>;
    fn run_entities(&self, run: RunId) -> Result<Vec<EntityId>, CaseError>;

    fn export(&self, options: ExportOptions) -> Result<CaseData, CaseError>;
    /// Like `export`, but without captures and replies, and with the real ids.
    fn contents(&self, notes: bool) -> Result<CaseData, CaseError>;

    fn describe(&self, details: &CaseDetails) -> Result<(), CaseError>;
    fn report(&self) -> Result<Report, CaseError>;
    /// Not part of the undo history.
    fn save_report(&self, report: Report) -> Result<(), CaseError>;
    fn add(&self, findings: &[Finding]) -> Result<Saved, CaseError>;
    fn add_entries(&self, entries: &[Entry]) -> Result<Saved, CaseError>;
    /// `share` is how much of `from` is held by `to`.
    fn add_link(
        &self,
        from: EntityId,
        to: EntityId,
        relation: &str,
        share: Option<Share>,
        c: Confidence,
        p: Period,
    ) -> Result<LinkId, CaseError>;
    fn add_property(
        &self,
        of: EntityId,
        property: &Property,
        c: Confidence,
        p: Period,
    ) -> Result<(), CaseError>;
    fn delete_entities(&self, ids: &[EntityId]) -> Result<(), CaseError>;
    fn delete_link(&self, id: LinkId) -> Result<(), CaseError>;
    /// Only claims made by the user. Claims of a source go away with [`Case::withdraw_run`].
    fn delete_claim(&self, id: ClaimId) -> Result<(), CaseError>;
    fn merge(&self, keep: EntityId, other: EntityId, reason: &str) -> Result<MergeId, CaseError>;
    fn unmerge(&self, id: MergeId) -> Result<(), CaseError>;
    fn add_note(&self, entity: EntityId, text: &str) -> Result<NoteId, CaseError>;
    fn delete_note(&self, id: NoteId) -> Result<(), CaseError>;
    fn add_capture(&self, entity: EntityId, kept: &CaptureKept) -> Result<CaptureId, CaseError>;
    /// Captures of visible entities, newest first.
    fn captures(&self) -> Result<Vec<CaptureRow>, CaseError>;
    /// SHA-256 (hex) of the raw replies behind these claims.
    fn reply_hashes(&self, claims: &[ClaimId]) -> Result<Vec<(ClaimId, String)>, CaseError>;
    /// Loads a capture and verifies its hash.
    fn capture(&self, id: CaptureId) -> Result<CaptureContent, CaseError>;
    /// Undoable, so the content stays in the file.
    fn delete_capture(&self, id: CaptureId) -> Result<(), CaseError>;
    fn set_tag(&self, entities: &[EntityId], tag: &str, on: bool) -> Result<(), CaseError>;
    /// Dismisses an insight. Replaces an earlier reason.
    fn dismiss(&self, rule: &str, about: EntityId, reason: &str, count: u32) -> Result<(), CaseError>;
    fn undismiss(&self, rule: &str, about: EntityId) -> Result<(), CaseError>;
    /// Marks two entities as different. They can still be merged later.
    fn set_apart(&self, one: EntityId, other: EntityId, reason: &str) -> Result<(), CaseError>;
    fn unset_apart(&self, one: EntityId, other: EntityId) -> Result<(), CaseError>;
    fn add_graph(&self, name: &str, positions: &[Position]) -> Result<GraphId, CaseError>;
    fn rename_graph(&self, graph: GraphId, name: &str) -> Result<(), CaseError>;
    /// Entities are kept. The main graph can't be deleted.
    fn delete_graph(&self, graph: GraphId) -> Result<(), CaseError>;
    /// Entities stay in the case. Not available for the main graph.
    fn take_out(&self, graph: GraphId, entities: &[EntityId]) -> Result<(), CaseError>;
    fn place(&self, graph: GraphId, positions: &[Position]) -> Result<(), CaseError>;
    /// Automatic placement of new results. Skips pinned entities and doesn't touch the undo history.
    fn settle(&self, graph: GraphId, positions: &[Position]) -> Result<(), CaseError>;
    fn undo(&self) -> Result<Option<ChangeKind>, CaseError>;
    fn redo(&self) -> Result<Option<ChangeKind>, CaseError>;

    fn start_run(&self, run: &RunStart) -> Result<RunId, CaseError>;
    /// Saves a batch of findings with the reply it was read from.
    fn save(
        &self,
        run: RunId,
        findings: &[Finding],
        reply: Option<&[u8]>,
        fetched_at: i64,
    ) -> Result<Saved, CaseError>;
    /// Saves findings from a page as a finished run.
    fn add_page(&self, run: &RunStart, read: &PageRead) -> Result<Saved, CaseError>;
    /// Saves picked candidates as a finished run.
    fn add_choice(&self, run: &RunStart, choice: &Choice) -> Result<Saved, CaseError>;
    /// Saves picked file details as a finished run.
    fn add_file(&self, kept: &FileKept) -> Result<Saved, CaseError>;
    /// Saves an imported graph file, including its graphs.
    fn add_graph_file(&self, kept: &GraphKept) -> Result<GraphSaved, CaseError>;
    fn has_results(&self, run: RunId) -> Result<bool, CaseError>;
    /// Finishes a run and makes it undoable.
    fn finish_run(&self, run: RunId, outcome: Outcome, problem: Option<Problem>) -> Result<(), CaseError>;
    /// Newest first. `CouldNotCheck` includes runs that never finished.
    fn runs(
        &self,
        before: Option<RunId>,
        limit: u32,
        only: Option<Outcome>,
    ) -> Result<Vec<RunRow>, CaseError>;
    /// Removes what only this run claimed, even if there are later changes.
    fn withdraw_run(&self, run: RunId) -> Result<(), CaseError>;
}

/// Case folder. Cases are addressed by name, never by path, so the webview can't reach other files.
pub trait CaseFiles: Send + Sync {
    fn list(&self) -> Result<Vec<CaseSummary>, CaseError>;
    /// With a password the file is encrypted from the first byte.
    fn create(&self, name: &str, password: Option<&Secret>) -> Result<Arc<dyn Case>, CaseError>;
    /// Creates a case from exported data. All or nothing.
    fn import(
        &self,
        name: &str,
        password: Option<&Secret>,
        data: &CaseData,
    ) -> Result<Arc<dyn Case>, CaseError>;
    /// Falls back to read-only if another process has it open.
    fn open(&self, name: &str, password: Option<&Secret>) -> Result<Arc<dyn Case>, CaseError>;
    /// Checks the password. `None` asks whether the case is unprotected.
    fn check(&self, name: &str, password: Option<&Secret>) -> Result<(), CaseError>;
    /// Changes the password of a closed case and its backups. Rolls back on failure.
    fn protect(&self, name: &str, old: Option<&Secret>, new: Option<&Secret>) -> Result<(), CaseError>;
    fn backups(&self, name: &str) -> Result<Vec<BackupRow>, CaseError>;
    /// Restores a backup as a new case and returns its name.
    fn restore(&self, name: &str, backup: &str) -> Result<String, CaseError>;
    /// Deletes a closed case with all backups. Irreversible.
    fn delete(&self, name: &str) -> Result<(), CaseError>;
}
