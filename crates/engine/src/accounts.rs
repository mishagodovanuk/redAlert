//! Accounts in a case that may share an owner. Suggestions only.
//!
//! Accounts are never merged: two accounts of one person are still two accounts.

use osint_model::{Confidence, EntityId, EntityRow, EntityType, LinkRow};
use serde::Serialize;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap, HashSet},
};

pub(crate) const SAME_OWNER: &str = "same_owner";
const BOTH_WAYS: &str = "linked_both_ways";
const NAMES: &[&str] = &["lists", "moved_to", BOTH_WAYS];
/// A page shared by more accounts than this is not a personal page.
const MOST_OF_A_PAGE: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Tied {
    EachOther,
    BothWays,
    SamePage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AccountPair {
    pub one: EntityId,
    pub other: EntityId,
    /// Capped at `Likely`, and never above the weakest link it is based on.
    pub confidence: Confidence,
    pub why: Vec<Tied>,
}

/// Candidate pairs, best first. Pairs that already have the link are skipped.
pub(crate) fn pairs(rows: &[EntityRow], links: &[LinkRow]) -> Vec<AccountPair> {
    let accounts: HashSet<EntityId> = rows
        .iter()
        .filter(|e| e.kind == EntityType::ACCOUNT && !e.shared)
        .map(|e| e.id)
        .collect();
    let used_by_many: HashSet<EntityId> = rows.iter().filter(|e| e.shared).map(|e| e.id).collect();
    let key = |a: EntityId, b: EntityId| (a.min(b), a.max(b));

    let mut settled = HashSet::new();
    let mut named: HashMap<(EntityId, EntityId), Confidence> = HashMap::new();
    let mut found: BTreeMap<(EntityId, EntityId), BTreeMap<Tied, Confidence>> = BTreeMap::new();
    let mut pages: BTreeMap<EntityId, BTreeMap<EntityId, Confidence>> = BTreeMap::new();
    let mut tie = |pair, why, sure: Confidence| {
        let best = found.entry(pair).or_default().entry(why).or_insert(sure);
        *best = sure.max(*best);
    };
    for l in links.iter().filter(|l| l.from != l.to) {
        let sure = l.support.confidence;
        let ends = (accounts.contains(&l.from), accounts.contains(&l.to));
        if ends == (true, true) {
            if l.relation == SAME_OWNER {
                settled.insert(key(l.from, l.to));
            } else if NAMES.contains(&l.relation.as_str()) {
                let best = named.entry((l.from, l.to)).or_insert(sure);
                *best = sure.max(*best);
            }
        }
        if l.relation == BOTH_WAYS {
            match ends {
                (true, true) => tie(key(l.from, l.to), Tied::BothWays, sure),
                (true, false) if !used_by_many.contains(&l.to) => {
                    pages.entry(l.to).or_default().insert(l.from, sure);
                }
                _ => {}
            }
        }
    }
    for ((a, b), one) in &named {
        if a < b
            && let Some(other) = named.get(&(*b, *a))
        {
            tie((*a, *b), Tied::EachOther, *one.min(other));
        }
    }
    for with in pages.values().filter(|w| w.len() <= MOST_OF_A_PAGE) {
        for (a, x) in with {
            for (b, y) in with.range(*a..).skip(1) {
                tie((*a, *b), Tied::SamePage, *x.min(y));
            }
        }
    }

    let mut all: Vec<AccountPair> = found
        .into_iter()
        .filter(|(pair, _)| !settled.contains(pair))
        .map(|((one, other), why)| AccountPair {
            one,
            other,
            confidence: why
                .values()
                .max()
                .copied()
                .unwrap_or(Confidence::Possible)
                .min(Confidence::Likely),
            why: why.into_keys().collect(),
        })
        .collect();
    all.sort_by_key(|p| (Reverse(p.confidence), Reverse(p.why.len()), p.one, p.other));
    all
}
