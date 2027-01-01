//! Name search: the source returns candidates, and only the picked ones are saved.

use crate::{CaseError, Engine, Open, RunOptions, RunStart, Saved};
use osint_model::{Entity, EntityId, Finding, Found, Outcome, Problem};
use serde::Serialize;
use std::{
    collections::{BTreeSet, HashSet},
    sync::{Arc, PoisonError},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Batch {
    pub findings: Vec<Finding>,
    pub reply: Option<Arc<[u8]>>,
    pub fetched_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// Empty if none of them matched.
    pub batches: Vec<Batch>,
    pub same: Option<Entity>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Candidate {
    pub name: String,
    /// Distinguishes namesakes: `lei:` plus the number.
    pub id: Option<String>,
    pub facts: Vec<(String, String)>,
    pub links: Vec<(String, String)>,
}

/// Candidates of a search. Not in the case yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Candidates {
    /// Only the latest list can be picked from.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub list: u64,
    pub outcome: Outcome,
    pub problem: Option<Problem>,
    pub detail: Option<String>,
    pub found: Vec<Candidate>,
}

pub(crate) struct Held {
    list: u64,
    case: u64,
    start: RunStart,
    input: Entity,
    batches: Vec<Batch>,
    candidates: Vec<Entity>,
}

fn ends(f: &Finding) -> [Option<&Entity>; 2] {
    match &f.found {
        Found::Entity(e) | Found::Property(e, _) => [Some(e), None],
        Found::Link { from, to, .. } => [Some(from), Some(to)],
    }
}

fn who(batches: &[Batch], input: &Entity) -> Vec<Entity> {
    let mut seen = HashSet::new();
    let all = batches.iter().flat_map(|b| &b.findings).flat_map(ends).flatten();
    all.filter(|e| e.kind() == input.kind() && e.value() != input.value() && seen.insert(*e))
        .cloned()
        .collect()
}

fn describe(e: &Entity, batches: &[Batch]) -> Candidate {
    let mut c = Candidate {
        name: e.display().to_owned(),
        id: (!e.value().starts_with('?')).then(|| e.value().to_owned()),
        facts: Vec::new(),
        links: Vec::new(),
    };
    for f in batches.iter().flat_map(|b| &b.findings) {
        match &f.found {
            Found::Property(of, p) if of == e => {
                let fact = (p.name.clone(), p.value.clone());
                if !c.facts.contains(&fact) {
                    c.facts.push(fact);
                }
            }
            Found::Link {
                from, to, relation, ..
            } if from == e => {
                let link = (relation.clone(), to.display().to_owned());
                if !c.links.contains(&link) {
                    c.links.push(link);
                }
            }
            _ => {}
        }
    }
    c
}

/// Findings about the picked candidates and whatever they lead to. Anything that mentions a rejected one is
/// dropped.
fn belonging(batches: &[Batch], picked: &[Entity], left_out: &HashSet<&Entity>) -> Vec<Batch> {
    let findings: Vec<&Finding> = batches
        .iter()
        .flat_map(|b| &b.findings)
        .filter(|f| !ends(f).into_iter().flatten().any(|e| left_out.contains(e)))
        .collect();
    let mut mine: HashSet<&Entity> = picked.iter().collect();
    loop {
        let before = mine.len();
        for f in &findings {
            let both = ends(f);
            if both.into_iter().flatten().any(|e| mine.contains(e)) {
                mine.extend(both.into_iter().flatten());
            }
        }
        if mine.len() == before {
            break;
        }
    }
    let keep = |f: &&Finding| {
        let mut all = ends(f).into_iter().flatten();
        all.all(|e| mine.contains(e) && !left_out.contains(e))
    };
    batches
        .iter()
        .map(|b| Batch {
            findings: b.findings.iter().filter(keep).cloned().collect(),
            ..b.clone()
        })
        .filter(|b| !b.findings.is_empty())
        .collect()
}

impl Engine {
    /// Searches by name without saving anything.
    pub async fn find_candidates(
        &self,
        source: &str,
        entity: EntityId,
        options: RunOptions,
    ) -> Result<Candidates, CaseError> {
        let (case_number, case) = {
            let current = self.current();
            let Open { number, case, .. } = current.as_ref().ok_or(CaseError::NoneOpen)?;
            (*number, Arc::clone(case))
        };
        if case.is_read_only() {
            return Err(CaseError::ReadOnly);
        }
        let row = case.entity(entity)?.entity;
        let input = Entity::stored(row.kind, &row.value, &row.display).map_err(|_| CaseError::Damaged)?;
        let quiet = case.is_protected();
        // Keeps the case open until we're done.
        drop(case);
        let (start, batches, end) = self
            .runs
            .candidates(source, (row.id, input.clone()), options, quiet)
            .await?;
        let candidates = who(&batches, &input);
        let list = self.counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let answer = Candidates {
            list,
            outcome: end.0,
            problem: end.1.as_ref().map(|e| e.problem),
            detail: end.1.and_then(|e| e.detail),
            found: candidates.iter().map(|e| describe(e, &batches)).collect(),
        };
        *self.held.lock().unwrap_or_else(PoisonError::into_inner) = Some(Held {
            list,
            case: case_number,
            start,
            input,
            batches,
            candidates,
        });
        Ok(answer)
    }

    /// Saves the picked candidates as one undoable step. An empty pick records "none of them".
    ///
    /// `same` merges the single picked candidate with the entity that was looked up. The picked one is shown,
    /// because it has the official number.
    pub fn choose(&self, list: u64, picked: &BTreeSet<u32>, same: bool) -> Result<Saved, CaseError> {
        let (number, case) = {
            let current = self.current();
            let open = current.as_ref().ok_or(CaseError::NoneOpen)?;
            (open.number, Arc::clone(&open.case))
        };
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let h = held
            .as_ref()
            .filter(|h| h.list == list && h.case == number)
            .ok_or(CaseError::NotFound)?;
        let mine: Option<Vec<Entity>> = picked
            .iter()
            .map(|i| h.candidates.get(usize::try_from(*i).ok()?).cloned())
            .collect();
        let mine = mine
            .filter(|m| !same || m.len() == 1)
            .ok_or(CaseError::NotAllowed)?;
        let mut left_out: HashSet<&Entity> = h.candidates.iter().filter(|e| !mine.contains(e)).collect();
        // Properties of the bare name can't be attributed to a candidate.
        left_out.insert(&h.input);
        let choice = Choice {
            batches: belonging(&h.batches, &mine, &left_out),
            same: mine.first().filter(|_| same).cloned(),
        };
        let saved = case.add_choice(&h.start, &choice)?;
        *held = None;
        Ok(saved)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed test should stop")]

    use super::*;
    use osint_model::{Confidence, EntityType, Identity, Property};

    fn company(number: &str) -> Entity {
        let identity = Identity::Official {
            register: "lei",
            number,
        };
        Entity::named(EntityType::COMPANY, "Harbour", identity).unwrap()
    }
    fn says(found: Found) -> Finding {
        Finding::new(found, Confidence::Likely)
    }
    fn at(from: &Entity, to: &Entity) -> Finding {
        says(Found::Link {
            from: from.clone(),
            to: to.clone(),
            relation: "located_in".into(),
            share: None,
        })
    }

    #[test]
    fn only_what_belongs_to_the_picked_ones_is_kept() {
        let (a, b, c) = (company("A1"), company("B2"), company("C3"));
        let place = Entity::new(EntityType::ADDRESS, "Sample Quay 1").unwrap();
        let other = Entity::new(EntityType::ADDRESS, "Sample Quay 2").unwrap();
        let named = says(Found::Property(
            place.clone(),
            Property::new("country", "UA").unwrap(),
        ));
        let all = vec![Batch {
            findings: vec![
                says(Found::Entity(a.clone())),
                at(&a, &place),
                at(&b, &place),
                named.clone(),
                at(&b, &other),
                at(&c, &a),
            ],
            reply: None,
            fetched_at: 1,
        }];
        let input = Entity::named(EntityType::COMPANY, "Harbour", Identity::Within("x")).unwrap();
        assert_eq!(who(&all, &input), [a.clone(), b.clone(), c.clone()]);
        assert_eq!(describe(&b, &all).links.len(), 2);
        let kept = belonging(&all, std::slice::from_ref(&a), &HashSet::from([&b, &c, &input]));
        assert_eq!(kept.len(), 1);
        assert_eq!(
            kept[0].findings,
            [says(Found::Entity(a.clone())), at(&a, &place), named]
        );
        assert!(belonging(&all, &[], &HashSet::from([&a, &b, &c, &input])).is_empty());
    }
}
