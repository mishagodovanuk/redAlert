//! JSON export and import of a whole case (ADR 0020).

use crate::{CaseDetails, CaseError, Position, Report};
use osint_model::{
    AskedWith, CaptureWay, Confidence, EntityId, EntityType, LinkId, Maker, Outcome, Period, Problem, RunId,
    Within,
};
use serde::{Deserialize, Serialize};

const FORMAT: &str = "osint-graph-case";
/// Bump when older versions can't read the format any more.
const VERSION: u32 = 5;
/// Limit for reading and writing.
const LARGEST: usize = 128 << 20;
/// Limit for raw replies in an export.
pub const MOST_REPLIES: u64 = 64 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportOptions {
    /// Notes, report, case details and dismissal reasons.
    pub notes: bool,
    /// Raw replies. They may contain more than the case shows.
    pub replies: bool,
    pub captures: bool,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde asks for it like this")]
const fn no(b: &bool) -> bool {
    !*b
}

/// Exported case: everything visible, without deleted items and undo history.
///
/// May come from a stranger, so validate every part before saving.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaseData {
    #[serde(default)]
    pub details: CaseDetails,
    pub entities: Vec<EntityData>,
    pub links: Vec<LinkData>,
    #[serde(default)]
    pub runs: Vec<RunData>,
    #[serde(default)]
    pub merges: Vec<MergeData>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dismissals: Vec<DismissalData>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apart: Vec<ApartData>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub captures: Vec<CaptureData>,
    /// Captures and graphs are referenced by index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<Report>,
    #[serde(default)]
    pub graphs: Vec<GraphData>,
    #[serde(default)]
    pub replies: Vec<ReplyData>,
}

/// Ids are only valid within the export.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntityData {
    pub id: EntityId,
    #[serde(rename = "type")]
    pub kind: EntityType,
    pub value: String,
    pub display: String,
    /// Deleted, but still needed as the target of a merge.
    #[serde(default, skip_serializing_if = "no")]
    pub deleted: bool,
    pub claims: Vec<ClaimData>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<NoteData>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkData {
    pub id: LinkId,
    pub from: EntityId,
    pub to: EntityId,
    pub relation: String,
    pub claims: Vec<ClaimData>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClaimData {
    /// `None` for the existence of the entity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub property: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    pub maker: Maker,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<RunId>,
    /// `None` if the user only worked with the entity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<Confidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_within: Option<Within>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_within: Option<Within>,
    pub fetched_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply: Option<i64>,
    #[serde(default, skip_serializing_if = "no")]
    pub verdict: bool,
}

impl ClaimData {
    #[must_use]
    pub const fn period(&self) -> Period {
        Period {
            from: self.from,
            to: self.to,
            from_within: self.from_within,
            to_within: self.to_within,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoteData {
    pub text: String,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunData {
    pub id: RunId,
    pub source: String,
    pub source_name: String,
    pub revision: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<EntityId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked_with: Option<AskedWith>,
    /// Set if the user read a page instead of running the source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
    /// Missing in format 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whole: Option<bool>,
    pub started: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<Outcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<Problem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergeData {
    pub kept: EntityId,
    pub merged: EntityId,
    pub reason: String,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DismissalData {
    pub rule: String,
    pub about: EntityId,
    pub reason: String,
    pub count: u32,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApartData {
    pub one: EntityId,
    pub other: EntityId,
    pub reason: String,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureData {
    pub entity: EntityId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<RunId>,
    pub page: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    pub at: i64,
    pub way: CaptureWay,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<i64>,
    /// Kept as given, so tampering shows up.
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphData {
    pub name: String,
    pub positions: Vec<Position>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplyData {
    pub id: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Base64, for binary replies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base64: Option<String>,
}

impl ReplyData {
    #[must_use]
    pub fn new(id: i64, body: Vec<u8>) -> Self {
        use base64::{Engine as _, prelude::BASE64_STANDARD};
        match String::from_utf8(body) {
            Ok(text) => Self {
                id,
                text: Some(text),
                base64: None,
            },
            Err(e) => Self {
                id,
                text: None,
                base64: Some(BASE64_STANDARD.encode(e.as_bytes())),
            },
        }
    }

    pub fn body(&self) -> Result<Vec<u8>, CaseError> {
        use base64::{Engine as _, prelude::BASE64_STANDARD};
        match (&self.text, &self.base64) {
            (Some(text), None) => Ok(text.clone().into_bytes()),
            (None, Some(packed)) => BASE64_STANDARD.decode(packed).map_err(|_| CaseError::BadExport),
            _ => Err(CaseError::BadExport),
        }
    }
}

#[derive(Serialize)]
struct Written<'a> {
    format: &'a str,
    version: u32,
    case: &'a CaseData,
}

#[derive(Deserialize)]
struct Read<T> {
    format: String,
    version: u32,
    case: T,
}

impl CaseData {
    pub fn write(&self) -> Result<String, CaseError> {
        let whole = Written {
            format: FORMAT,
            version: VERSION,
            case: self,
        };
        let text = serde_json::to_string(&whole).map_err(|e| CaseError::Storage(Box::new(e)))?;
        if text.len() > LARGEST {
            return Err(CaseError::TooLarge);
        }
        Ok(text)
    }

    /// Only checks the format.
    pub fn read(text: &str) -> Result<Self, CaseError> {
        if text.len() > LARGEST {
            return Err(CaseError::TooLarge);
        }
        let text = text.trim_start_matches('\u{feff}');
        // Check the version first: newer versions may have unknown fields.
        let what: Read<serde::de::IgnoredAny> =
            serde_json::from_str(text).map_err(|_| CaseError::BadExport)?;
        if what.format != FORMAT || what.version == 0 {
            return Err(CaseError::BadExport);
        }
        if what.version > VERSION {
            return Err(CaseError::NewerVersion);
        }
        let whole: Read<Self> = serde_json::from_str(text).map_err(|_| CaseError::BadExport)?;
        Ok(whole.case)
    }
}
