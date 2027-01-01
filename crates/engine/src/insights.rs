//! Evaluates the insight rules on a case.

use crate::{Case, CaseError, Dated, Engine, LibraryError, timeline};
use osint_model::{Confidence, EntityId, EntityRow, EntityType, LinkId, LinkRow, Rule, When};
use serde::Serialize;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};

const DAY: i64 = 24 * 3600 * 1000;
/// Insights per rule. A rule with more hits is too broad.
const MOST_OF_A_RULE: usize = 50;
/// Entities listed per insight.
const MOST_NAMED: usize = 500;

/// Stored rule. Default and user rules are not distinguished.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RuleRow {
    pub id: String,
    pub revision: i64,
    pub rule: Rule,
}

/// Earlier or current revision of a rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RuleVersion {
    pub revision: i64,
    /// Unix ms, `None` if it was not recorded.
    pub saved_at: Option<i64>,
    pub rule: Rule,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Dismissal {
    pub rule: String,
    pub about: EntityId,
    pub reason: String,
    pub count: u32,
    pub at: i64,
}

/// A match of a rule. A hint, not a proof.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Insight {
    pub rule: String,
    /// The shared neighbour, or the entity itself if the rule has none.
    pub about: EntityId,
    /// Degree of the shared neighbour.
    pub neighbours: u32,
    /// Domains below the same registered name count once.
    pub count: u32,
    /// At most 500.
    pub things: Vec<Thing>,
    /// Confidence of the weakest link, `None` if no link is involved.
    pub weakest: Option<Confidence>,
    pub dismissed: Option<Dismissal>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Thing {
    pub entity: EntityId,
    pub links: Vec<LinkId>,
    /// Date compared by the rule, Unix ms.
    pub first: Option<i64>,
    pub second: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Insights {
    pub items: Vec<Insight>,
    /// Insights beyond the limit.
    pub more: u32,
}

impl Engine {
    pub fn add_rule(&self, rule: &Rule) -> Result<RuleRow, LibraryError> {
        self.checked_rule(rule)?.add_rule(rule)
    }

    /// `base` is the revision that was edited. Fails if it is outdated.
    pub fn update_rule(&self, id: &str, base: i64, rule: &Rule) -> Result<RuleRow, LibraryError> {
        self.checked_rule(rule)?.update_rule(id, base, rule)
    }

    /// Reads and validates a rule from YAML without saving it.
    pub fn parse_rule(&self, text: &str) -> Result<Rule, LibraryError> {
        let rule = self.library()?.read_rule(text)?;
        self.checked_rule(&rule)?;
        Ok(rule)
    }

    pub fn checked_rule(&self, rule: &Rule) -> Result<&dyn crate::Library, LibraryError> {
        let flaws = rule.check();
        if flaws.is_empty() {
            self.library()
        } else {
            Err(LibraryError::Flawed(flaws))
        }
    }
}

pub fn insights(case: &dyn Case, rules: &[RuleRow]) -> Result<Insights, CaseError> {
    // One query: a page costs as much as the full list.
    let (entities, links) = (case.entities(None, u32::MAX)?, case.links(None, u32::MAX)?);
    let dates = if rules.iter().any(|r| r.rule.dates.is_some()) {
        timeline(case, None, u32::MAX)?.items
    } else {
        Vec::new()
    };
    let dismissed: HashMap<_, _> = case
        .dismissals()?
        .into_iter()
        .map(|d| ((d.rule.clone(), d.about), d))
        .collect();
    let view = View::new(&entities, &links, &dates);
    let mut all = Insights::default();
    for RuleRow { id, rule, .. } in rules {
        let mut found = view.find(id, rule);
        found.sort_by_key(|i| (Reverse(i.count), i.about));
        let mut left = MOST_OF_A_RULE;
        for mut insight in found {
            insight.dismissed = dismissed.get(&(id.clone(), insight.about)).cloned();
            if insight.dismissed.is_none() {
                if left == 0 {
                    all.more = all.more.saturating_add(1);
                    continue;
                }
                left -= 1;
            }
            all.items.push(insight);
        }
    }
    Ok(all)
}

type Near<'a> = BTreeMap<EntityId, Vec<&'a LinkRow>>;

struct View<'a> {
    entities: &'a [EntityRow],
    kinds: HashMap<EntityId, &'a EntityType>,
    near: HashMap<EntityId, Near<'a>>,
    top: HashMap<EntityId, EntityId>,
    /// Sorted dates by entity and property.
    said: HashMap<(EntityId, &'a str), Vec<i64>>,
    began: HashMap<LinkId, Vec<i64>>,
}

impl<'a> View<'a> {
    fn new(entities: &'a [EntityRow], links: &'a [LinkRow], dates: &'a [Dated]) -> Self {
        let kinds: HashMap<_, _> = entities.iter().map(|e| (e.id, &e.kind)).collect();
        let mut near: HashMap<EntityId, Near<'_>> = HashMap::new();
        for l in links {
            if l.from != l.to && kinds.contains_key(&l.from) && kinds.contains_key(&l.to) {
                near.entry(l.from).or_default().entry(l.to).or_default().push(l);
                near.entry(l.to).or_default().entry(l.from).or_default().push(l);
            }
        }
        let names: HashMap<&str, EntityId> = entities
            .iter()
            .filter(|e| e.kind == EntityType::DOMAIN)
            .map(|e| (e.value.as_str(), e.id))
            .collect();
        let top = names
            .iter()
            .map(|(name, &id)| {
                // Shortest parent domain that is in the case.
                let above = name
                    .rmatch_indices('.')
                    .find_map(|(dot, _)| names.get(&name[dot + 1..]));
                (id, above.copied().unwrap_or(id))
            })
            .collect();
        let mut said: HashMap<_, Vec<i64>> = HashMap::new();
        let mut began: HashMap<_, Vec<i64>> = HashMap::new();
        for d in dates {
            if let (Some(link), Some(at)) = (d.link, d.period.from) {
                began.entry(link).or_default().push(at);
            } else if let (Some(entity), Some(name), Some(at)) =
                (d.entity, &d.property, d.period.from.or(d.period.to))
            {
                said.entry((entity, name.as_str())).or_default().push(at);
            }
        }
        said.values_mut().for_each(|d| d.sort_unstable());
        began.values_mut().for_each(|d| d.sort_unstable());
        Self {
            entities,
            kinds,
            near,
            top,
            said,
            began,
        }
    }

    fn find(&self, id: &str, rule: &Rule) -> Vec<Insight> {
        let is = |types: &[EntityType], e: EntityId| self.kinds.get(&e).is_some_and(|k| types.contains(k));
        let insight = |about: EntityId, mut things: Vec<Thing>, count, weakest| {
            things.truncate(MOST_NAMED);
            Insight {
                rule: id.to_owned(),
                about,
                neighbours: self.near.get(&about).map_or(0, |n| number(n.len())),
                count: number(count),
                things,
                weakest,
                dismissed: None,
            }
        };
        let Some(common) = &rule.common else {
            return self
                .entities
                .iter()
                .filter(|e| is(&rule.types, e.id))
                .filter_map(|e| {
                    let things = self.fit(rule, e.id, &[(e.id, Vec::new())]);
                    (!things.is_empty()).then(|| insight(e.id, things, 1, None))
                })
                .collect();
        };
        let mut found = Vec::new();
        for hub in self.entities {
            if !is(&common.types, hub.id) || (hub.shared && !common.used_by_many) {
                continue;
            }
            let Some(near) = self.near.get(&hub.id) else {
                continue;
            };
            let linked: Vec<_> = near
                .iter()
                .filter(|(e, _)| is(&rule.types, **e))
                .filter_map(|(e, links)| {
                    let mut fit = links.clone();
                    fit.retain(|l| common.relations.is_empty() || common.relations.contains(&l.relation));
                    (!fit.is_empty()).then_some((*e, fit))
                })
                .collect();
            let things = self.fit(rule, hub.id, &linked);
            let least = usize::try_from(rule.at_least).unwrap_or(usize::MAX);
            let count = things
                .iter()
                .map(|t| self.name(t.entity))
                .collect::<HashSet<_>>()
                .len();
            if things.is_empty() || count < least {
                continue;
            }
            let weakest = things
                .iter()
                .filter_map(|t| {
                    let links = near.get(&t.entity)?;
                    let used = links.iter().filter(|l| t.links.contains(&l.id));
                    used.map(|l| l.support.confidence).max()
                })
                .min();
            found.push(insight(hub.id, things, count, weakest));
        }
        found
    }

    /// Domains are grouped by their parent domain.
    fn name(&self, e: EntityId) -> EntityId {
        self.top.get(&e).copied().unwrap_or(e)
    }

    /// Keeps only the entities whose dates match the rule.
    fn fit(&self, rule: &Rule, hub: EntityId, things: &[(EntityId, Vec<&LinkRow>)]) -> Vec<Thing> {
        let thing = |entity, links: &[&LinkRow], first, second| Thing {
            entity,
            links: links.iter().map(|l| l.id).collect(),
            first,
            second,
        };
        let Some(dates) = &rule.dates else {
            return things.iter().map(|(e, l)| thing(*e, l, None, None)).collect();
        };
        let days = i64::from(dates.days) * DAY;
        let on = |when: &When, e: EntityId, links: &[&LinkRow]| -> Vec<i64> {
            let said = |of, name: &String| self.said.get(&(of, name.as_str())).cloned().unwrap_or_default();
            match when {
                When::Thing(name) => said(e, name),
                When::Common(name) => said(hub, name),
                When::Link => {
                    let starts = links.iter().filter_map(|l| self.began.get(&l.id));
                    let mut all: Vec<i64> = starts.flatten().copied().collect();
                    all.sort_unstable();
                    all
                }
            }
        };
        if let Some(second) = &dates.second {
            return things
                .iter()
                .filter_map(|(e, links)| {
                    let (a, b) = closest(&on(&dates.first, *e, links), &on(second, *e, links))?;
                    (distance(a, b) <= days).then(|| thing(*e, links, Some(a), Some(b)))
                })
                .collect();
        }
        let mut all: Vec<(i64, usize, EntityId)> = Vec::new();
        for (i, (e, links)) in things.iter().enumerate() {
            all.extend(
                on(&dates.first, *e, links)
                    .into_iter()
                    .map(|at| (at, i, self.name(*e))),
            );
        }
        all.sort_unstable();
        let mut seen = HashSet::new();
        fullest(&all, days)
            .iter()
            .filter(|(_, i, _)| seen.insert(*i))
            .filter_map(|(at, i, _)| things.get(*i).map(|(e, links)| thing(*e, links, Some(*at), None)))
            .collect()
    }
}

fn number(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Dates are untrusted, so avoid overflow.
const fn distance(a: i64, b: i64) -> i64 {
    a.saturating_sub(b).saturating_abs()
}

/// Closest pair of two sorted lists.
fn closest(a: &[i64], b: &[i64]) -> Option<(i64, i64)> {
    let (mut i, mut j) = (0, 0);
    let mut best: Option<(i64, i64)> = None;
    while let (Some(&x), Some(&y)) = (a.get(i), b.get(j)) {
        if best.is_none_or(|(p, q)| distance(x, y) < distance(p, q)) {
            best = Some((x, y));
        }
        if x < y { i += 1 } else { j += 1 }
    }
    best
}

/// First window of at most `days` with the most distinct names.
fn fullest(all: &[(i64, usize, EntityId)], days: i64) -> &[(i64, usize, EntityId)] {
    let mut inside: HashMap<EntityId, usize> = HashMap::new();
    let (mut start, mut best, mut most) = (0, 0..0, 0);
    for (end, (at, _, name)) in all.iter().enumerate() {
        *inside.entry(*name).or_default() += 1;
        while let Some((first, _, gone)) = all.get(start).filter(|(first, ..)| distance(*at, *first) > days) {
            debug_assert!(first <= at, "the dates are sorted");
            if let Some(n) = inside.get_mut(gone) {
                *n -= 1;
                if *n == 0 {
                    inside.remove(gone);
                }
            }
            start += 1;
        }
        // Extend the window while the set of names stays complete.
        if inside.len() > most || (inside.len() == most && best.start == start) {
            most = inside.len();
            best = start..end + 1;
        }
    }
    all.get(best).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn the_closest_dates_are_the_closest(mut a in proptest::collection::vec(-50_i64..50, 0..12), mut b in proptest::collection::vec(-50_i64..50, 0..12)) {
            a.sort_unstable();
            b.sort_unstable();
            let slow = a.iter().flat_map(|x| b.iter().map(move |y| distance(*x, *y))).min();
            prop_assert_eq!(closest(&a, &b).map(|(x, y)| distance(x, y)), slow);
        }

        #[test]
        fn the_fullest_stretch_has_the_most_names(raw in proptest::collection::vec((-40_i64..40, 0_i64..6), 0..20), days in 0_i64..30) {
            let mut all: Vec<_> = raw.iter().enumerate().map(|(i, (at, name))| (*at, i, EntityId(*name))).collect();
            all.sort_unstable();
            let names = |of: &[(i64, usize, EntityId)]| of.iter().map(|x| x.2).collect::<HashSet<_>>().len();
            let slow = all
                .iter()
                .map(|(from, ..)| {
                    let inside: Vec<_> = all.iter().filter(|x| (*from..=from + days).contains(&x.0)).copied().collect();
                    names(&inside)
                })
                .max()
                .unwrap_or(0);
            let found = fullest(&all, days);
            prop_assert_eq!(names(found), slow);
            if let (Some(first), Some(last)) = (found.first(), found.last()) {
                prop_assert!(last.0 - first.0 <= days);
            }
        }
    }

    #[test]
    fn dates_from_strangers_do_no_harm() {
        assert_eq!(distance(i64::MIN, i64::MAX), i64::MAX);
        assert_eq!(closest(&[i64::MIN, 5], &[i64::MAX]), Some((5, i64::MAX)));
        assert_eq!(closest(&[], &[1]), None);
        let far = [(i64::MIN, 0, EntityId(1)), (i64::MAX, 1, EntityId(2))];
        assert_eq!(fullest(&far, DAY), &far[..1]);
        assert_eq!(fullest(&[], DAY), &[]);
    }
}
