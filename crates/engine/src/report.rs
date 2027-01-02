//! Reports (ADR 0048).
//!
//! [`Report`] is the editable version stored in the case. [`ReportView`] is what a reader gets, with hidden
//! items already removed. Renderers only ever see the view.

use crate::{
    CapturePicture, Case, CaseError, Point, Precision, RunData, blackout::Blackout, places, table::told,
};
use osint_model::{
    AskedWith, CaptureId, CaptureRow, CaptureWay, ClaimId, ClaimRow, Confidence, EntityId, EntityRow,
    EntityType, GraphId, Language, LinkId, LinkRow, Maker, Outcome, Period, Problem, RunId, clean_text, tidy,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, hash_map::Entry};

const LONGEST_LINE: usize = 1000;
const LONGEST_TEXT: usize = 1 << 16;
const MOST_CONCLUSIONS: usize = 200;
const MOST_EVIDENCE: usize = 500;
const MOST_HIDDEN: usize = 50_000;
/// Statements listed per piece of evidence.
const MOST_SAID: usize = 60;
/// Entities in a graph picture.
pub const MOST_DRAWN: usize = 400;
/// Base64 size of all pictures. Mail servers reject larger files.
const MOST_PICTURES: usize = 40 << 20;

/// Likelihood scale, fixed wording.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Odds {
    /// > 95 %
    AlmostCertain,
    /// 80-95 %
    HighlyLikely,
    /// 55-80 %
    Likely,
    /// 45-55 %
    Even,
    /// 20-45 %
    Unlikely,
    /// 5-20 %
    HighlyUnlikely,
    /// < 5 %
    Remote,
}

/// Quality of the evidence, independent of [`Odds`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Basis {
    High,
    Moderate,
    /// Single or unverifiable source.
    Low,
}

/// Evidence cited by a conclusion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Cited {
    Entity(EntityId),
    Link(LinkId),
    Capture(CaptureId),
    /// A lookup, including one that found nothing.
    Run(RunId),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Conclusion {
    pub text: String,
    /// `None` for a plain observation.
    pub odds: Option<Odds>,
    pub basis: Option<Basis>,
    pub why: String,
    pub evidence: Vec<Cited>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct HiddenFact {
    pub entity: EntityId,
    pub property: String,
}

/// One per case.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Report {
    /// Independent of the UI language.
    pub language: Language,
    pub title: String,
    pub author: String,
    pub summary: String,
    pub conclusions: Vec<Conclusion>,
    pub open: String,
    pub purpose: bool,
    pub graph: Option<GraphId>,
    pub map: bool,
    /// Captures with a screenshot. Names can't be redacted inside a picture, so they are opt-in.
    pub pictures: Vec<CaptureId>,
    pub hidden: Vec<EntityId>,
    pub hidden_facts: Vec<HiddenFact>,
}

impl Report {
    /// Validates and normalises the report.
    pub fn check(mut self) -> Result<Self, CaseError> {
        let conclusions = self.conclusions.len() <= MOST_CONCLUSIONS
            && self.conclusions.iter().all(|c| {
                c.evidence.len() <= MOST_EVIDENCE
                    && c.text.len() <= LONGEST_TEXT
                    && c.why.len() <= LONGEST_LINE
            });
        if !conclusions
            || self.title.len().max(self.author.len()) > LONGEST_LINE
            || self.summary.len().max(self.open.len()) > LONGEST_TEXT
            || self.hidden.len() + self.hidden_facts.len() + self.pictures.len() > MOST_HIDDEN
        {
            return Err(CaseError::TooLarge);
        }
        self.title = tidy(&self.title);
        self.author = tidy(&self.author);
        self.summary = clean_text(&self.summary);
        self.open = clean_text(&self.open);
        for c in &mut self.conclusions {
            c.text = clean_text(&c.text);
            c.why = tidy(&c.why);
            let mut seen = HashSet::new();
            c.evidence.retain(|e| seen.insert(*e));
        }
        self.hidden.sort_unstable();
        self.hidden.dedup();
        self.hidden_facts.sort_unstable();
        self.hidden_facts.dedup();
        self.pictures.sort_unstable();
        self.pictures.dedup();
        Ok(self)
    }

