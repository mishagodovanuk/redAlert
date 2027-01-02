//! Connection finder: paths between two entities, components and cut vertices.

use crate::{Case, CaseError};
use osint_model::{Confidence, EntityId, EntityRow, KnownDate, LinkId, LinkRow, Period, Within};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet, VecDeque};

/// Longer chains carry no meaning.
pub const MOST_STEPS: u32 = 12;
const MOST_WAYS: usize = 6;
/// Components and key entities in the result.
const MOST_NAMED: usize = 20;
const SURE: [Confidence; 3] = [Confidence::Confirmed, Confidence::Likely, Confidence::Possible];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PathScope {
    pub through_shared: bool,
    pub least: Confidence,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Connections {
    /// Shortest paths, plus longer ones that are better supported than all shorter ones.
    pub ways: Vec<Way>,
    pub more: bool,
    pub wider: Option<PathScope>,
    pub most_steps: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Way {
    /// From the first entity to the second.
    pub steps: Vec<Step>,
    /// Confidence of the weakest step.
    pub weakest: Confidence,
    pub dated: u32,
    /// Earliest time at which all dated steps may overlap.
    pub since: Option<KnownDate>,
    /// Months and years leave open whether the steps overlap at all.
    pub unsure: bool,
    /// The dated steps never overlap.
    pub apart: bool,
}

/// All links between two neighbours, and the one reached.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Step {
    pub links: Vec<StepLink>,
    pub to: EntityId,
    /// Degree of that entity. The higher, the weaker the connection.
    pub neighbours: u32,
    pub confidence: Confidence,
    pub periods: Vec<Period>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct StepLink {
    pub id: LinkId,
    pub relation: String,
    pub forward: bool,
    pub confidence: Confidence,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Structure {
    /// Connected components, largest first.
    pub groups: Vec<Group>,
    /// Total, including those not listed.
    pub group_count: u32,
    /// Entities without links.
    pub alone: u32,
    /// Cut vertices, most important first.
    pub keys: Vec<KeyEntity>,
    /// Shared infrastructure that was ignored.
    pub left_out: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Group {
    pub members: Vec<EntityId>,
}

/// Cut vertex: removing it splits its component.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct KeyEntity {
    pub entity: EntityId,
    /// Sizes of the resulting parts, largest first, without single entities.
    pub parts: Vec<u32>,
}

pub fn connections(
    case: &dyn Case,
    from: EntityId,
    to: EntityId,
    scope: PathScope,
) -> Result<Connections, CaseError> {
    let (entities, links) = read(case)?;
    let net = Net::new(&entities, &links);
    let ends = net.at(from).zip(net.at(to)).ok_or(CaseError::NotFound)?;
    if ends.0 == ends.1 {
        return Err(CaseError::NotAllowed);
    }
    let mut found = net.find(ends, scope, &links);
    let mut claimed: HashMap<LinkId, Vec<Period>> = HashMap::new();
    for way in &mut found.ways {
        // Periods of the dated steps. A step that is also stated without a date is skipped.
        let (mut dated, mut limits) = (Vec::new(), Vec::new());
        for step in &mut way.steps {
            let mut open = false;
            for link in &step.links {
                let periods = match claimed.entry(link.id) {
                    std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                    std::collections::hash_map::Entry::Vacant(e) => {
                        e.insert(case.link_claims(link.id)?.iter().map(|c| c.period).collect())
                    }
                };
                for p in periods {
                    if *p == Period::default() {
                        open = true;
                    } else if !step.periods.contains(p) {
                        step.periods.push(*p);
                    }
                }
            }
            step.periods.sort_by_key(|p| (p.from, p.to));
            if !step.periods.is_empty() {
                dated.push(step.periods.as_slice());
                if !open {
                    limits.push(step.periods.as_slice());
                }
            }
        }
        way.dated = count(dated.len());
        way.since = together(&dated).flatten().map(|at| rounded(at, &dated));
        way.unsure = way.since.is_some() && !surely(&dated);
        // An undated statement could hold at any time.
        way.apart = together(&limits).is_none();
    }
    Ok(found)
}

pub fn structure(case: &dyn Case, through_shared: bool) -> Result<Structure, CaseError> {
    let (entities, links) = read(case)?;
    Ok(Net::new(&entities, &links).structure(through_shared))
}

fn read(case: &dyn Case) -> Result<(Vec<EntityRow>, Vec<LinkRow>), CaseError> {
    // One query: a page costs as much as the full list.
    Ok((case.entities(None, u32::MAX)?, case.links(None, u32::MAX)?))
}

/// Start of the first common overlap. `None` if there is none, `Some(None)` if it has no known start.
fn together(steps: &[&[Period]]) -> Option<Option<i64>> {
    let holds = |at: i64| {
        steps.iter().all(|periods| {
            periods
                .iter()
                .any(|p| p.from.is_none_or(|f| f <= at) && p.to.is_none_or(|t| at <= t))
        })
    };
    if holds(i64::MIN) {
        return Some(None);
    }
    // The overlap can only start where one of the periods starts.
    let mut starts: Vec<i64> = steps
        .iter()
        .flat_map(|p| p.iter())
        .filter_map(|p| p.from)
        .collect();
    starts.sort_unstable();
    starts.into_iter().find(|&at| holds(at)).map(Some)
}

/// Coarsest precision among the periods that may start the overlap.
fn rounded(at: i64, steps: &[&[Period]]) -> KnownDate {
    // Per step the surest period counts. Starts later than `at` decide how exactly it is known.
    let latest = steps.iter().filter_map(|periods| {
        let holds = |p: &&Period| p.from.is_none_or(|f| f <= at) && p.to.is_none_or(|t| at <= t);
        let starts = periods
            .iter()
            .filter(holds)
            .map(|p| p.latest_from().unwrap_or(at));
        starts.min()
    });
    let latest = latest.max().unwrap_or(at);
    let within = [Within::Month, Within::Year]
        .into_iter()
        .filter(|_| latest > at)
        .find_map(|w| {
            let (first, last) = w.around(at)?;
            (latest <= last).then_some((first, w))
        });
    within.map_or(KnownDate::exact(at), |(at, w)| KnownDate { at, within: Some(w) })
}

/// Whether the steps overlap whatever the unknown days are.
fn surely(steps: &[&[Period]]) -> bool {
    let least: Vec<Vec<Period>> = steps
        .iter()
        .map(|periods| {
            let least = periods.iter().map(|p| Period {
                from: p.latest_from(),
                to: p.earliest_to(),
                ..Period::default()
            });
            least.filter(Period::is_valid).collect()
        })
        .collect();
    let least: Vec<&[Period]> = least.iter().map(Vec::as_slice).collect();
    together(&least).is_some()
}

struct Pair {
    best: Confidence,
    links: Vec<usize>,
}

/// Undirected adjacency lists.
struct Net {
    ids: Vec<EntityId>,
    index: HashMap<EntityId, usize>,
    shared: Vec<bool>,
    pairs: Vec<Pair>,
    near: Vec<Vec<(usize, usize)>>,
}

impl Net {
    fn new(entities: &[EntityRow], links: &[LinkRow]) -> Self {
        let index: HashMap<_, _> = entities.iter().enumerate().map(|(i, e)| (e.id, i)).collect();
        let mut pairs: Vec<Pair> = Vec::new();
        let mut known: HashMap<(usize, usize), usize> = HashMap::new();
        let mut near = vec![Vec::new(); entities.len()];
        for (n, link) in links.iter().enumerate() {
            let Some((&a, &b)) = index.get(&link.from).zip(index.get(&link.to)) else {
                continue;
            };
            if a == b {
                continue;
            }
            let confidence = link.support.confidence;
            let pair = *known.entry((a.min(b), a.max(b))).or_insert_with(|| {
                near[a].push((b, pairs.len()));
                near[b].push((a, pairs.len()));
                pairs.push(Pair {
                    best: confidence,
                    links: Vec::new(),
                });
                pairs.len() - 1
            });
            let pair = &mut pairs[pair];
            pair.best = pair.best.max(confidence);
            pair.links.push(n);
        }
        // Low degree first: more specific connections.
        let degrees: Vec<usize> = near.iter().map(Vec::len).collect();
        for list in &mut near {
            list.sort_by_key(|&(to, _)| (degrees[to], to));
        }
        Self {
            ids: entities.iter().map(|e| e.id).collect(),
            shared: entities.iter().map(|e| e.shared).collect(),
            index,
            pairs,
            near,
        }
    }

    fn at(&self, id: EntityId) -> Option<usize> {
        self.index.get(&id).copied()
    }

    /// BFS distance to `end`. Shared entities are only allowed as endpoints.
    fn distances(&self, (start, end): (usize, usize), scope: PathScope) -> Vec<Option<u32>> {
        let mut far = vec![None; self.ids.len()];
        far[end] = Some(0);
        let mut queue = VecDeque::from([(end, 0)]);
        while let Some((at, steps)) = queue.pop_front() {
            if at == start || steps == MOST_STEPS {
                continue;
            }
            for &(next, pair) in &self.near[at] {
                let open = next == start || scope.through_shared || !self.shared[next];
                if open && far[next].is_none() && self.pairs[pair].best >= scope.least {
                    far[next] = Some(steps + 1);
                    queue.push_back((next, steps + 1));
                }
            }
        }
        far
    }

    fn find(&self, ends: (usize, usize), scope: PathScope, links: &[LinkRow]) -> Connections {
        let mut ways = Vec::new();
        let mut more = false;
        for least in SURE.into_iter().filter(|c| *c >= scope.least) {
            let far = self.distances(ends, PathScope { least, ..scope });
            if far[ends.0].is_none() {
                continue;
            }
            let (some, cut) = self.shortest(ends, &far, least);
            more |= cut;
            ways.extend(some.iter().map(|way| self.describe(way, ends.0, least, links)));
        }
        ways.sort_by_key(|w| (w.steps.len(), Reverse(w.weakest)));
        let wider = if ways.is_empty() {
            self.wider(ends, scope)
        } else {
            None
        };
        Connections {
            ways,
            more,
            wider,
            most_steps: MOST_STEPS,
        }
    }

    /// Smallest relaxation that gives a path. Prefer weaker links over shared infrastructure.
    fn wider(&self, ends: (usize, usize), scope: PathScope) -> Option<PathScope> {
        let sharing = [scope.through_shared, true];
        let tries = sharing.into_iter().flat_map(|through_shared| {
            let weaker = SURE.into_iter().filter(move |c| *c <= scope.least);
            weaker.map(move |least| PathScope {
                through_shared,
                least,
            })
        });
        tries
            .into_iter()
            .find(|s| self.distances(ends, *s)[ends.0].is_some())
    }

    /// Shortest paths whose weakest link is exactly `least`.
    fn shortest(
        &self,
        (start, end): (usize, usize),
        far: &[Option<u32>],
        least: Confidence,
    ) -> (Vec<Vec<(usize, usize)>>, bool) {
        let nearer = |at: usize| {
            self.near[at].iter().copied().filter(move |&(next, pair)| {
                self.pairs[pair].best >= least && far[at].is_some_and(|d| d > 0 && far[next] == Some(d - 1))
            })
        };
        // Restrict the search to nodes on a shortest path.
        let mut layers = vec![vec![start]];
        let mut seen = HashSet::from([start]);
        while let Some(layer) = layers.last().filter(|l| !l.is_empty() && !l.contains(&end)) {
            let next: Vec<usize> = layer
                .iter()
                .flat_map(|&at| nearer(at))
                .map(|(next, _)| next)
                .filter(|&next| seen.insert(next))
                .collect();
            layers.push(next);
        }
        // Nodes from which a link of exactly that confidence is still reachable. Prunes paths that would end
        // up too strong.
        let mut ahead = HashSet::new();
        for &at in layers.iter().rev().flatten() {
            if nearer(at).any(|(next, pair)| self.pairs[pair].best == least || ahead.contains(&next)) {
                ahead.insert(at);
            }
        }
        let mut found = Vec::new();
        let mut open = vec![(start, Vec::new(), false)];
        while let Some((at, way, weak)) = open.pop() {
            if at == end {
                if found.len() == MOST_WAYS {
                    return (found, true);
                }
                found.push(way);
                continue;
            }
            let first = open.len();
            for (next, pair) in nearer(at) {
                let weak = weak || self.pairs[pair].best == least;
                if weak || ahead.contains(&next) {
                    let mut longer = way.clone();
                    longer.push((next, pair));
                    open.push((next, longer, weak));
                }
            }
            open[first..].reverse();
        }
        (found, false)
    }

    fn describe(&self, way: &[(usize, usize)], start: usize, weakest: Confidence, links: &[LinkRow]) -> Way {
        let mut at = start;
        let steps = way.iter().map(|&(to, pair)| {
            let from = std::mem::replace(&mut at, to);
            let pair = &self.pairs[pair];
            let mut between: Vec<StepLink> = pair
                .links
                .iter()
                .map(|&n| StepLink {
                    id: links[n].id,
                    relation: links[n].relation.clone(),
                    forward: links[n].from == self.ids[from],
                    confidence: links[n].support.confidence,
                })
                .collect();
            between.sort_by_key(|l| Reverse(l.confidence));
            Step {
                links: between,
                to: self.ids[to],
                neighbours: count(self.near[to].len()),
                confidence: pair.best,
                periods: Vec::new(),
            }
        });
        Way {
            steps: steps.collect(),
            weakest,
            dated: 0,
            since: None,
            unsure: false,
            apart: false,
        }
    }

    fn structure(&self, through_shared: bool) -> Structure {
        let open = |v: usize| through_shared || !self.shared[v];
        let total = self.ids.len();
        // Discovery time and low-link value.
        let mut reached = vec![usize::MAX; total];
        let mut back = vec![usize::MAX; total];
        let mut size = vec![1_usize; total];
        let mut cut: Vec<Vec<usize>> = vec![Vec::new(); total];
        let mut clock = 0;
        let mut alone = 0;
        let mut groups: Vec<Vec<usize>> = Vec::new();
        let mut keys: Vec<(u64, KeyEntity)> = Vec::new();
        for root in (0..total).filter(|&v| open(v)) {
            if reached[root] != usize::MAX {
                continue;
            }
            let mut members = Vec::new();
            // (node, parent, next neighbour index)
            let mut stack = vec![(root, usize::MAX, 0)];
            while let Some((at, parent, next)) = stack.last_mut() {
                let (at, parent) = (*at, *parent);
                if *next == 0 {
                    reached[at] = clock;
                    back[at] = clock;
                    clock += 1;
                    members.push(at);
                }
                if let Some(&(to, _)) = self.near[at].get(*next) {
                    *next += 1;
                    if to == parent || !open(to) {
                        continue;
                    }
                    if reached[to] == usize::MAX {
                        stack.push((to, at, 0));
                    } else {
                        back[at] = back[at].min(reached[to]);
                    }
                    continue;
                }
                stack.pop();
                if parent != usize::MAX {
                    size[parent] += size[at];
                    back[parent] = back[parent].min(back[at]);
                    if back[at] >= reached[parent] {
                        cut[parent].push(size[at]);
                    }
                }
            }
            if members.len() == 1 {
                alone += 1;
                continue;
            }
            for &v in &members {
                let mut parts = std::mem::take(&mut cut[v]);
                let rest = members.len() - 1 - parts.iter().sum::<usize>();
                parts.push(rest);
                parts.retain(|&p| p > 1);
                if parts.len() < 2 {
                    continue;
                }
                parts.sort_unstable_by_key(|&p| Reverse(p));
                // Pairs separated by removing it.
                let all: usize = parts.iter().sum();
                let pairs = parts.iter().map(|&p| (p * (all - p)) as u64).sum::<u64>() / 2;
                let parts = parts.into_iter().map(count).collect();
                let entity = self.ids[v];
                keys.push((pairs, KeyEntity { entity, parts }));
            }
            members.sort_by_key(|&v| (Reverse(self.near[v].len()), v));
            groups.push(members);
        }
        groups.sort_by_key(|g| Reverse(g.len()));
        keys.sort_by_key(|(pairs, _)| Reverse(*pairs));
        let named = |members: &Vec<usize>| Group {
            members: members.iter().map(|&v| self.ids[v]).collect(),
        };
        Structure {
            group_count: count(groups.len()),
            groups: groups.iter().take(MOST_NAMED).map(named).collect(),
            alone,
            keys: keys.into_iter().take(MOST_NAMED).map(|(_, k)| k).collect(),
            left_out: count((0..total).filter(|&v| !open(v)).count()),
        }
    }
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, reason = "a failed test should stop")]
mod tests {
    use super::*;
    use osint_model::{EntityType, Support};
    use proptest::prelude::*;

    fn entity(id: i64, shared: bool) -> EntityRow {
        EntityRow {
            id: EntityId(id),
            kind: EntityType::DOMAIN,
            value: id.to_string(),
            display: id.to_string(),
            support: support(Confidence::Confirmed),
            notes: 0,
            tags: 0,
            shared,
        }
    }
    fn support(confidence: Confidence) -> Support {
        Support {
            confidence,
            sources: 1,
            origins: 1,
        }
    }
    fn link(id: i64, from: i64, to: i64, confidence: Confidence) -> LinkRow {
        LinkRow {
            id: LinkId(id),
            from: EntityId(from),
            to: EntityId(to),
            relation: "x".to_owned(),
            support: support(confidence),
        }
    }

    /// Small enough that no list gets truncated.
    fn cases() -> impl Strategy<Value = (Vec<EntityRow>, Vec<LinkRow>)> {
        (2_i64..=6).prop_flat_map(|n| {
            let entities = prop::collection::vec(prop::bool::weighted(0.2), n as usize);
            let sure = prop::sample::select(SURE.to_vec());
            let links = prop::collection::vec((1..=n, 1..=n, sure), 0..14);
            (entities, links).prop_map(|(shared, links)| {
                let entities = (1..).zip(shared).map(|(id, s)| entity(id, s)).collect();
                let links = (1..)
                    .zip(links)
                    .map(|(id, (a, b, c))| link(id, a, b, c))
                    .collect();
                (entities, links)
            })
        })
    }

    /// Brute force reference.
    fn all_ways(entities: &[EntityRow], links: &[LinkRow], scope: PathScope) -> Vec<(Vec<i64>, Confidence)> {
        fn best(links: &[LinkRow], a: i64, b: i64) -> Option<Confidence> {
            let joins = |l: &&LinkRow| (l.from.0, l.to.0) == (a, b) || (l.from.0, l.to.0) == (b, a);
            links.iter().filter(joins).map(|l| l.support.confidence).max()
        }
        let mut open = vec![(vec![1], Confidence::Confirmed)];
        let mut done = Vec::new();
        while let Some((way, weakest)) = open.pop() {
            let at = *way.last().unwrap();
            if at == 2 {
                done.push((way, weakest));
                continue;
            }
            for e in entities {
                let passable = e.id.0 == 2 || scope.through_shared || !e.shared;
                if way.contains(&e.id.0) || !passable {
                    continue;
                }
                if let Some(c) = best(links, at, e.id.0).filter(|c| *c >= scope.least) {
                    let longer = way.iter().copied().chain([e.id.0]).collect();
                    open.push((longer, weakest.min(c)));
                }
            }
        }
        done
    }

    fn groups_without(entities: &[EntityRow], links: &[LinkRow], gone: &HashSet<i64>) -> Vec<Vec<i64>> {
        let mut left: Vec<i64> = entities
            .iter()
            .map(|e| e.id.0)
            .filter(|id| !gone.contains(id))
            .collect();
        let mut groups = Vec::new();
        while let Some(first) = left.pop() {
            let mut group = vec![first];
            let mut at = 0;
            while at < group.len() {
                let here = group[at];
                left.retain(|&o| {
                    let joined = links
                        .iter()
                        .any(|l| (l.from.0, l.to.0) == (here, o) || (l.from.0, l.to.0) == (o, here));
                    if joined {
                        group.push(o);
                    }
                    !joined
                });
                at += 1;
            }
            group.sort_unstable();
            groups.push(group);
        }
        groups
    }

    proptest! {
        #[test]
        fn finds_what_trying_everything_finds(
            (entities, links) in cases(),
            through_shared in any::<bool>(),
            least in prop::sample::select(SURE.to_vec()),
        ) {
            let scope = PathScope { through_shared, least };
            let found = Net::new(&entities, &links).find((0, 1), scope, &links);
            let all = all_ways(&entities, &links, scope);
            // Expected: not dominated by a path that is at least as strong and shorter.
            let mut wanted: Vec<_> = all
                .iter()
                .filter(|(way, c)| !all.iter().any(|(w, o)| o >= c && w.len() < way.len()))
                .cloned()
                .collect();
            let mut got: Vec<_> = found
                .ways
                .iter()
                .map(|w| ([1].into_iter().chain(w.steps.iter().map(|s| s.to.0)).collect::<Vec<_>>(), w.weakest))
                .collect();
            prop_assert!(got.is_sorted_by_key(|(w, c)| (w.len(), Reverse(*c))));
            wanted.sort();
            got.sort();
            prop_assert_eq!(got, wanted);
            prop_assert!(!found.more);
            for way in &found.ways {
                prop_assert_eq!(way.steps.iter().map(|s| s.confidence).min(), Some(way.weakest));
            }
            // The hint must work, and only be given if it does.
            let anything = PathScope { through_shared: true, least: Confidence::Possible };
            let hopeless = all_ways(&entities, &links, anything).is_empty();
            prop_assert_eq!(found.wider.is_none(), !found.ways.is_empty() || hopeless);
            if let Some(wider) = found.wider {
                prop_assert!(!all_ways(&entities, &links, wider).is_empty());
            }
        }

        #[test]
        fn a_key_entity_is_one_whose_loss_splits_its_group((entities, links) in cases(), through in any::<bool>()) {
            let found = Net::new(&entities, &links).structure(through);
            let gone: HashSet<i64> =
                entities.iter().filter(|e| e.shared && !through).map(|e| e.id.0).collect();
            let groups = groups_without(&entities, &links, &gone);
            let mut large: Vec<_> = groups.iter().filter(|g| g.len() > 1).cloned().collect();
            let mut got: Vec<Vec<i64>> = found
                .groups
                .iter()
                .map(|g| {
                    let mut ids: Vec<_> = g.members.iter().map(|m| m.0).collect();
                    ids.sort_unstable();
                    ids
                })
                .collect();
            large.sort();
            got.sort();
            prop_assert_eq!(got, large);
            prop_assert_eq!(found.alone as usize, groups.iter().filter(|g| g.len() == 1).count());
            prop_assert_eq!(found.left_out as usize, gone.len());
            for e in entities.iter().filter(|e| !gone.contains(&e.id.0)) {
                let own = groups.iter().find(|g| g.contains(&e.id.0)).unwrap();
                let mut without = gone.clone();
                without.insert(e.id.0);
                let mut parts: Vec<u32> = groups_without(&entities, &links, &without)
                    .iter()
                    .filter(|g| g.len() > 1 && own.contains(&g[0]))
                    .map(|g| count(g.len()))
                    .collect();
                parts.sort_unstable_by_key(|&p| Reverse(p));
                let named = found.keys.iter().find(|k| k.entity == e.id).map(|k| k.parts.clone());
                prop_assert_eq!(named, (parts.len() > 1).then_some(parts));
            }
        }
    }

    #[test]
    fn a_wide_net_gives_a_few_ways_at_once() {
        // 12 fully connected layers of 40, to blow up a naive enumeration.
        let at = |layer: i64, n: i64| 3 + layer * 40 + n;
        let mut links = Vec::new();
        let mut join = |a, b, c| links.push(link(links.len() as i64 + 1, a, b, c));
        for n in 0..40 {
            join(1, at(0, n), Confidence::Confirmed);
            join(at(10, n), 2, Confidence::Confirmed);
            for (layer, m) in (0..10).flat_map(|l| (0..40).map(move |m| (l, m))) {
                join(at(layer, n), at(layer + 1, m), Confidence::Confirmed);
            }
        }
        let entities: Vec<_> = (1..=at(10, 39)).map(|id| entity(id, false)).collect();
        let scope = PathScope {
            through_shared: false,
            least: Confidence::Possible,
        };
        let found = Net::new(&entities, &links).find((0, 1), scope, &links);
        assert_eq!((found.ways.len(), found.more), (MOST_WAYS, true));
        assert_eq!(found.ways[0].steps.len(), MOST_STEPS as usize);
    }

    #[test]
    fn a_chain_that_is_too_long_is_no_connection() {
        let entities: Vec<_> = (1..=20).map(|id| entity(id, false)).collect();
        let chain = |steps: i64| -> Vec<LinkRow> {
            let stops: Vec<i64> = [1].into_iter().chain(3..steps + 2).chain([2]).collect();
            let pairs = stops.windows(2).zip(1..);
            pairs
                .map(|(w, id)| link(id, w[0], w[1], Confidence::Likely))
                .collect()
        };
        let scope = PathScope {
            through_shared: true,
            least: Confidence::Possible,
        };
        let ways = |links: &[LinkRow]| Net::new(&entities, links).find((0, 1), scope, links).ways.len();
        assert_eq!(ways(&chain(i64::from(MOST_STEPS))), 1);
        assert_eq!(ways(&chain(i64::from(MOST_STEPS) + 1)), 0);
    }

    #[test]
    fn dates_say_since_when_or_that_they_never_met() {
        let p = |from, to| Period {
            from,
            to,
            ..Period::default()
        };
        let (early, late, open) = ([p(Some(1), Some(5))], [p(Some(4), None)], [p(None, Some(9))]);
        assert_eq!(together(&[]), Some(None));
        assert_eq!(together(&[&open]), Some(None));
        assert_eq!(together(&[&early, &late, &open]), Some(Some(4)));
        assert_eq!(together(&[&early, &[p(Some(6), None)]]), None);
        // Ended and started again: counts from the second start.
        assert_eq!(
            together(&[&[p(Some(1), Some(2)), p(Some(8), None)], &late]),
            Some(Some(8))
        );
    }

    #[test]
    fn months_and_years_leave_the_start_open() {
        let d = |text| crate::date::read(text).ok();
        let p = |from, to| [Period::new(from, to)];
        let (year, march) = (p(d("2019"), None), p(d("2019-03"), None));
        let day = p(d("2019-03-12"), None);
        let since = |steps: &[&[Period]]| {
            let at = together(steps).flatten().unwrap();
            (crate::date::written(rounded(at, steps)).unwrap(), surely(steps))
        };
        let is = |text: &str, sure| (text.to_owned(), sure);
        assert_eq!(since(&[&march]), is("2019-03", true));
        assert_eq!(since(&[&march, &day]), is("2019-03", true));
        // The first may have begun as late as December.
        assert_eq!(since(&[&year, &march]), is("2019", true));
        // An exact start after the whole month is known exactly.
        assert_eq!(
            since(&[&march, &p(d("2019-04-02"), None)]),
            is("2019-04-02", true)
        );
        // Ended some time in 2019, which may have been before March.
        assert_eq!(since(&[&p(d("2018"), d("2019")), &march]), is("2019-03", false));
        assert_eq!(together(&[&p(None, d("2018")), &march]), None);
    }
}
