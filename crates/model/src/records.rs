//! Read models of a case.

use crate::{Confidence, EntityType, Maker, Outcome, Period, Problem};
use serde::{Deserialize, Serialize};

macro_rules! ids {
    ($($(#[$doc:meta])* $name:ident),* $(,)?) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, type = "number"))]
        pub struct $name(pub i64);
    )*};
}
ids! {
    EntityId,
    LinkId,
    ClaimId,
    RunId,
    MergeId,
    NoteId,
    GraphId,
    CaptureId,
}

impl GraphId {
    /// Main graph. Exists in every case and shows everything.
    pub const MAIN: Self = Self(1);
}

/// Number a lookup used in place of the one of its entity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AskedWith {
    /// With its register, e.g. `lei:529900`.
    pub number: String,
    /// Names of the sources that stated it.
    #[serde(default)]
    pub by: Vec<String>,
    #[serde(default)]
    pub by_user: bool,
    /// Results are never surer than this.
    pub confidence: Confidence,
}

impl AskedWith {
    /// Stated about the entity. Otherwise it identifies an entity merged into it.
    #[must_use]
    pub fn is_stated(&self) -> bool {
        self.by_user || !self.by.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Support {
    pub confidence: Confidence,
    /// Distinct sources. The user counts as one.
    pub sources: u32,
    /// Distinct data origins. Two sources using the same registry count once.
    pub origins: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct EntityRow {
    pub id: EntityId,
    #[serde(rename = "type")]
    pub kind: EntityType,
    pub value: String,
    pub display: String,
    pub support: Support,
    pub notes: u32,
    pub tags: u32,
    /// Shared infrastructure, see [`USED_BY_MANY`](crate::USED_BY_MANY).
    pub shared: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct GraphRow {
    pub id: GraphId,
    /// Empty for the main graph.
    pub name: String,
}

/// Link between visible entities, merges resolved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LinkRow {
    pub id: LinkId,
    pub from: EntityId,
    pub to: EntityId,
    pub relation: String,
    pub support: Support,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ClaimRow {
    pub id: ClaimId,
    /// `None` for the existence of the entity.
    pub property: Option<String>,
    pub value: Option<String>,
    pub maker: Maker,
    pub source: Option<String>,
    pub origin: Option<String>,
    pub run: Option<RunId>,
    /// Set if the user read a page instead of running the source.
    pub page: Option<String>,
    pub confidence: Confidence,
    pub period: Period,
    /// Time of the lookup, Unix ms.
    pub fetched_at: i64,
    pub has_reply: bool,
    pub capture: Option<CaptureId>,
    pub imported: bool,
    /// Assessment by the source, e.g. a score.
    pub verdict: bool,
    pub asked_with: Option<AskedWith>,
}

/// Lookup. Kept without results too, so a report can list what was checked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RunRow {
    pub id: RunId,
    pub source: String,
    pub source_name: String,
    pub revision: i64,
    pub input: EntityId,
    /// Visible entity that stands for the input now.
    pub entity: EntityId,
    /// Set if the user read a page instead of running the source.
    pub page: Option<String>,
    /// The full answer, not just what the user picked or typed.
    pub whole: bool,
    /// Unix ms.
    pub started: i64,
    /// `None` while running.
    pub finished: Option<i64>,
    pub outcome: Option<Outcome>,
    pub problem: Option<Problem>,
    pub withdrawn: bool,
    pub asked_with: Option<AskedWith>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct NoteRow {
    pub id: NoteId,
    pub text: String,
    /// Unix ms.
    pub at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum CaptureWay {
    /// Pasted by hand, so the address is unverified.
    Hand,
    Browser,
}

/// Capture without its picture and text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct CaptureRow {
    pub id: CaptureId,
    pub entity: EntityId,
    pub run: Option<RunId>,
    pub page: String,
    pub title: String,
    /// Unix ms.
    pub at: i64,
    pub way: CaptureWay,
    pub has_picture: bool,
    pub has_text: bool,
    /// SHA-256 (hex) of the manifest.
    pub hash: String,
}

/// Reversible merge. Both entities stay unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MergeRow {
    pub id: MergeId,
    /// The hidden entity.
    pub merged: EntityId,
    pub display: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct EntityDetails {
    pub entity: EntityRow,
    pub claims: Vec<ClaimRow>,
    pub links: Vec<LinkRow>,
    pub notes: Vec<NoteRow>,
    pub tags: Vec<String>,
    pub merges: Vec<MergeRow>,
    pub looks: Vec<RunRow>,
    pub captures: Vec<CaptureRow>,
}
