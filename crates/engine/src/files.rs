//! File metadata. Files are read locally, and only the picked details are saved.

use crate::{CaseError, Engine, GraphRead, Open, Pending, Saved};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use osint_model::{
    Confidence, Entity, EntityType, Finding, Found, Identity, InvalidValue, Property, coordinates,
    with_derived,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashSet},
    sync::{Arc, PoisonError, atomic::Ordering},
};

pub const LARGEST_FILE: usize = 50 << 20;
/// Includes the embedded pictures.
pub const MOST_DETAILS: usize = 500;
/// Embedded pictures per document.
pub const MOST_PARTS: usize = 50;
/// Characters.
const LONGEST: usize = 2000;
/// Metres. Anything less precise is a town, not a spot.
const A_SPOT: f64 = 1000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Detail {
    /// `latitude, longitude`.
    TakenAt,
    GpsAccuracy,
    ViewDirection,
    Altitude,
    /// GPS time. The only clock in a photo that isn't set by hand.
    GpsTime,
    Taken,
    Digitised,
    Created,
    Modified,
    Printed,
    Camera,
    CameraSerial,
    Lens,
    LensSerial,
    Software,
    Author,
    ChangedBy,
    CameraOwner,
    CommentedBy,
    Shows,
    MadeAt,
    Manager,
    Title,
    Subject,
    Description,
    Keywords,
    Copyright,
    Credit,
    Location,
    /// Template path. May contain a computer or user name.
    Template,
    Revisions,
    EditingMinutes,
    DocumentId,
    OriginalId,
}

impl Detail {
    /// Property name or relation.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::TakenAt => "taken_at",
            Self::GpsAccuracy => "gps_accuracy",
            Self::ViewDirection => "view_direction",
            Self::Altitude => "altitude",
            Self::GpsTime => "gps_time",
            Self::Taken => "taken",
            Self::Digitised => "digitised",
            Self::Created => "created",
            Self::Modified => "modified",
            Self::Printed => "printed",
            Self::Camera => "camera",
            Self::CameraSerial => "camera_serial",
            Self::Lens => "lens",
            Self::LensSerial => "lens_serial",
            Self::Software => "software",
            Self::Author => "author",
            Self::ChangedBy => "changed_by",
            Self::CameraOwner => "camera_owner",
            Self::CommentedBy => "commented_by",
            Self::Shows => "shows",
            Self::MadeAt => "made_at",
            Self::Manager => "manager",
            Self::Title => "title",
            Self::Subject => "subject",
            Self::Description => "description",
            Self::Keywords => "keywords",
            Self::Copyright => "copyright",
            Self::Credit => "credit",
            Self::Location => "location",
            Self::Template => "template",
            Self::Revisions => "revisions",
            Self::EditingMinutes => "editing_minutes",
            Self::DocumentId => "document_id",
            Self::OriginalId => "original_id",
        }
    }

    /// Details that become a linked entity instead of a property.
    #[must_use]
    pub const fn becomes(self) -> Option<EntityType> {
        match self {
            Self::TakenAt => Some(EntityType::LOCATION),
            Self::Author | Self::ChangedBy | Self::CameraOwner | Self::CommentedBy | Self::Shows => {
                Some(EntityType::PERSON)
            }
            Self::MadeAt => Some(EntityType::COMPANY),
            _ => None,
        }
    }

    #[must_use]
    pub const fn is_time(self) -> bool {
        matches!(
            self,
            Self::GpsTime | Self::Taken | Self::Digitised | Self::Created | Self::Modified | Self::Printed
        )
    }

    /// Preselected details.
    const fn usual(self) -> bool {
        !matches!(
            self,
            Self::ViewDirection
                | Self::Altitude
                | Self::Subject
                | Self::Description
                | Self::Keywords
                | Self::Revisions
                | Self::EditingMinutes
                | Self::DocumentId
                | Self::OriginalId
        )
    }
}