    /// Remaps ids for an import. References without a new id are dropped.
    #[must_use]
    pub fn renumbered(self, to: &Renumber<'_>) -> Self {
        let cited = |c: Cited| match c {
            Cited::Entity(id) => (to.entity)(id).map(Cited::Entity),
            Cited::Link(id) => (to.link)(id).map(Cited::Link),
            Cited::Capture(id) => (to.capture)(id).map(Cited::Capture),
            Cited::Run(id) => (to.run)(id).map(Cited::Run),
        };
        Self {
            conclusions: self
                .conclusions
                .into_iter()
                .map(|c| Conclusion {
                    evidence: c.evidence.into_iter().filter_map(cited).collect(),
                    ..c
                })
                .collect(),
            graph: self.graph.and_then(to.graph),
            pictures: self.pictures.into_iter().filter_map(to.capture).collect(),
            hidden: self.hidden.into_iter().filter_map(to.entity).collect(),
            hidden_facts: self
                .hidden_facts
                .into_iter()
                .filter_map(|f| {
                    Some(HiddenFact {
                        entity: (to.entity)(f.entity)?,
                        ..f
                    })
                })
                .collect(),
            ..self
        }
    }
}

pub struct Renumber<'f> {
    pub entity: &'f dyn Fn(EntityId) -> Option<EntityId>,
    pub link: &'f dyn Fn(LinkId) -> Option<LinkId>,
    pub capture: &'f dyn Fn(CaptureId) -> Option<CaptureId>,
    pub run: &'f dyn Fn(RunId) -> Option<RunId>,
    pub graph: &'f dyn Fn(GraphId) -> Option<GraphId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ShownName {
    #[serde(rename = "type")]
    pub kind: EntityType,
    /// `None` if redacted.
    pub text: Option<String>,
    /// Number of a redacted entity, per type from 1, stable across the report.
    pub number: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ShownClaim {
    /// `None` for the existence of the entity.
    pub property: Option<String>,
    pub value: Option<String>,
    pub maker: Maker,
    /// `None` for the user.
    pub source: Option<String>,
    pub page: Option<String>,
    pub confidence: Confidence,
    pub period: Period,
    pub at: i64,
    pub imported: bool,
    /// Number of a register the source was asked with.
    pub asked_with: Option<AskedWith>,
    /// SHA-256 of the raw reply.
    pub reply: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ShownCapture {
    pub page: String,
    pub title: String,
    pub at: i64,
    pub way: CaptureWay,
    pub hash: String,
    pub unchanged: bool,
    pub picture: Option<CapturePicture>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ShownRun {
    pub source: String,
    /// `None` if it was deleted.
    pub about: Option<ShownName>,
    pub at: i64,
    /// `None` while running.
    pub outcome: Option<Outcome>,
    pub problem: Option<Problem>,
    pub page: Option<String>,
    pub asked_with: Option<AskedWith>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "is", rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Exhibit {
    Entity {
        name: ShownName,
    },
    Link {
        from: ShownName,
        relation: String,
        to: ShownName,
    },
    Capture {
        about: ShownName,
        capture: Box<ShownCapture>,
    },
    Run {
        run: ShownRun,
    },
}

/// Numbered evidence. Listed once, even if cited several times.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ShownEvidence {
    /// Starts at 1.
    pub number: u32,
    pub cited: Cited,
    pub exhibit: Exhibit,
    pub confidence: Option<Confidence>,
    pub said: Vec<ShownClaim>,
    pub more: u32,
    /// Hidden properties.
    pub left_out: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Standing {
    Evidence,
    /// Only user input or an import, no proof.
    OnlyWords,
    Nothing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ShownConclusion {
    pub text: String,
    pub odds: Option<Odds>,
    pub basis: Option<Basis>,
    pub why: String,
    pub standing: Standing,
    pub evidence: Vec<u32>,
    /// Cited evidence that no longer exists.
    pub gone: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ShownSource {
    pub name: String,
    pub origin: Option<String>,
    pub lookups: u32,
    pub first: i64,
    pub last: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct DrawnEntity {
    pub name: ShownName,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct DrawnLink {
    pub from: u32,
    pub to: u32,
    pub relation: String,
    pub confidence: Confidence,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct DrawnGraph {
    /// Empty if there are too many.
    pub entities: Vec<DrawnEntity>,
    pub links: Vec<DrawnLink>,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct DrawnPlace {
    pub name: ShownName,
    /// `None` if only the country is known.
    pub point: Option<Point>,
    pub country: Option<String>,
    pub precision: Option<Precision>,
}

/// Report for a reader. Must not contain hidden items in any form.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ReportView {
    pub language: Language,
    pub title: String,
    pub author: String,
    pub at: i64,
    pub summary: String,
    pub conclusions: Vec<ShownConclusion>,
    pub open: String,
    pub purpose: String,
    pub out_of_scope: String,
    pub evidence: Vec<ShownEvidence>,
    /// All lookups in order, including failed ones.
    pub checked: Vec<ShownRun>,
    pub sources: Vec<ShownSource>,
    pub graph: Option<DrawnGraph>,
    pub map: Option<Vec<DrawnPlace>>,
    /// Number of hidden names and properties.
    pub left_out: u32,
}

/// Something the report discloses and the user can hide.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ReportItem {
    pub entity: EntityId,
    #[serde(rename = "type")]
    pub kind: EntityType,
    pub display: String,
    /// Property name, or `None` for the entity with all its details.
    pub property: Option<String>,
    pub values: Vec<String>,
    pub personal: bool,
    pub hidden: bool,
    /// Still visible, but may point to a hidden person.
    pub near: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum OwnText {
    Title,
    Author,
    Summary,
    /// Conclusion number, from 1.
    Conclusion(u32),
    Open,
    Purpose,
}

/// Rendered report plus warnings for the author.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ReportBuilt {
    /// The only part that may leave the app.
    pub view: ReportView,
    /// For the author only: contains the hidden names.
    pub items: Vec<ReportItem>,
    /// Places where the author's own text was redacted.
    pub struck: Vec<OwnText>,
    /// Screenshots dropped because of the size limit.
    pub pictures_left: u32,
}

/// Citable items other than entities and links.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Citable {
    pub captures: Vec<CaptureRow>,
    pub runs: Vec<ListedRun>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ListedRun {
    pub id: RunId,
    pub source: String,
    /// `None` if it was deleted.
    pub about: Option<String>,
    pub at: i64,
    pub outcome: Outcome,
}

pub fn citable(case: &dyn Case) -> Result<Citable, CaseError> {
    let names: HashMap<EntityId, String> = case
        .entities(None, u32::MAX)?
        .into_iter()
        .map(|e| (e.id, e.display))
        .collect();
    let data = case.contents(false)?;
    let tops = tops(data.merges.iter().map(|m| (m.merged, m.kept)));
    let runs = data.runs.into_iter().rev().filter_map(|r| {
        Some(ListedRun {
            id: r.id,
            source: r.source_name,
            about: r.input.and_then(|i| names.get(&top(&tops, i)).cloned()),
            at: r.started,
            outcome: r.outcome?,
        })
    });
    Ok(Citable {
        captures: case.captures()?,
        runs: runs.collect(),
    })
}

fn tops(merges: impl Iterator<Item = (EntityId, EntityId)>) -> HashMap<EntityId, EntityId> {
    merges.collect()
}
/// Resolves merges. They can't form a cycle.
fn top(merges: &HashMap<EntityId, EntityId>, id: EntityId) -> EntityId {
    std::iter::successors(Some(id), |id| merges.get(id).copied())
        .last()
        .unwrap_or(id)
}

/// Types that are not personal data by themselves. Anything else may be, including custom types.
const NOT_PERSONAL: [EntityType; 10] = [
    EntityType::DOMAIN,
    EntityType::IP,
    EntityType::ASN,
    EntityType::NETBLOCK,
    EntityType::URL,
    EntityType::CERTIFICATE,
    EntityType::COMPANY,
    EntityType::FILE_HASH,
    EntityType::MALWARE,
    EntityType::VULNERABILITY,
];
/// Properties that may be personal data on any type.
const PERSONAL: [&str; 20] = [
    "bio",
    "born",
    "camera_serial",
    "city",
    "control",
    "copyright",
    "credit",
    "died",
    "gps_time",
    "lens_serial",
    "location",
    "manager",
    "name",
    "occupation",
    "other_name",
    "phone_number",
    "precision",
    "subject",
    "taken",
    "works_at",
];

fn is_personal(kind: &EntityType, property: &str, values: &BTreeSet<&str>) -> bool {
    !NOT_PERSONAL.contains(kind) || PERSONAL.contains(&property) || values.iter().any(|v| v.contains('@'))
}

/// Case data used by the report.
struct Parts<'c> {
    case: &'c dyn Case,
    entities: HashMap<EntityId, EntityRow>,
    links: HashMap<LinkId, LinkRow>,
    runs: HashMap<RunId, RunData>,
    merges: HashMap<EntityId, EntityId>,
    numbers: HashMap<EntityId, u32>,
    hidden_facts: HashSet<(EntityId, String)>,
    /// Entities named in the report, for the list of what can be hidden.
    named: BTreeSet<EntityId>,
    facts: BTreeMap<(EntityId, String), BTreeSet<String>>,
}

impl Parts<'_> {
    fn name(&mut self, id: EntityId) -> Option<ShownName> {
        let id = top(&self.merges, id);
        let e = self.entities.get(&id)?;
        self.named.insert(id);
        let number = self.numbers.get(&id).copied();
        Some(ShownName {
            kind: e.kind.clone(),
            text: number.is_none().then(|| e.display.clone()),
            number,
        })
    }

    fn run(&mut self, id: RunId) -> Option<ShownRun> {
        let r = self.runs.get(&id)?.clone();
        Some(ShownRun {
            source: r.source_name,
            about: r.input.and_then(|i| self.name(i)),
            at: r.started,
            outcome: r.outcome,
            problem: r.problem,
            page: r.page,
            asked_with: r.asked_with,
        })
    }

    /// Deduplicated statements with their latest date, without hidden ones.
    fn claims(
        &mut self,
        about: Option<EntityId>,
        claims: Vec<ClaimRow>,
    ) -> Result<(Vec<ShownClaim>, u32, u32), CaseError> {
        let mut left_out = BTreeSet::new();
        let mut last: BTreeMap<_, ClaimRow> = BTreeMap::new();
        for c in claims {
            if let (Some(id), Some(property), Some(value)) = (about, &c.property, &c.value) {
                let known = self.facts.entry((id, property.clone())).or_default();
                known.insert(value.clone());
                if self.numbers.contains_key(&id) || self.hidden_facts.contains(&(id, property.clone())) {
                    left_out.insert(property.clone());
                    continue;
                }
            }
            let key = (
                c.property.clone(),
                c.value.clone(),
                c.source.clone(),
                c.page.clone(),
                c.asked_with.as_ref().map(|w| w.number.clone()),
                c.period,
            );
            if last.get(&key).is_none_or(|l| l.fetched_at <= c.fetched_at) {
                last.insert(key, c);
            }
        }
        let mut claims: Vec<ClaimRow> = last.into_values().collect();
        claims.sort_by_key(|c| (c.property.is_some(), std::cmp::Reverse(c.fetched_at), c.id));
        let more = claims.len().saturating_sub(MOST_SAID);
        claims.truncate(MOST_SAID);
        let ids: Vec<ClaimId> = claims.iter().filter(|c| c.has_reply).map(|c| c.id).collect();
        let mut hashes: HashMap<ClaimId, String> = self.case.reply_hashes(&ids)?.into_iter().collect();
        let said = claims.into_iter().map(|c| ShownClaim {
            reply: hashes.remove(&c.id),
            property: c.property,
            value: c.value,
            maker: c.maker,
            source: c.source,
            page: c.page,
            confidence: c.confidence,
            period: c.period,
            at: c.fetched_at,
            imported: c.imported,
            asked_with: c.asked_with,
        });
        Ok((said.collect(), count(more), count(left_out.len())))
    }

    /// Resolves a citation and whether it is proven.
    fn exhibit(&mut self, cited: Cited, pictures: &HashSet<CaptureId>) -> Result<Option<Shown>, CaseError> {
        let proves = |claims: &[ClaimRow]| claims.iter().any(|c| c.run.is_some() && !c.imported);
        Ok(match cited {
            Cited::Entity(id) => {
                let id = top(&self.merges, id);
                let Some(name) = self.name(id) else {
                    return Ok(None);
                };
                let details = self.case.entity(id)?;
                let solid = proves(&details.claims);
                let (said, more, left_out) = self.claims(Some(id), details.claims)?;
                Some(Shown {
                    exhibit: Exhibit::Entity { name },
                    confidence: Some(details.entity.support.confidence),
                    said,
                    more,
                    left_out,
                    solid,
                })
            }
            Cited::Link(id) => {
                let Some(link) = self.links.get(&id).cloned() else {
                    return Ok(None);
                };
                let (Some(from), Some(to)) = (self.name(link.from), self.name(link.to)) else {
                    return Ok(None);
                };
                let claims = self.case.link_claims(id)?;
                let solid = proves(&claims);
                let (said, more, left_out) = self.claims(None, claims)?;
                Some(Shown {
                    exhibit: Exhibit::Link {
                        from,
                        relation: link.relation,
                        to,
                    },
                    confidence: Some(link.support.confidence),
                    said,
                    more,
                    left_out,
                    solid,
                })
            }
            Cited::Capture(id) => {
                let content = match self.case.capture(id) {
                    Err(CaseError::NotFound) => return Ok(None),
                    found => found?,
                };
                let Some(about) = self.name(content.row.entity) else {
                    return Ok(None);
                };
                Some(Shown {
                    solid: content.unchanged,
                    exhibit: Exhibit::Capture {
                        capture: Box::new(ShownCapture {
                            page: content.row.page,
                            title: content.row.title,
                            at: content.row.at,
                            way: content.row.way,
                            hash: content.row.hash,
                            unchanged: content.unchanged,
                            // The screenshot may show a hidden name.
                            picture: content
                                .picture
                                .filter(|_| about.text.is_some() && pictures.contains(&id)),
                        }),
                        about,
                    },
                    confidence: None,
                    said: Vec::new(),
                    more: 0,
                    left_out: 0,
                })
            }
            Cited::Run(id) => self.run(id).map(|run| Shown {
                // A failed lookup proves nothing.
                solid: matches!(
                    run.outcome,
                    Some(Outcome::Found | Outcome::NothingFound | Outcome::PartlyDone)
                ),
                exhibit: Exhibit::Run { run },
                confidence: None,
                said: Vec::new(),
                more: 0,
                left_out: 0,
            }),
        })
    }

    fn graph(&mut self, graph: GraphId) -> Result<(DrawnGraph, Vec<EntityId>), CaseError> {
        let mut at = self.case.positions(graph)?;
        at.retain(|p| self.entities.contains_key(&p.entity));
        let all = count(if graph == GraphId::MAIN {
            self.entities.len()
        } else {
            at.len()
        });
        let mut drawn = DrawnGraph {
            count: all,
            ..DrawnGraph::default()
        };
        if at.len() > MOST_DRAWN {
            return Ok((drawn, Vec::new()));
        }
        let places: HashMap<EntityId, u32> = at.iter().map(|p| p.entity).zip(0..).collect();
        for p in &at {
            if let Some(name) = self.name(p.entity) {
                drawn.entities.push(DrawnEntity { name, x: p.x, y: p.y });
            }
        }
        let mut links: Vec<&LinkRow> = self.links.values().collect();
        links.sort_by_key(|l| l.id);
        for l in links {
            if let (Some(from), Some(to)) = (places.get(&l.from), places.get(&l.to)) {
                drawn.links.push(DrawnLink {
                    from: *from,
                    to: *to,
                    relation: l.relation.clone(),
                    confidence: l.support.confidence,
                });
            }
        }
        Ok((drawn, at.iter().map(|p| p.entity).collect()))
    }

    /// Places of the cited entities. Hidden ones are skipped, as a place could identify them.
    fn map(&mut self, about: &HashSet<EntityId>) -> Result<Vec<DrawnPlace>, CaseError> {
        let hidden = |id: &EntityId| self.numbers.contains_key(id);
        let secret = |id: EntityId, property: &str| self.hidden_facts.contains(&(id, property.to_owned()));
        let mut found = places(self.case)?.items;
        found.retain(|p| {
            about.contains(&p.entity)
                && !hidden(&p.entity)
                && !p.location.as_ref().is_some_and(hidden)
                && !(p.location.is_none() && secret(p.entity, "country"))
                && !p.links.iter().any(|l| {
                    self.links
                        .get(l)
                        .is_some_and(|l| hidden(&l.from) || hidden(&l.to))
                })
        });
        Ok(found
            .into_iter()
            .filter_map(|p| {
                Some(DrawnPlace {
                    name: self.name(p.entity)?,
                    point: p.point,
                    country: p.country,
                    precision: p.precision,
                })
            })
            .collect())
    }

    /// Collected before redaction, so the names are complete.
    fn items(&self, black: &Blackout) -> Vec<ReportItem> {
        let mut items = Vec::new();
        for id in &self.named {
            let Some(e) = self.entities.get(id) else { continue };
            let hidden = self.numbers.contains_key(id);
            items.push(ReportItem {
                entity: *id,
                kind: e.kind.clone(),
                display: e.display.clone(),
                property: None,
                values: Vec::new(),
                personal: !NOT_PERSONAL.contains(&e.kind),
                hidden,
                near: !hidden && black.is_near(&e.display),
            });
            if hidden {
                continue;
            }
            let facts = self.facts.range((*id, String::new())..);
            for ((_, property), values) in facts.take_while(|((of, _), _)| of == id) {
                let hidden = self.hidden_facts.contains(&(*id, property.clone()));
                items.push(ReportItem {
                    entity: *id,
                    kind: e.kind.clone(),
                    display: e.display.clone(),
                    property: Some(property.clone()),
                    personal: is_personal(&e.kind, property, &values.iter().map(String::as_str).collect()),
                    values: values.iter().cloned().collect(),
                    hidden,
                    near: !hidden && values.iter().any(|v| black.is_near(v)),
                });
            }
        }
        items
    }
}

struct Shown {
    exhibit: Exhibit,
    confidence: Option<Confidence>,
    said: Vec<ShownClaim>,
    more: u32,
    left_out: u32,
    solid: bool,
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Collects hidden entities with all their names and identifiers.
fn blackout(case: &dyn Case, m: &Parts<'_>) -> Result<Blackout, CaseError> {
    let mut black = Blackout::default();
    for id in m.numbers.keys() {
        let Some(e) = m.entities.get(id) else { continue };
        black.value(&e.kind, &e.display);
        let (value, official) = told(e);
        black.value(&e.kind, value);
        if let Some((_, number)) = official.split_once(':') {
            black.text(number);
        }
        let details = case.entity(*id)?;
        for other in &details.merges {
            black.value(&e.kind, &other.display);
        }
        for c in &details.claims {
            match (c.property.as_deref(), &c.value) {
                (Some("name" | "other_name"), Some(value)) => black.value(&e.kind, value),
                (Some("phone_number"), Some(value)) => black.value(&EntityType::PHONE, value),
                (Some("born" | "died" | "camera_serial" | "lens_serial"), Some(value)) => black.text(value),
                (Some(_), Some(value)) if value.contains('@') => black.value(&EntityType::EMAIL, value),
                _ => {}
            }
        }
    }
    // Hidden values are redacted everywhere, except very short ones.
    for (id, property) in &m.hidden_facts {
        let cited = m.facts.get(&(*id, property.clone())).into_iter().flatten();
        let mut values: BTreeSet<String> = cited.cloned().collect();
        // A lookup can name a number that no cited entity shows.
        if m.entities.contains_key(id) {
            let claims = case.entity(*id)?.claims;
            let mine = claims
                .into_iter()
                .filter(|c| c.property.as_ref() == Some(property));
            values.extend(mine.filter_map(|c| c.value));
        }
        for value in values.iter().filter(|v| v.chars().count() > 2) {
            black.text(value);
            black.text(&value.split_whitespace().collect::<String>());
        }
    }
    for r in m.runs.values() {
        let hidden = r
            .input
            .is_some_and(|i| m.numbers.contains_key(&top(&m.merges, i)));
        if let Some(with) = r.asked_with.as_ref().filter(|_| hidden) {
            black.text(with.number.split_once(':').map_or(&*with.number, |(_, n)| n));
        }
    }
    Ok(black)
}

/// Renders the report for a reader. Nothing is saved. Citations of deleted items are counted.
pub fn build_report(case: &dyn Case, report: Report, now: i64) -> Result<ReportBuilt, CaseError> {
    let report = report.check()?;
    let data = case.contents(true)?;
    let mut m = Parts {
        case,
        entities: case
            .entities(None, u32::MAX)?
            .into_iter()
            .map(|e| (e.id, e))
            .collect(),
        links: case
            .links(None, u32::MAX)?
            .into_iter()
            .map(|l| (l.id, l))
            .collect(),
        merges: tops(data.merges.iter().map(|m| (m.merged, m.kept))),
        runs: HashMap::new(),
        numbers: HashMap::new(),
        hidden_facts: HashSet::new(),
        named: BTreeSet::new(),
        facts: BTreeMap::new(),
    };
    let order: Vec<RunId> = data.runs.iter().map(|r| r.id).collect();
    m.runs = data.runs.into_iter().map(|r| (r.id, r)).collect();
    // Hiding an entity also hides everything merged into it.
    let hidden: BTreeSet<EntityId> = report.hidden.iter().map(|id| top(&m.merges, *id)).collect();
    let mut counted: HashMap<EntityType, u32> = HashMap::new();
    for id in hidden {
        if let Some(e) = m.entities.get(&id) {
            let n = counted.entry(e.kind.clone()).or_default();
            *n += 1;
            m.numbers.insert(id, *n);
        }
    }
    m.hidden_facts = report
        .hidden_facts
        .into_iter()
        .map(|f| (top(&m.merges, f.entity), f.property))
        .collect();

    let pictures: HashSet<CaptureId> = report.pictures.iter().copied().collect();
    let (mut room, mut pictures_left) = (MOST_PICTURES, 0);
    let mut numbers: HashMap<Cited, (u32, bool)> = HashMap::new();
    let mut evidence: Vec<ShownEvidence> = Vec::new();
    let mut conclusions = Vec::new();
    for c in report.conclusions {
        if c.text.is_empty() && c.evidence.is_empty() {
            continue;
        }
        let (mut used, mut gone) = (Vec::new(), 0);
        let mut standing = Standing::Nothing;
        for cited in c.evidence {
            let cited = match cited {
                Cited::Entity(id) => Cited::Entity(top(&m.merges, id)),
                other => other,
            };
            let (number, solid) = match numbers.entry(cited) {
                Entry::Occupied(known) => *known.get(),
                Entry::Vacant(new) => {
                    let Some(mut shown) = m.exhibit(cited, &pictures)? else {
                        gone += 1;
                        continue;
                    };
                    if let Exhibit::Capture { capture, .. } = &mut shown.exhibit {
                        let size = capture.picture.as_ref().map_or(0, |p| p.data.len());
                        if let Some(left) = room.checked_sub(size) {
                            room = left;
                        } else {
                            capture.picture = None;
                            pictures_left += 1;
                        }
                    }
                    let number = count(evidence.len() + 1);
                    evidence.push(ShownEvidence {
                        number,
                        cited,
                        exhibit: shown.exhibit,
                        confidence: shown.confidence,
                        said: shown.said,
                        more: shown.more,
                        left_out: shown.left_out,
                    });
                    *new.insert((number, shown.solid))
                }
            };
            if !used.contains(&number) {
                used.push(number);
            }
            standing = match standing {
                _ if solid => Standing::Evidence,
                Standing::Nothing => Standing::OnlyWords,
                other => other,
            };
        }
        conclusions.push(ShownConclusion {
            text: c.text,
            odds: c.odds,
            basis: c.basis,
            why: c.why,
            standing,
            evidence: used,
            gone,
        });
    }

    let mut about: HashSet<EntityId> = m.named.iter().copied().collect();
    let graph = match report.graph {
        // The graph may have been deleted.
        Some(id) if case.graphs()?.iter().any(|g| g.id == id) => {
            let (drawn, inside) = m.graph(id)?;
            about.extend(inside);
            Some(drawn)
        }
        _ => None,
    };
    let map = report.map.then(|| m.map(&about)).transpose()?;
    let checked: Vec<ShownRun> = order.iter().filter_map(|id| m.run(*id)).collect();
    let mut sources: BTreeMap<(String, Option<String>), ShownSource> = BTreeMap::new();
    for r in order.iter().filter_map(|id| m.runs.get(id)) {
        let s = sources
            .entry((r.source_name.clone(), r.origin.clone()))
            .or_insert_with(|| ShownSource {
                name: r.source_name.clone(),
                origin: r.origin.clone(),
                lookups: 0,
                first: r.started,
                last: r.started,
            });
        s.lookups += 1;
        s.first = s.first.min(r.started);
        s.last = s.last.max(r.started);
    }

    let black = blackout(case, &m)?;
    let items = m.items(&black);
    let left_out = count(items.iter().filter(|i| i.hidden).count());
    let (purpose, out_of_scope) = if report.purpose {
        (data.details.purpose, data.details.out_of_scope)
    } else {
        (String::new(), String::new())
    };
    let mut view = ReportView {
        language: report.language,
        title: report.title,
        author: report.author,
        at: now,
        summary: report.summary,
        conclusions,
        open: report.open,
        purpose,
        out_of_scope,
        evidence,
        checked,
        sources: sources.into_values().collect(),
        graph,
        map,
        left_out,
    };
    let struck = strike(&mut view, &black);
    Ok(ReportBuilt {
        view,
        items,
        struck,
        pictures_left,
    })
}

// ---- Redaction. Every field is destructured by name, so a new one can't be forgotten.

fn strike_name(name: &mut ShownName, black: &Blackout) {
    let ShownName {
        kind: _,
        text,
        number: _,
    } = name;
    if let Some(text) = text {
        black.strike(text);
    }
}

fn strike_all<'t>(texts: impl IntoIterator<Item = &'t mut String>, black: &Blackout) -> bool {
    let mut any = false;
    for text in texts {
        any |= black.strike(text);
    }
    any
}

fn strike_names(with: Option<&mut AskedWith>, black: &Blackout) {
    if let Some(with) = with {
        strike_all(&mut with.by, black);
    }
}

fn strike_run(run: &mut ShownRun, black: &Blackout) {
    let ShownRun {
        source,
        about,
        at: _,
        outcome: _,
        problem: _,
        page,
        asked_with,
    } = run;
    let number = asked_with.as_mut().map(|w| &mut w.number);
    strike_all([source].into_iter().chain(page).chain(number), black);
    strike_names(asked_with.as_mut(), black);
    if let Some(name) = about {
        strike_name(name, black);
    }
}

fn strike_evidence(e: &mut ShownEvidence, black: &Blackout) {
    let ShownEvidence {
        number: _,
        cited: _,
        exhibit,
        confidence: _,
        said,
        more: _,
        left_out: _,
    } = e;
    match exhibit {
        Exhibit::Entity { name } => strike_name(name, black),
        Exhibit::Link { from, relation, to } => {
            strike_name(from, black);
            strike_name(to, black);
            black.strike(relation);
        }
        Exhibit::Capture { about, capture } => {
            strike_name(about, black);
            let ShownCapture {
                page,
                title,
                at: _,
                way: _,
                hash: _,
                unchanged: _,
                picture: _,
            } = &mut **capture;
            strike_all([page, title], black);
        }
        Exhibit::Run { run } => strike_run(run, black),
    }
    for c in said {
        let ShownClaim {
            property,
            value,
            maker: _,
            source,
            page,
            confidence: _,
            period: _,
            at: _,
            imported: _,
            asked_with,
            reply: _,
        } = c;
        if let Some(with) = asked_with {
            black.strike(&mut with.number);
        }
        strike_names(asked_with.as_mut(), black);
        strike_all([property, value, source, page].into_iter().flatten(), black);
    }
}

fn strike(view: &mut ReportView, black: &Blackout) -> Vec<OwnText> {
    let ReportView {
        language: _,
        title,
        author,
        at: _,
        summary,
        conclusions,
        open,
        purpose,
        out_of_scope,
        evidence,
        checked,
        sources,
        graph,
        map,
        left_out: _,
    } = view;
    let mut own = Vec::new();
    let mut note = |found: bool, at: OwnText| {
        if found {
            own.push(at);
        }
    };
    note(black.strike(title), OwnText::Title);
    note(black.strike(author), OwnText::Author);
    note(black.strike(summary), OwnText::Summary);
    for (c, number) in conclusions.iter_mut().zip(1..) {
        let ShownConclusion {
            text,
            odds: _,
            basis: _,
            why,
            standing: _,
            evidence: _,
            gone: _,
        } = c;
        note(strike_all([text, why], black), OwnText::Conclusion(number));
    }
    note(black.strike(open), OwnText::Open);
    note(strike_all([purpose, out_of_scope], black), OwnText::Purpose);
    evidence.iter_mut().for_each(|e| strike_evidence(e, black));
    checked.iter_mut().for_each(|r| strike_run(r, black));
    for s in sources {
        let ShownSource {
            name,
            origin,
            lookups: _,
            first: _,
            last: _,
        } = s;
        strike_all([name].into_iter().chain(origin), black);
    }
    if let Some(DrawnGraph {
        entities,
        links,
        count: _,
    }) = graph
    {
        for DrawnEntity { name, x: _, y: _ } in entities {
            strike_name(name, black);
        }
        strike_all(links.iter_mut().map(|l| &mut l.relation), black);
    }
    for DrawnPlace {
        name,
        point: _,
        country: _,
        precision: _,
    } in map.iter_mut().flatten()
    {
        strike_name(name, black);
    }
    own
}
