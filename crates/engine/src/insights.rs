//! Evaluates the insight rules on a case.

use crate::{Case, CaseError, Dated, Engine, LibraryError, timeline};
use osint_model::{
    Confidence, EntityId, EntityRow, EntityType, KnownDate, LinkId, LinkRow, Rule, When, Within,
};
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
    /// Date compared by the rule.
    pub first: Option<KnownDate>,
    pub second: Option<KnownDate>,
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
    said: HashMap<(EntityId, &'a str), Vec<KnownDate>>,
    began: HashMap<LinkId, Vec<KnownDate>>,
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
        let mut said: HashMap<_, Vec<KnownDate>> = HashMap::new();
        let mut began: HashMap<_, Vec<KnownDate>> = HashMap::new();
        for d in dates {
            let p = d.period;
            let from = p.from.map(|at| KnownDate {
                at,
                within: p.from_within,
            });
            let to = p.earliest_to().map(|at| KnownDate {
                at,
                within: p.to_within,
            });
            if let (Some(link), Some(at)) = (d.link, from) {
                began.entry(link).or_default().push(at);
            } else if let (Some(entity), Some(name), Some(at)) = (d.entity, &d.property, from.or(to)) {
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
        let on = |when: &When, e: EntityId, links: &[&LinkRow]| -> Vec<KnownDate> {
            let said = |of, name: &String| self.said.get(&(of, name.as_str())).cloned().unwrap_or_default();
            match when {
                When::Thing(name) => said(e, name),
                When::Common(name) => said(hub, name),
                When::Link => {
                    let starts = links.iter().filter_map(|l| self.began.get(&l.id));
                    let mut all: Vec<KnownDate> = starts.flatten().copied().collect();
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
                    (stretch(a, b) <= days).then(|| thing(*e, links, Some(a), Some(b)))
                })
                .collect();
        }
        let mut all: Vec<(KnownDate, usize, EntityId)> = Vec::new();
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

/// Longest possible time between two dates: a month or year counts with its whole range, so a rule only
/// matches if it does for every possible day. Dates are untrusted, so avoid overflow.
fn stretch(a: KnownDate, b: KnownDate) -> i64 {
    a.last().max(b.last()).saturating_sub(a.at.min(b.at))
}

/// Closest pair of two sorted lists.
fn closest(a: &[KnownDate], b: &[KnownDate]) -> Option<(KnownDate, KnownDate)> {
    let mut best: Option<(KnownDate, KnownDate)> = None;
    // Per precision the order of the starts is also the order of the ends.
    let split = |all: &[KnownDate]| {
        [None, Some(Within::Month), Some(Within::Year)]
            .map(|w| all.iter().filter(|d| d.within == w).copied().collect::<Vec<_>>())
    };
    let (a, b) = (split(a), split(b));
    for (a, b) in a.iter().flat_map(|a| b.iter().map(move |b| (a, b))) {
        let (mut i, mut j) = (0, 0);
        while let (Some(&x), Some(&y)) = (a.get(i), b.get(j)) {
            if best.is_none_or(|(p, q)| stretch(x, y) < stretch(p, q)) {
                best = Some((x, y));
            }
            // Once the earlier one ends first, later partners are only further away.
            if x.last() < y.last() { i += 1 } else { j += 1 }
        }
    }
    best
}

type At = (KnownDate, usize, EntityId);

/// First window of at most `days` with the most distinct names. Expects sorted dates.
fn fullest(all: &[At], days: i64) -> Vec<At> {
    // Dates that are less precise than the window can't be placed in it.
    let all: Vec<&At> = all.iter().filter(|(at, ..)| stretch(*at, *at) <= days).collect();
    let mut by_end = all.clone();
    by_end.sort_by_key(|(at, ..)| at.last());
    let mut inside: HashMap<EntityId, usize> = HashMap::new();
    let (mut next, mut most, mut best) = (0, 0, 0);
    let end = |start: i64| start.saturating_add(days);
    for (first, _, gone) in &all {
        while let Some((_, _, name)) = by_end.get(next).filter(|(at, ..)| at.last() <= end(first.at)) {
            *inside.entry(*name).or_default() += 1;
            next += 1;
        }
        if inside.len() > most {
            (most, best) = (inside.len(), first.at);
        }
        if let Some(n) = inside.get_mut(gone) {
            *n -= 1;
            if *n == 0 {
                inside.remove(gone);
            }
        }
    }
    let fits = |at: &KnownDate| at.at >= best && at.last() <= end(best);
    all.into_iter()
        .filter(|(at, ..)| most > 0 && fits(at))
        .copied()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// Days around 2019, months and years.
    fn dates(most: usize) -> impl Strategy<Value = Vec<KnownDate>> {
        let one = (-400_i64..400, 0_usize..6).prop_map(|(day, how)| {
            let at = 1_546_300_800_000 + day * DAY;
            let all: [Option<Within>; 6] = [None, None, None, None, Some(Within::Month), Some(Within::Year)];
            let within = all[how];
            let at = within.and_then(|w| w.around(at)).map_or(at, |r| r.0);
            KnownDate { at, within }
        });
        proptest::collection::vec(one, 0..most)
    }

    proptest! {
        #[test]
        fn the_closest_dates_are_the_closest(mut a in dates(12), mut b in dates(12)) {
            a.sort_unstable();
            b.sort_unstable();
            let slow = a.iter().flat_map(|x| b.iter().map(move |y| stretch(*x, *y))).min();
            prop_assert_eq!(closest(&a, &b).map(|(x, y)| stretch(x, y)), slow);
        }

        #[test]
        fn the_fullest_stretch_has_the_most_names(raw in dates(20), names in proptest::collection::vec(0_i64..6, 20), days in 0_i64..500) {
            let days = days * DAY;
            let mut all: Vec<At> = raw.iter().zip(names).enumerate().map(|(i, (at, name))| (*at, i, EntityId(name))).collect();
            all.sort_unstable();
            let names = |of: &[At]| of.iter().map(|x| x.2).collect::<HashSet<_>>().len();
            let slow = all
                .iter()
                .map(|(from, ..)| {
                    let inside: Vec<_> = all.iter().filter(|x| x.0.at >= from.at && x.0.last() <= from.at + days).copied().collect();
                    names(&inside)
                })
                .max()
                .unwrap_or(0);
            let found = fullest(&all, days);
            prop_assert_eq!(names(&found), slow);
            let (first, last) = (found.iter().map(|x| x.0.at).min(), found.iter().map(|x| x.0.last()).max());
            if let (Some(first), Some(last)) = (first, last) {
                prop_assert!(last - first <= days);
            }
        }
    }

    #[test]
    fn a_rule_counts_the_whole_month_or_year() {
        let d = |text| crate::date::read(text).unwrap();
        assert!(stretch(d("2019"), d("2019-03-12")) > 364 * DAY);
        assert_eq!(stretch(d("2019-03-12"), d("2019-03-10")), 2 * DAY);
        let all = [(d("2019"), 0, EntityId(1)), (d("2019-03-12"), 1, EntityId(2))];
        assert_eq!(fullest(&all, 10 * DAY), &all[1..]);
        assert_eq!(fullest(&all, 366 * DAY), all);
    }

    #[test]
    fn dates_from_strangers_do_no_harm() {
        let at = KnownDate::exact;
        assert_eq!(stretch(at(i64::MIN), at(i64::MAX)), i64::MAX);
        assert_eq!(
            closest(&[at(i64::MIN), at(5)], &[at(i64::MAX)]),
            Some((at(5), at(i64::MAX)))
        );
        assert_eq!(closest(&[], &[at(1)]), None);
        let far = [(at(i64::MIN), 0, EntityId(1)), (at(i64::MAX), 1, EntityId(2))];
        assert_eq!(fullest(&far, DAY), &far[..1]);
        assert_eq!(fullest(&[], DAY), []);
    }
}
