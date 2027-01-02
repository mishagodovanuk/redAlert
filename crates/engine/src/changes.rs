//! Diff between two lookups of the same entity in the same source.
//!
//! "Gone" is only reported if the later lookup was complete, and "new" only if the earlier one was. Failed
//! lookups are not compared.

use crate::{Case, CaseError};
use osint_model::{EntityId, LinkId, Outcome, Period, RunId, RunRow};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashSet};

const MOST: usize = 500;

/// A claim of a run on a visible entity, merges resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunClaim {
    pub about: About,
    /// `None` for the existence of the entity.
    pub property: Option<String>,
    pub value: Option<String>,
    pub period: Period,
    pub fetched_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum About {
    Entity(EntityId),
    Link {
        id: LinkId,
        from: EntityId,
        to: EntityId,
        relation: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Said {
    /// `None` for the existence of the entity.
    pub value: Option<String>,
    pub period: Period,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Named {
    pub entity: EntityId,
    pub relation: Option<String>,
}

/// Claim that differs. Values found in both lookups are left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Difference {
    pub about: About,
    /// `None` for the entity itself.
    pub property: Option<String>,
    pub before: Vec<Said>,
    pub after: Vec<Said>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RunChanges {
    pub before: RunRow,
    pub after: RunRow,
    /// False if one of the lookups failed. The lists are empty then.
    pub compared: bool,
    /// Otherwise the earlier lookup may just have missed it.
    pub new_is_sure: bool,
    /// Otherwise the later lookup may just have missed it.
    pub gone_is_sure: bool,
    /// The later lookup was served from the cache, so it can't differ.
    pub same_reply: bool,
    /// The source was edited in between, which may explain a difference.
    pub edited: bool,
    /// At most 500.
    pub new: Vec<Named>,
    pub new_count: u32,
    /// At most 500.
    pub gone: Vec<Named>,
    pub gone_count: u32,
    /// At most 500. Doesn't repeat claims about new or gone entities.
    pub changed: Vec<Difference>,
    pub changed_count: u32,
    /// Entities in both, not counting the input.
    pub same: u32,
}

/// Lookups answered by the source itself, newest first. Findings the user picked or typed are excluded:
/// picking less is not a change at the source.
pub fn run_history(case: &dyn Case, entity: EntityId) -> Result<Vec<RunRow>, CaseError> {
    let mut runs = case.looks(entity)?;
    runs.retain(|r| r.whole);
    Ok(runs)
}

pub fn compare_runs(case: &dyn Case, before: RunId, after: RunId) -> Result<RunChanges, CaseError> {
    if before >= after {
        return Err(CaseError::NotAllowed);
    }
    let (first, old) = case.run(before)?;
    let (second, new) = case.run(after)?;
    let known: HashSet<RunId> = run_history(case, first.input)?.iter().map(|r| r.id).collect();
    // Different numbers mean different entries of the register.
    if first.source != second.source
        || about(&first) != about(&second)
        || !known.contains(&before)
        || !known.contains(&after)
    {
        return Err(CaseError::NotAllowed);
    }
    let input = case.rows(&[first.input])?.first().map_or(first.input, |e| e.id);
    Ok(compare(input, first, &old, second, &new))
}

/// What was looked up: a stated number, or an entity.
fn about(run: &RunRow) -> Result<&str, EntityId> {
    let stated = run.asked_with.as_ref().filter(|w| w.is_stated());
    stated.map(|w| w.number.as_str()).ok_or(run.input)
}

type Statements = BTreeMap<(About, Option<String>), BTreeSet<Said>>;

fn statements(claims: &[RunClaim]) -> Statements {
    let mut out = Statements::new();
    for c in claims {
        out.entry((c.about.clone(), c.property.clone()))
            .or_default()
            .insert(Said {
                value: c.value.clone(),
                period: c.period,
            });
    }
    out
}

/// All entities of a run and their relation to the input.
fn named(input: EntityId, claims: &[RunClaim]) -> BTreeMap<EntityId, Option<String>> {
    let mut out: BTreeMap<EntityId, Option<String>> = BTreeMap::new();
    for c in claims {
        match &c.about {
            About::Entity(id) => {
                out.entry(*id).or_default();
            }
            About::Link {
                from, to, relation, ..
            } => {
                for (one, other) in [(*from, *to), (*to, *from)] {
                    let known = out.entry(one).or_default();
                    if other == input && known.is_none() {
                        *known = Some(relation.clone());
                    }
                }
            }
        }
    }
    // The input itself always existed.
    out.remove(&input);
    out
}

fn only(of: &BTreeMap<EntityId, Option<String>>, not: &BTreeMap<EntityId, Option<String>>) -> Vec<Named> {
    of.iter()
        .filter(|(id, _)| !not.contains_key(id))
        .map(|(id, relation)| Named {
            entity: *id,
            relation: relation.clone(),
        })
        .collect()
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn answered(run: &RunRow) -> bool {
    run.outcome.is_some_and(|o| o != Outcome::CouldNotCheck)
}

fn complete(run: &RunRow) -> bool {
    matches!(run.outcome, Some(Outcome::Found | Outcome::NothingFound))
}

fn compare(input: EntityId, before: RunRow, old: &[RunClaim], after: RunRow, new: &[RunClaim]) -> RunChanges {
    let last = |claims: &[RunClaim]| claims.iter().map(|c| c.fetched_at).max();
    let compared = answered(&before) && answered(&after);
    let mut out = RunChanges {
        compared,
        new_is_sure: complete(&before),
        gone_is_sure: complete(&after),
        same_reply: compared && last(new).is_some_and(|at| last(old) == Some(at)),
        edited: before.revision != after.revision,
        new: Vec::new(),
        new_count: 0,
        gone: Vec::new(),
        gone_count: 0,
        changed: Vec::new(),
        changed_count: 0,
        same: 0,
        before,
        after,
    };
    if !compared {
        return out;
    }
    let (had, has) = (named(input, old), named(input, new));
    out.new = only(&has, &had);
    out.gone = only(&had, &has);
    out.same = count(has.len() - out.new.len());

    let whole: HashSet<EntityId> = out.new.iter().chain(&out.gone).map(|n| n.entity).collect();
    let told = |about: &About| match about {
        About::Entity(id) => whole.contains(id),
        About::Link { from, to, .. } => whole.contains(from) || whole.contains(to),
    };
    let (was, is) = (statements(old), statements(new));
    let nothing = BTreeSet::new();
    let keys: BTreeSet<_> = was.keys().chain(is.keys()).collect();
    out.changed = keys
        .into_iter()
        .filter(|(about, _)| !told(about))
        .filter_map(|key| {
            let (a, b) = (was.get(key).unwrap_or(&nothing), is.get(key).unwrap_or(&nothing));
            // Repeating that an entity exists is not news.
            let bare = matches!(key, (About::Entity(_), None));
            (a != b && !bare).then(|| Difference {
                about: key.0.clone(),
                property: key.1.clone(),
                before: a.difference(b).cloned().collect(),
                after: b.difference(a).cloned().collect(),
            })
        })
        .collect();

    out.new_count = count(out.new.len());
    out.gone_count = count(out.gone.len());
    out.changed_count = count(out.changed.len());
    out.new.truncate(MOST);
    out.gone.truncate(MOST);
    out.changed.truncate(MOST);
    out
}