/// Metadata block. Blocks can disagree if a tool updated only one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Block {
    Exif,
    Xmp,
    Iptc,
    Document,
    Text,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FileDetail {
    pub detail: Detail,
    /// Times without a zone are device time.
    pub value: String,
    pub block: Block,
    /// Index of the embedded picture, `None` for the file itself.
    pub part: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FilePart {
    pub name: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum FileNote {
    UnknownType,
    Protected,
    Partly,
    /// Reader crashed or timed out.
    Stopped,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRead {
    /// MIME type, sniffed from the content and not from the name.
    pub media: Option<String>,
    pub details: Vec<FileDetail>,
    pub parts: Vec<FilePart>,
    pub notes: BTreeSet<FileNote>,
}

/// Reader for untrusted files. Must survive anything.
pub trait FileReader: Send + Sync {
    /// SHA-256 and details. Failures are reported as notes.
    fn read(&self, bytes: Vec<u8>) -> Pending<'_, (String, FileRead)>;
    /// SHA-256 and the graphs in the file.
    fn read_graph(&self, bytes: Vec<u8>) -> Pending<'_, (String, GraphRead)>;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FileFacts {
    /// Valid until the next file or until the case is closed.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub file: u64,
    pub name: String,
    pub size: u32,
    /// SHA-256.
    pub sha256: String,
    pub media: Option<String>,
    pub details: Vec<FileFact>,
    pub parts: Vec<FilePart>,
    pub notes: BTreeSet<FileNote>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FileFact {
    #[serde(flatten)]
    pub said: FileDetail,
    /// `None` if it becomes a property of the file.
    pub becomes: Option<EntityType>,
    pub usual: bool,
    /// No time zone, so it may be hours off.
    pub no_zone: bool,
}

pub(crate) struct HeldFile {
    file: u64,
    case: u64,
    facts: FileFacts,
}

/// Placeholder authors.
const NOBODY: [&str; 22] = [
    "admin",
    "administrator",
    "author",
    "default",
    "guest",
    "home",
    "microsoft",
    "microsoft office user",
    "none",
    "office",
    "owner",
    "pc",
    "root",
    "test",
    "unknown",
    "user",
    "windows user",
    "автор",
    "адмін",
    "адміністратор",
    "користувач",
    "невідомий",
];

fn is_nobody(name: &str) -> bool {
    let name = osint_model::fold(name);
    let bare = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ');
    name.chars().count() < 2 || NOBODY.contains(&bare)
}

/// The same name within one file is the same person.
fn named(kind: EntityType, value: &str, scope: &str) -> Result<Entity, InvalidValue> {
    if kind.needs_identity() {
        Entity::named(kind, value, Identity::Within(scope))
    } else {
        Entity::new(kind, value)
            .ok()
            .filter(|_| coordinates(value).is_some())
            .ok_or(InvalidValue)
    }
}

fn scope(sha256: &str) -> String {
    format!("file-{}", sha256.get(..16).unwrap_or(sha256))
}

/// Strips folders. Some browsers send the full path.
fn short_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    last.chars().filter(|c| !c.is_control()).take(200).collect()
}

/// Drop what can't be saved.
fn usable(read: FileRead, sha256: &str) -> (Vec<FileFact>, Vec<FilePart>, BTreeSet<FileNote>) {
    let mut parts = read.parts;
    parts.truncate(MOST_PARTS);
    for p in &mut parts {
        p.name = short_name(&p.name);
    }
    let mut notes = read.notes;
    let mut seen = HashSet::new();
    let mut facts = Vec::new();
    for mut said in read.details {
        if facts.len() == MOST_DETAILS {
            notes.insert(FileNote::Partly);
            break;
        }
        if let Some((end, _)) = said.value.char_indices().nth(LONGEST) {
            said.value.truncate(end);
        }
        let part = said
            .part
            .map(|p| usize::try_from(p).is_ok_and(|p| p < parts.len()));
        let becomes = said.detail.becomes();
        let fits = match &becomes {
            Some(kind) => named(kind.clone(), &said.value, &scope(sha256)).is_ok(),
            None => Property::new(said.detail.name(), &said.value).is_some(),
        };
        if part == Some(false) || !fits || !seen.insert((said.detail, said.value.clone(), said.part)) {
            continue;
        }
        let person = becomes == Some(EntityType::PERSON);
        facts.push(FileFact {
            usual: said.detail.usual() && !(person && is_nobody(&said.value)),
            no_zone: said.detail.is_time() && !has_zone(&said.value),
            becomes,
            said,
        });
    }
    (facts, parts, notes)
}

/// Whether a time has a zone. Plain dates don't need one.
fn has_zone(time: &str) -> bool {
    time.split_once('T')
        .is_none_or(|(_, clock)| clock.contains(['Z', '+', '-']))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileKept {
    pub file: Entity,
    pub name: String,
    pub findings: Vec<Finding>,
    pub evidence: Vec<u8>,
}

fn keep(facts: &FileFacts, picked: &BTreeSet<u32>) -> Result<FileKept, CaseError> {
    let picked: Option<Vec<&FileFact>> = picked
        .iter()
        .map(|i| facts.details.get(usize::try_from(*i).ok()?))
        .collect();
    let picked = picked.ok_or(CaseError::NotAllowed)?;
    let file = Entity::file(&facts.sha256, &facts.name)?;
    let scope = scope(&facts.sha256);
    let mut findings = Vec::new();
    let sure = |found| Finding::new(found, Confidence::Confirmed);
    let property = |of: &Entity, name: &str, value: &str| {
        Property::new(name, value).map(|p| Found::Property(of.clone(), p))
    };
    // Hash, size and type are facts. Embedded metadata can be edited by anyone.
    findings.push(sure(Found::Entity(file.clone())));
    findings.extend(property(&file, "file_name", &facts.name).map(sure));
    findings.extend(property(&file, "file_size", &facts.size.to_string()).map(sure));
    findings.extend(
        facts
            .media
            .iter()
            .filter_map(|m| property(&file, "file_type", m))
            .map(sure),
    );
    let mut known = HashSet::new();
    for f in &picked {
        let from = match f.said.part {
            None => file.clone(),
            Some(p) => {
                let part = usize::try_from(p).ok().and_then(|p| facts.parts.get(p));
                let part = part.ok_or(CaseError::NotAllowed)?;
                let inner = Entity::file(&part.sha256, &part.name)?;
                if known.insert(p) {
                    findings.push(sure(Found::Link {
                        from: file.clone(),
                        to: inner.clone(),
                        relation: "contains".to_owned(),
                        share: None,
                    }));
                    findings.extend(property(&inner, "file_name", &part.name).map(sure));
                }
                inner
            }
        };
        let said = |found| Finding::new(found, Confidence::Possible);
        let Some(kind) = f.becomes.clone() else {
            findings.extend(property(&from, f.said.detail.name(), &f.said.value).map(said));
            continue;
        };
        let to = named(kind, &f.said.value, &scope)?;
        if f.said.detail == Detail::TakenAt {
            let metres = facts
                .details
                .iter()
                .find(|d| d.said.detail == Detail::GpsAccuracy && d.said.part == f.said.part);
            let metres = metres.and_then(|d| d.said.value.parse::<f64>().ok());
            let how = if metres.is_some_and(|m| m > A_SPOT) {
                "city"
            } else {
                "exact"
            };
            findings.extend(property(&to, "precision", how).map(said));
        }
        findings.push(said(Found::Link {
            from,
            to,
            relation: f.said.detail.name().to_owned(),
            share: None,
        }));
    }
    let evidence = serde_json::to_vec_pretty(&serde_json::json!({
        "name": facts.name,
        "size": facts.size,
        "sha256": facts.sha256,
        "type": facts.media,
        "details": picked.iter().map(|f| &f.said).collect::<Vec<_>>(),
        "parts": known.iter().filter_map(|p| {
            Some((p.to_string(), serde_json::to_value(facts.parts.get(usize::try_from(*p).ok()?)?).ok()?))
        }).collect::<serde_json::Map<_, _>>(),
    }));
    Ok(FileKept {
        file,
        name: facts.name.clone(),
        findings: with_derived(findings),
        evidence: evidence.map_err(|e| CaseError::Storage(Box::new(e)))?,
    })
}

pub(crate) fn content(data: String) -> Result<(Vec<u8>, u32), CaseError> {
    if data.len() / 4 * 3 > LARGEST_FILE + 2 {
        return Err(CaseError::TooLarge);
    }
    let bytes = STANDARD.decode(&data).map_err(|_| InvalidValue)?;
    drop(data);
    if bytes.is_empty() {
        return Err(InvalidValue.into());
    }
    let size = u32::try_from(bytes.len())
        .ok()
        .filter(|_| bytes.len() <= LARGEST_FILE)
        .ok_or(CaseError::TooLarge)?;
    Ok((bytes, size))
}

/// File name without folders, or the hash.
pub(crate) fn named_or(name: &str, sha256: &str) -> String {
    let name = short_name(name);
    if name.trim().is_empty() {
        sha256.to_owned()
    } else {
        name
    }
}

impl Engine {
    /// Serial of the open case. Fails if it is read-only.
    pub(crate) fn writable(&self) -> Result<u64, CaseError> {
        let current = self.current();
        let open = current.as_ref().ok_or(CaseError::NoneOpen)?;
        if open.case.is_read_only() {
            return Err(CaseError::ReadOnly);
        }
        Ok(open.number)
    }

    /// Reads the metadata of a file. Nothing is saved or sent anywhere.
    pub async fn read_file(&self, name: &str, data: String) -> Result<FileFacts, CaseError> {
        let case = self.writable()?;
        let reader = self
            .reader
            .as_ref()
            .map(Arc::clone)
            .ok_or(CaseError::NotAllowed)?;
        let (bytes, size) = content(data)?;
        let (sha256, read) = reader.read(bytes).await;
        let media = read.media.clone().filter(|m| m.len() <= 100);
        let (details, parts, notes) = usable(read, &sha256);
        let facts = FileFacts {
            file: self.counter.fetch_add(1, Ordering::Relaxed),
            name: named_or(name, &sha256),
            size,
            sha256,
            media,
            details,
            parts,
            notes,
        };
        *self.held_file.lock().unwrap_or_else(PoisonError::into_inner) = Some(HeldFile {
            file: facts.file,
            case,
            facts: facts.clone(),
        });
        Ok(facts)
    }

    /// Saves the file and the picked details (by index) as one undoable step.
    pub fn add_file(&self, file: u64, picked: &BTreeSet<u32>) -> Result<Saved, CaseError> {
        let (number, case) = {
            let current = self.current();
            let Open { number, case, .. } = current.as_ref().ok_or(CaseError::NoneOpen)?;
            (*number, Arc::clone(case))
        };
        let mut held = self.held_file.lock().unwrap_or_else(PoisonError::into_inner);
        let h = held
            .as_ref()
            .filter(|h| h.file == file && h.case == number)
            .ok_or(CaseError::NotFound)?;
        let saved = case.add_file(&keep(&h.facts, picked)?)?;
        *held = None;
        Ok(saved)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed test should stop")]
    use super::*;

    const SHA: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    fn detail(detail: Detail, value: &str, part: Option<u32>) -> FileDetail {
        FileDetail {
            detail,
            value: value.to_owned(),
            block: Block::Exif,
            part,
        }
    }

    fn facts(details: Vec<FileDetail>) -> FileFacts {
        let parts = vec![FilePart {
            name: "word/media/image1.jpeg".to_owned(),
            sha256: SHA.replace('e', "a"),
        }];
        let read = FileRead {
            details,
            parts,
            ..FileRead::default()
        };
        let (details, parts, notes) = usable(read, SHA);
        FileFacts {
            file: 1,
            name: "a.docx".to_owned(),
            size: 3,
            sha256: SHA.to_owned(),
            media: None,
            details,
            parts,
            notes,
        }
    }

    #[test]
    fn what_cannot_be_kept_is_not_offered() {
        let f = facts(vec![
            detail(Detail::TakenAt, "somewhere", None),
            detail(Detail::TakenAt, "95, 10", None),
            detail(Detail::Author, "   ", None),
            detail(Detail::Title, "", None),
            detail(Detail::Title, "Report", Some(7)),
            detail(Detail::Title, "Report", None),
            detail(Detail::Title, "Report", None),
        ]);
        assert_eq!(f.details.len(), 1);
        assert_eq!(f.details[0].said.value, "Report");
    }

    #[test]
    fn a_name_that_a_program_filled_in_is_not_ticked() {
        let names = [
            "Admin",
            "user 1",
            "Microsoft Office User",
            "Користувач",
            "Ada Example",
        ];
        let f = facts(names.iter().map(|n| detail(Detail::Author, n, None)).collect());
        let usual: Vec<_> = f.details.iter().map(|d| d.usual).collect();
        assert_eq!(usual, [false, false, false, false, true]);
    }

    #[test]
    fn a_time_without_a_zone_is_marked() {
        let times = [
            "2026-05-01T10:00:00",
            "2026-05-01T10:00:00Z",
            "2026-05-01T10:00:00-03:00",
            "2026-05-01",
        ];
        let f = facts(times.iter().map(|t| detail(Detail::Taken, t, None)).collect());
        let marked: Vec<_> = f.details.iter().map(|d| d.no_zone).collect();
        assert_eq!(marked, [true, false, false, false]);
    }

    #[test]
    fn only_picked_details_are_kept_and_none_is_certain() {
        let f = facts(vec![
            detail(Detail::Author, "Ada Example", None),
            detail(Detail::Camera, "Example One", Some(0)),
            detail(Detail::TakenAt, "50.45, 30.52", Some(0)),
            detail(Detail::GpsAccuracy, "4000", Some(0)),
        ]);
        let kept = keep(&f, &BTreeSet::from([2])).unwrap();
        let evidence = String::from_utf8(kept.evidence.clone()).unwrap();
        assert!(!evidence.contains("Ada") && !evidence.contains("Example One") && evidence.contains("50.45"));
        let possible: Vec<_> = kept
            .findings
            .iter()
            .filter(|f| f.confidence == Confidence::Possible)
            .map(|f| match &f.found {
                Found::Link {
                    from, to, relation, ..
                } => {
                    format!("{} {relation} {}", from.display(), to.display())
                }
                Found::Property(e, p) => format!("{} {}={}", e.display(), p.name, p.value),
                Found::Entity(e) => e.display().to_owned(),
            })
            .collect();
        // 4 km is too imprecise.
        assert_eq!(
            possible,
            ["50.45, 30.52 precision=city", "image1.jpeg taken_at 50.45, 30.52"]
        );
        assert!(keep(&f, &BTreeSet::from([4])).is_err());
        assert!(
            keep(&f, &BTreeSet::new())
                .unwrap()
                .findings
                .iter()
                .all(|f| f.confidence == Confidence::Confirmed)
        );
    }

    #[test]
    fn a_name_is_no_path() {
        assert_eq!(short_name("C:\\Users\\ada\\a.jpg"), "a.jpg");
        assert_eq!(short_name("../../a\u{0}.jpg"), "a.jpg");
    }
}
