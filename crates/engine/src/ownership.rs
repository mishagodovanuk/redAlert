//! Ownership tree above and below an entity.

use crate::{Case, CaseError};
use osint_model::{ClaimRow, Confidence, EntityId, LinkId, Period, SHARE, Share};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

/// Relations that point from the owned entity to its owner.
const TO_OWNER: &[&str] = &["owned_by", "controlled_by", "subsidiary_of"];
/// Same, but skipping the levels in between.
const TO_THE_TOP: &str = "ultimate_parent";
/// Entities per tree. Anything beyond can be opened on its own.
const MOST: usize = 300;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Held {
    /// Relation, e.g. `owned_by`.
    pub relation: String,
    /// Percent: `12.5` or a range like `25-50`.
    pub share: Option<Share>,
    pub period: Period,
    /// `None` if stated by the user.
    pub source: Option<String>,
    pub confidence: Confidence,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Tie {
    pub owned: EntityId,
    pub owner: EntityId,
    pub links: Vec<LinkId>,
    pub said: Vec<Held>,
    /// All statements have an end date in the past.
    pub past: bool,
    pub circle: bool,
    /// Indirect ownership with unknown levels in between.
    pub skips: bool,
}

/// Owners, their owners, and holdings of an entity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Ownership {
    pub about: EntityId,
    pub entities: Vec<EntityId>,
    pub ties: Vec<Tie>,
    /// Hidden ties that have ended.
    pub past: u32,
    pub more: u32,
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Deduplicates statements of the same source about one link.
fn held(relation: &str, claims: &[ClaimRow]) -> Vec<Held> {
    let mut all: Vec<Held> = Vec::new();
    for c in claims {
        let share = c
            .value
            .as_deref()
            .filter(|_| c.property.as_deref() == Some(SHARE));
        let new = Held {
            relation: relation.to_owned(),
            share: share.and_then(Share::parse),
            period: c.period,
            source: c.source.clone(),
            confidence: c.confidence,
        };
        if !all.contains(&new) {
            all.push(new);
        }
    }
    let empty = |h: &Held| h.share.is_none() && h.period == Period::default();
    let fuller: HashSet<Option<String>> = all
        .iter()
        .filter(|h| !empty(h))
        .map(|h| h.source.clone())
        .collect();
    all.retain(|h| !empty(h) || !fuller.contains(&h.source));
    all
}

struct Net {
    ties: Vec<Tie>,
    above: HashMap<EntityId, Vec<usize>>,
    below: HashMap<EntityId, Vec<usize>>,
}

impl Net {
    fn read(case: &dyn Case, now: i64) -> Result<Self, CaseError> {
        let mut links = case.links(None, u32::MAX)?;
        links.retain(|l| TO_OWNER.contains(&l.relation.as_str()) || l.relation == TO_THE_TOP);
        let ids: Vec<LinkId> = links.iter().map(|l| l.id).collect();
        let mut claims: HashMap<LinkId, Vec<ClaimRow>> = HashMap::new();
        for (id, row) in case.claims_of_links(&ids)? {
            claims.entry(id).or_default().push(row);
        }
        // After merges, several links can connect the same pair.
        let mut by_ends: BTreeMap<(EntityId, EntityId, bool), Tie> = BTreeMap::new();
        for l in links {
            let skips = l.relation == TO_THE_TOP;
            let tie = by_ends.entry((l.from, l.to, skips)).or_insert_with(|| Tie {
                owned: l.from,
                owner: l.to,
                links: Vec::new(),
                said: Vec::new(),
                past: false,
                circle: false,
                skips,
            });
            tie.links.push(l.id);
            tie.said.extend(held(
                &l.relation,
                claims.get(&l.id).map_or(&[][..], Vec::as_slice),
            ));
        }
        let mut net = Self {
            ties: by_ends.into_values().collect(),
            above: HashMap::new(),
            below: HashMap::new(),
        };
        for (at, t) in net.ties.iter_mut().enumerate() {
            t.past = !t.said.is_empty() && t.said.iter().all(|h| h.period.to.is_some_and(|to| to < now));
            // Open-ended first, then by latest end.
            t.said.sort_by_key(|h| {
                let end = h.period.to.unwrap_or(i64::MAX);
                (std::cmp::Reverse(end), std::cmp::Reverse(h.period.from))
            });
            net.above.entry(t.owned).or_default().push(at);
            net.below.entry(t.owner).or_default().push(at);
        }
        Ok(net)
    }

    fn of<'a>(
        &'a self,
        map: &'a HashMap<EntityId, Vec<usize>>,
        id: EntityId,
    ) -> impl Iterator<Item = &'a Tie> {
        let all = map.get(&id).into_iter().flatten();
        all.filter_map(|at| self.ties.get(*at))
    }

    /// Whether `to` is reachable upwards from `from`.
    fn leads(&self, from: EntityId, to: EntityId, pass: impl Fn(&Tie) -> bool) -> bool {
        let mut seen = HashSet::from([from]);
        let mut next = vec![from];
        while let Some(id) = next.pop() {
            for t in self.of(&self.above, id).filter(|t| pass(t)) {
                if t.owner == to {
                    return true;
                }
                if seen.insert(t.owner) {
                    next.push(t.owner);
                }
            }
        }
        false
    }
}

