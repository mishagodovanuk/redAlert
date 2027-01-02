//! Recipe execution. Every lookup is an ordinary job.

use super::{
    JobId, JobState, RunOptions,
    jobs::{Runs, on_thread},
};
use crate::{Case, CaseError};
use osint_model::{EntityId, EntityRow, EntityType, Problem};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, sync::Arc};
use tokio_util::sync::CancellationToken;

/// Unique per process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, type = "number"))]
pub struct RecipeRunId(pub u64);

/// State of a recipe. Always complete, not a delta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RecipeStatus {
    pub run: RecipeRunId,
    pub name: String,
    pub state: JobState,
    /// Starts at 1. When finished, the last step that had any work.
    pub step: u32,
    pub steps: u32,
    pub lookups: u32,
    /// Entities skipped because of the step's limit.
    pub left: u32,
    /// Shared entities that were not followed.
    pub shared: u32,
    /// Set if it was cancelled or the case could not be read.
    pub problem: Option<Problem>,
}

/// Resolved step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Step {
    pub sources: Vec<String>,
    pub types: Vec<EntityType>,
    pub most: usize,
}

pub(super) struct RecipeWork {
    pub runs: Arc<Runs>,
    pub run: RecipeRunId,
    pub case_number: u64,
    pub case: Arc<dyn Case>,
    pub steps: Vec<Step>,
    pub options: RunOptions,
    pub stop: CancellationToken,
}

/// Round robin over the lists, so one large result doesn't crowd out the others.
fn in_turn(lists: Vec<Vec<EntityId>>) -> Vec<EntityId> {
    let mut lists: Vec<_> = lists.into_iter().map(Vec::into_iter).collect();
    let mut seen = HashSet::new();
    let mut all = Vec::new();
    while !lists.is_empty() {
        lists.retain_mut(|l| {
            let next = l.next();
            all.extend(next.filter(|id| seen.insert(*id)));
            next.is_some()
        });
    }
    all
}

impl RecipeWork {
    pub async fn go(self, start: Vec<EntityId>) {
        let ended = self.all_steps(start).await;
        let problem = if self.stop.is_cancelled() {
            Some(Problem::Cancelled)
        } else {
            ended.err().map(|_| Problem::NotSaved)
        };
        self.runs.update_recipe(self.run, |s| {
            s.state = JobState::Done;
            s.problem = problem;
        });
    }

    async fn all_steps(&self, start: Vec<EntityId>) -> Result<(), CaseError> {
        let mut looked_at: HashSet<EntityId> = start.iter().copied().collect();
        let mut inputs = start;
        for (i, step) in self.steps.iter().enumerate() {
            let number = u32::try_from(i + 1).unwrap_or(u32::MAX);
            self.runs.update_recipe(self.run, |s| s.step = number);
            let jobs = self.start(step, &inputs);
            let Some(next) = self.steps.get(i + 1) else {
                self.wait(&jobs).await;
                return Ok(());
            };
            self.wait(&jobs).await;
            if self.stop.is_cancelled() {
                return Ok(());
            }
            let found = self.found(&jobs, i > 0).await?;
            let mut fitting: Vec<EntityId> = Vec::new();
            let mut shared = 0;
            for row in found {
                if !next.types.contains(&row.kind) || looked_at.contains(&row.id) {
                    continue;
                }
                if row.shared {
                    shared += 1;
                } else {
                    fitting.push(row.id);
                }
            }
            let left = fitting.len().saturating_sub(next.most);
            fitting.truncate(next.most);
            self.runs.update_recipe(self.run, |s| {
                s.left += u32::try_from(left).unwrap_or(u32::MAX);
                s.shared += shared;
            });
            if fitting.is_empty() {
                return Ok(());
            }
            looked_at.extend(&fitting);
            inputs = fitting;
        }
        Ok(())
    }

    /// Queues the lookups of a step. Skips sources that don't accept the entity or no longer exist.
    fn start(&self, step: &Step, inputs: &[EntityId]) -> Vec<(EntityId, JobId)> {
        let mut jobs = Vec::new();
        for entity in inputs {
            for source in &step.sources {
                if self.stop.is_cancelled() {
                    return jobs;
                }
                let case = (self.case_number, Arc::clone(&self.case));
                let part = Some((self.run, &self.stop));
                if let Ok(all) = self.runs.queue(case, source, *entity, &self.options, part) {
                    jobs.extend(all.into_iter().map(|job| (*entity, job)));
                }
            }
        }
        let count = u32::try_from(jobs.len()).unwrap_or(u32::MAX);
        self.runs.update_recipe(self.run, |s| s.lookups += count);
        jobs
    }

    async fn wait(&self, jobs: &[(EntityId, JobId)]) {
        for (_, job) in jobs {
            self.runs.done(*job).await;
        }
    }

    /// Entities found by the lookups, round robin. Shared entities are not followed, except for the ones the
    /// user started with.
    async fn found(&self, jobs: &[(EntityId, JobId)], check: bool) -> Result<Vec<EntityRow>, CaseError> {
        let runs: Vec<_> = jobs
            .iter()
            .filter_map(|(entity, job)| Some((*entity, self.runs.run_of(*job)?)))
            .collect();
        let case = Arc::clone(&self.case);
        let work = move || {
            let inputs: Vec<EntityId> = runs.iter().map(|r| r.0).collect();
            let shared: HashSet<EntityId> = case
                .rows(&inputs)?
                .into_iter()
                .filter(|r| check && r.shared)
                .map(|r| r.id)
                .collect();
            let lists = runs
                .iter()
                .filter(|r| !shared.contains(&r.0))
                .map(|r| case.run_entities(r.1))
                .collect::<Result<Vec<_>, _>>()?;
            let order = in_turn(lists);
            let mut rows: std::collections::HashMap<_, _> =
                case.rows(&order)?.into_iter().map(|r| (r.id, r)).collect();
            let rows = order.iter().filter_map(|id| rows.remove(id)).collect();
            Ok((rows, shared.len()))
        };
        let (rows, shared) = on_thread(work).await?;
        self.runs.update_recipe(self.run, |s| {
            s.shared += u32::try_from(shared).unwrap_or(u32::MAX);
        });
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_source_gets_its_turn() {
        let lists = [vec![1, 2, 3, 4], vec![], vec![9], vec![2, 8]];
        let lists = lists.map(|l| l.into_iter().map(EntityId).collect()).to_vec();
        assert_eq!(in_turn(lists), [1, 9, 2, 8, 3, 4].map(EntityId));
    }
}
