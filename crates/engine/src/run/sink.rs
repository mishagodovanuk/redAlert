use crate::{Batch, Case};
use osint_model::{Confidence, EntityType, Finding, Found, Outcome, Period, Problem, RunId};
use serde::Serialize;
use std::sync::{Arc, Mutex, PoisonError};

pub(super) trait Sink: Send + Sync {
    /// Saves a batch and returns the number of new claims.
    fn save(&self, findings: &[Finding], reply: Option<&[u8]>, fetched_at: i64) -> Result<u32, Problem>;
}

pub(super) struct RunSink {
    pub case: Arc<dyn Case>,
    pub run: RunId,
}

impl Sink for RunSink {
    fn save(&self, findings: &[Finding], reply: Option<&[u8]>, fetched_at: i64) -> Result<u32, Problem> {
        let saved = self.case.save(self.run, findings, reply, fetched_at);
        saved.map(|s| s.new_claims).map_err(|_| Problem::NotSaved)
    }
}

#[derive(Default)]
pub(super) struct Kept(pub Mutex<Vec<Batch>>);

impl Sink for Kept {
    fn save(&self, findings: &[Finding], reply: Option<&[u8]>, fetched_at: i64) -> Result<u32, Problem> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // Shared by all batches of a reply.
        let last = all.last().and_then(|b| b.reply.clone());
        let reply = reply.map(|r| last.filter(|l| **l == *r).unwrap_or_else(|| r.into()));
        all.push(Batch {
            findings: findings.to_vec(),
            reply,
            fetched_at,
        });
        Ok(0)
    }
}

/// Result of a test run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TestReport {
    pub outcome: Outcome,
    pub problem: Option<Problem>,
    /// Context of the problem, e.g. a host or status code.
    pub detail: Option<String>,
    pub found: Vec<TestFinding>,
    /// In request order.
    pub replies: Vec<TestReply>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TestFinding {
    #[serde(rename = "type")]
    pub kind: EntityType,
    pub entity: String,
    /// Property name or relation.
    pub says: Option<String>,
    /// Property value. For links the share in percent.
    pub value: Option<String>,
    pub to_type: Option<EntityType>,
    pub to: Option<String>,
    pub confidence: Confidence,
    pub period: Period,
    pub derived: bool,
    pub verdict: bool,
}

/// Untrusted. Render as text, never as HTML.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TestReply {
    pub request: String,
    pub address: String,
    pub status: Option<u16>,
    pub text: String,
    pub size: usize,
    /// Parsed reply as seen by the mapping, truncated. `None` if it couldn't be parsed.
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub data: Option<serde_json::Value>,
}

impl From<&Finding> for TestFinding {
    fn from(f: &Finding) -> Self {
        let (Found::Entity(e) | Found::Property(e, _) | Found::Link { from: e, .. }) = &f.found;
        let mut row = Self {
            kind: e.kind().clone(),
            entity: e.display().to_owned(),
            says: None,
            value: None,
            to_type: None,
            to: None,
            confidence: f.confidence,
            period: f.period,
            derived: f.derived,
            verdict: f.verdict,
        };
        match &f.found {
            Found::Entity(_) => {}
            Found::Property(_, p) => (row.says, row.value) = (Some(p.name.clone()), Some(p.value.clone())),
            Found::Link {
                to, relation, share, ..
            } => {
                row.says = Some(relation.clone());
                row.value = share.map(|s| s.to_string());
                (row.to_type, row.to) = (Some(to.kind().clone()), Some(to.display().to_owned()));
            }
        }
        row
    }
}

#[derive(Default)]
pub(super) struct TestSink {
    pub found: Mutex<Vec<TestFinding>>,
    pub replies: Mutex<Vec<TestReply>>,
}

impl Sink for TestSink {
    fn save(&self, findings: &[Finding], _: Option<&[u8]>, _: i64) -> Result<u32, Problem> {
        let mut all = self.found.lock().unwrap_or_else(PoisonError::into_inner);
        let before = all.len();
        for f in findings.iter().map(TestFinding::from) {
            if !all.contains(&f) {
                all.push(f);
            }
        }
        Ok(u32::try_from(all.len() - before).unwrap_or(u32::MAX))
    }
}