/// Builds the ownership tree of an entity at any depth.
///
/// Shares are shown as stated and never multiplied: registers publish ranges, and voting rights can differ
/// from shares.
///
/// `past` includes ties that had ended by `now`.
pub fn ownership(case: &dyn Case, about: EntityId, past: bool, now: i64) -> Result<Ownership, CaseError> {
    let about = case.rows(&[about])?.first().ok_or(CaseError::NotFound)?.id;
    let net = Net::read(case, now)?;
    // Show the ultimate owner separately only if the chain to it is unknown.
    let news = |t: &Tie| !t.skips || !net.leads(t.owned, t.owner, |o| !o.skips && (!o.past || t.past));
    let shown = |t: &Tie| (past || !t.past) && news(t);

    let mut entities = vec![about];
    let mut seen = HashSet::from([about]);
    let mut left_out: HashSet<EntityId> = HashSet::new();
    // Owners first, they matter more when the limit is reached.
    let mut ways = Vec::new();
    for up in [true, false] {
        let mut next = VecDeque::from([about]);
        let mut been = HashSet::from([about]);
        while let Some(id) = next.pop_front() {
            for t in net.of(if up { &net.above } else { &net.below }, id) {
                let other = if up { t.owner } else { t.owned };
                if been.contains(&other) || !shown(t) {
                    continue;
                }
                if !seen.contains(&other) {
                    if entities.len() == MOST {
                        left_out.insert(other);
                        continue;
                    }
                    seen.insert(other);
                    entities.push(other);
                }
                been.insert(other);
                next.push_back(other);
            }
        }
        ways.push(been);
    }
    let inside = |t: &&Tie| seen.contains(&t.owned) && seen.contains(&t.owner);
    let mut ties: Vec<Tie> = net
        .ties
        .iter()
        .filter(|t| inside(t) && shown(t))
        .cloned()
        .collect();
    for t in &mut ties {
        t.circle = t.owned == t.owner || net.leads(t.owner, t.owned, |o| !o.skips && (past || !o.past));
    }
    // Hidden past ties in both directions.
    let on = |up: usize, id| ways.get(up).is_some_and(|w| w.contains(id));
    let over = net
        .ties
        .iter()
        .filter(|t| !past && t.past && !t.skips && (on(0, &t.owned) || on(1, &t.owner)))
        .count();
    Ok(Ownership {
        about,
        entities,
        ties,
        past: count(over),
        more: count(left_out.len()),
    })
}
