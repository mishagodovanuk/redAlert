//! Findings the user read on a web page. Stored like a lookup of the source the page belongs to.

use crate::{CaptureKept, CaseError, Engine, LibraryError, NewCapture, RunStart, Saved};
use osint_model::{
    CaptureWay, Confidence, Entity, EntityId, EntityType, Finding, Found, Identity, InvalidValue, Property,
    with_derived,
};
use serde::Deserialize;

const MOST: usize = 1000;
const LONGEST_QUOTE: usize = 1 << 20;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PageResult {
    pub page: String,
    /// All of them get linked to the input.
    pub found: Vec<PageEntity>,
    /// E.g. `related_to`.
    pub relation: String,
    /// Property of the input: name and value.
    pub fact: Option<(String, String)>,
    /// Quoted passage, kept as evidence.
    pub quote: Option<String>,
    /// Screenshot (PNG or JPEG, Base64), saved as a capture.
    #[serde(default)]
    pub picture: Option<String>,
    pub confidence: Confidence,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PageEntity {
    #[serde(rename = "type")]
    pub kind: EntityType,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageRead {
    /// As normalised by [`page_address`].
    pub page: String,
    /// Empty if the user looked and found nothing.
    pub findings: Vec<Finding>,
    pub quote: Option<String>,
    pub capture: Option<CaptureKept>,
}

/// Canonical address, `None` if it is not http(s).
#[must_use]
pub fn page_address(text: &str) -> Option<String> {
    let page = Entity::new(EntityType::URL, text).ok()?.value().to_owned();
    (page.starts_with("https://") || page.starts_with("http://")).then_some(page)
}

impl Engine {
    /// Saves findings from a page as one undoable step.
    pub fn add_page(&self, source: &str, entity: EntityId, result: PageResult) -> Result<Saved, CaseError> {
        let case = self.case()?;
        let source = self.library().and_then(|l| l.get(source)).map_err(|e| match e {
            LibraryError::NotFound => CaseError::NotFound,
            e => CaseError::Storage(Box::new(e)),
        })?;
        let page = page_address(&result.page).ok_or(InvalidValue)?;
        let quote = result.quote.filter(|q| !q.trim().is_empty());
        if result.found.len() > MOST || quote.as_ref().is_some_and(|q| q.len() > LONGEST_QUOTE) {
            return Err(CaseError::TooLarge);
        }
        let capture = result
            .picture
            .map(|picture| {
                NewCapture {
                    page: page.clone(),
                    title: String::new(),
                    picture: Some(picture),
                    text: None,
                }
                .check(CaptureWay::Hand)
            })
            .transpose()?;
        let row = case.entity(entity)?.entity;
        let input = Entity::stored(row.kind, &row.value, &row.display).map_err(|_| CaseError::Damaged)?;
        // The same name twice on one page is the same person or company.
        let scope = self.new_scope();
        let mut findings = Vec::new();
        for PageEntity { kind, value } in result.found {
            let to = if kind.needs_identity() {
                Entity::named(kind, &value, Identity::Within(&scope))?
            } else {
                Entity::new(kind, &value)?
            };
            // The input itself may be among the findings. Don't link it to itself.
            let found = if to.kind() == input.kind() && to.value() == input.value() {
                Found::Entity(to)
            } else {
                Found::Link {
                    from: input.clone(),
                    to,
                    relation: result.relation.clone(),
                    share: None,
                }
            };
            findings.push(Finding::new(found, result.confidence));
        }
        if let Some((name, value)) = result.fact {
            let property = Property::new(&name, &value).ok_or(InvalidValue)?;
            findings.push(Finding::new(Found::Property(input, property), result.confidence));
        }
        let start = RunStart {
            source: source.row.id,
            source_name: source.row.name,
            revision: source.row.revision,
            origin: source.record.origin,
            input: entity,
        };
        let findings = with_derived(findings);
        case.add_page(
            &start,
            &PageRead {
                page,
                findings,
                quote,
                capture,
            },
        )
    }
}
