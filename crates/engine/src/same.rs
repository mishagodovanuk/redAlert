//! Finds possible duplicates among people and companies. Merging is up to the user.

use crate::{
    AccountPair, Case, CaseError, accounts,
    names::{Known, Names, Twins, Why, country},
};
use osint_model::{EntityId, EntityRow, EntityType, LinkRow, NameMeans};
use serde::Serialize;
use std::{
    cmp::Reverse,
    collections::{BTreeSet, HashMap, HashSet},
};

const MOST: usize = 200;
/// Minimum similarity for people, in percent.
const PEOPLE: u32 = 80;
/// Higher for companies, because groups share most of their name.
const COMPANIES: u32 = 85;
/// Numbers shared by more entries than this are not identifiers.
const MOST_WITH_A_NUMBER: usize = 50;
/// Neighbours with a higher degree are ignored.
const MOST_LINKS: usize = 50;
/// National registration number. Not unique across countries.
const HOME_NUMBER: &str = "company_number";
/// Relations that may connect duplicates. Any other link means two distinct entities.
const MAY_BE_ONE: &[&str] = &["possible_match", "related_to", "alias_of"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SamePair {
    pub one: EntityId,
    pub other: EntityId,
    /// Best matching name, which may differ from the display name.
    pub one_name: String,
    pub other_name: String,
    /// Name similarity in percent, not a probability.
    pub score: u8,
    pub why: Vec<Why>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Apart {
    pub one: EntityId,
    pub other: EntityId,
    pub reason: String,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merged {
    pub into: EntityId,
    pub value: String,
    pub display: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SamePairs {
    pub items: Vec<SamePair>,
    pub more: u32,
    /// Accounts that may share an owner, best first. Never merged.
    pub accounts: Vec<AccountPair>,
    pub more_accounts: u32,
    /// Pairs the user marked as different, newest first.
    pub apart: Vec<Apart>,
}

/// Official numbers: (register or property, number).
type Numbers = HashSet<(String, String)>;

/// Splits an entity value into register and number. Placeholders start with `?`.
fn official(value: &str) -> Option<(String, String)> {
    let (register, number) = value.split_once(':')?;
    (!value.starts_with('?')).then(|| (register.to_owned(), number.to_owned()))
}

/// Normalised number. Short ones are ignored because of collisions.
fn plain(number: &str) -> Option<String> {
    let all: String = number.chars().filter(|c| c.is_alphanumeric()).collect();
    let all = all.to_uppercase();
    let n = all.trim_start_matches('0');
    (n.len() >= 5 && n.contains(|c: char| c.is_ascii_digit())).then(|| n.to_owned())
}

fn by_numbers(a: &Numbers, b: &Numbers) -> Option<Why> {
    let other_in = |name: &String| {
        let of = |n: &Numbers| -> HashSet<String> {
            let mine = n.iter().filter(|(r, _)| r == name && r != HOME_NUMBER);
            mine.map(|(_, n)| n.clone()).collect()
        };
        let (x, y) = (of(a), of(b));
        !x.is_empty() && !y.is_empty() && x.is_disjoint(&y)
    };
    if a.intersection(b).any(|(name, _)| name != HOME_NUMBER) {
        Some(Why::SameNumber)
    } else if a.iter().any(|(name, _)| other_in(name)) {
        Some(Why::OtherNumber)
    } else {
        let of = |n: &Numbers| n.iter().filter_map(|(_, n)| plain(n)).collect::<HashSet<_>>();
        (!of(a).is_disjoint(&of(b))).then_some(Why::LikeNumber)
    }
}

struct Around<'a> {
    direct: HashSet<(EntityId, EntityId)>,
    with: HashMap<EntityId, HashSet<EntityId>>,
    rows: HashMap<EntityId, &'a EntityRow>,
}

impl<'a> Around<'a> {
    fn new(rows: &'a [EntityRow], links: &[LinkRow]) -> Self {
        let rows: HashMap<_, _> = rows.iter().map(|e| (e.id, e)).collect();
        let named = |id| rows.get(&id).is_some_and(|e| e.kind.needs_identity());
        let mut count: HashMap<EntityId, usize> = HashMap::new();
        for id in links.iter().flat_map(|l| [l.from, l.to]) {
            *count.entry(id).or_default() += 1;
        }
        let mut direct = HashSet::new();
        let mut with: HashMap<EntityId, HashSet<EntityId>> = HashMap::new();
        for l in links {
            for (a, b) in [(l.from, l.to), (l.to, l.from)] {
                if named(a) && named(b) && !MAY_BE_ONE.contains(&l.relation.as_str()) {
                    direct.insert((a, b));
                }
                // List entries found by name match each other trivially, so that's no evidence.
                let tells = l.relation != "possible_match"
                    && count.get(&b).is_some_and(|n| *n <= MOST_LINKS)
                    && rows
                        .get(&b)
                        .is_some_and(|e| !e.shared && e.kind != EntityType::LOCATION);
                if named(a) && tells {
                    with.entry(a).or_default().insert(b);
                }
            }
        }
        Self { direct, with, rows }
    }

    fn share(&self, a: EntityId, b: EntityId) -> bool {
        let of = |id| self.with.get(&id);
        of(a).zip(of(b)).is_some_and(|(x, y)| !x.is_disjoint(y))
    }
}

/// Possible duplicates without the pairs the user has ruled out.
pub fn same_pairs(case: &dyn Case) -> Result<SamePairs, CaseError> {
    let rows = case.entities(None, u32::MAX)?;
    let of = |kind: &EntityType| rows.iter().filter(|e| e.kind == *kind).collect::<Vec<_>>();
    let (people, companies) = (of(&EntityType::PERSON), of(&EntityType::COMPANY));
    let accounts = of(&EntityType::ACCOUNT).len();
    if people.len() < 2 && companies.len() < 2 && accounts < 2 {
        return Ok(SamePairs::default());
    }
    let links = case.links(None, u32::MAX)?;
    let around = Around::new(&rows, &links);
    let mut apart = case.apart()?;
    apart.retain(|a| around.rows.contains_key(&a.one) && around.rows.contains_key(&a.other));
    let known = Everybody::read(case, people.iter().chain(&companies).copied())?;

    let mut items = known.pairs(&people, PEOPLE, &around);
    items.extend(known.pairs(&companies, COMPANIES, &around));
    let refused: HashSet<_> = apart
        .iter()
        .flat_map(|a| [(a.one, a.other), (a.other, a.one)])
        .collect();
    items.retain(|p| !refused.contains(&(p.one, p.other)));
    items.sort_by_key(|p| (Reverse(p.score), p.one, p.other));
    let mut accounts = accounts::pairs(&rows, &links);
    accounts.retain(|p| !refused.contains(&(p.one, p.other)));
    Ok(SamePairs {
        more: cut(&mut items),
        items,
        more_accounts: cut(&mut accounts),
        accounts,
        apart,
    })
}

fn cut<P>(pairs: &mut Vec<P>) -> u32 {
    let more = u32::try_from(pairs.len().saturating_sub(MOST)).unwrap_or(u32::MAX);
    pairs.truncate(MOST);
    more
}

#[derive(Default)]
struct Everybody {
    known: HashMap<EntityId, Known>,
    numbers: HashMap<EntityId, Numbers>,
}

impl Everybody {
    fn read<'e>(case: &dyn Case, all: impl Iterator<Item = &'e EntityRow>) -> Result<Self, CaseError> {
        let mut made = Self::default();
        for e in all {
            let known = Known {
                kind: Some(e.kind.clone()),
                names: vec![(NameMeans::Name, e.display.clone())],
                ..Known::default()
            };
            made.known.insert(e.id, known);
            made.numbers
                .insert(e.id, official(&e.value).into_iter().collect());
        }
        // Merged entities contribute their names and numbers.
        for m in case.merged()? {
            made.name(m.into, &m.display);
            if let Some(n) = made.numbers.get_mut(&m.into) {
                n.extend(official(&m.value));
            }
        }
        // A property with the name of a register holds one of its numbers.
        let registers: BTreeSet<String> = made
            .numbers
            .values()
            .flatten()
            .map(|(r, _)| r.clone())
            .filter(|r| !r.contains(['*', '?', '[']))
            .collect();
        let mut asked = vec!["name", "other_name", "born", "country", "*_number"];
        asked.extend(registers.iter().map(String::as_str));
        for s in case.stated(&asked)? {
            match s.property.as_str() {
                "name" | "other_name" => made.name(s.entity, &s.value),
                "phone_number" => {}
                "born" | "country" => {
                    if let Some(k) = made.known.get_mut(&s.entity) {
                        let list = if s.property == "born" {
                            &mut k.born
                        } else {
                            &mut k.countries
                        };
                        if !list.contains(&s.value) {
                            list.push(s.value);
                        }
                    }
                }
                _ => {
                    if let Some(n) = made.numbers.get_mut(&s.entity) {
                        let number: String = s.value.split_whitespace().collect();
                        let exact = s.property.ends_with("_exact");
                        n.insert((s.property, if exact { number } else { number.to_uppercase() }));
                    }
                }
            }
        }
        Ok(made)
    }

    fn name(&mut self, of: EntityId, name: &str) {
        if let Some(k) = self.known.get_mut(&of)
            && !k.names.iter().any(|(_, n)| n == name)
        {
            k.names.push((NameMeans::Alias, name.to_owned()));
        }
    }

    /// No conflicting countries.
    fn may_share_a_country(&self, a: EntityId, b: EntityId) -> bool {
        let of = |id| -> HashSet<&str> {
            let known = self.known.get(&id).into_iter();
            known
                .flat_map(|k| &k.countries)
                .filter_map(|c| country(c))
                .collect()
        };
        let (x, y) = (of(a), of(b));
        x.is_empty() || y.is_empty() || !x.is_disjoint(&y)
    }

    /// Blocks by shared number.
    fn same_numbers(&self, all: &[&EntityRow]) -> BTreeSet<(usize, usize)> {
        let mut by_number: HashMap<String, BTreeSet<usize>> = HashMap::new();
        for (at, e) in all.iter().enumerate() {
            for (_, n) in self.numbers.get(&e.id).into_iter().flatten() {
                if let Some(n) = plain(n) {
                    by_number.entry(n).or_default().insert(at);
                }
            }
        }
        let some = by_number.values().filter(|a| a.len() <= MOST_WITH_A_NUMBER);
        some.flat_map(|with| {
            with.iter()
                .flat_map(move |a| with.range(a + 1..).map(move |b| (*a, *b)))
        })
        .collect()
    }

    fn pairs(&self, all: &[&EntityRow], least: u32, around: &Around<'_>) -> Vec<SamePair> {
        let known: Vec<&Known> = all.iter().filter_map(|e| self.known.get(&e.id)).collect();
        let named = Names::new(known).pairs(least);
        let mut numbered = self.same_numbers(all);
        for t in &named {
            numbered.remove(&(t.one, t.other));
        }
        let by_number = numbered.into_iter().map(|(one, other)| {
            let name = |i: usize| all.get(i).map(|e| e.display.clone()).unwrap_or_default();
            Twins {
                one,
                other,
                names: (name(one), name(other)),
                score: 0,
                why: Vec::new(),
            }
        });
        let found = named.into_iter().chain(by_number);
        found
            .filter_map(|t| self.weigh(all.get(t.one)?, all.get(t.other)?, t, least, around))
            .collect()
    }

    /// Combines names, numbers and links.
    fn weigh(
        &self,
        a: &EntityRow,
        b: &EntityRow,
        twins: Twins,
        least: u32,
        around: &Around<'_>,
    ) -> Option<SamePair> {
        let Twins {
            names: (one_name, other_name),
            mut score,
            mut why,
            ..
        } = twins;
        let numbers = by_numbers(self.numbers.get(&a.id)?, self.numbers.get(&b.id)?);
        let numbers = numbers.filter(|n| *n != Why::LikeNumber || self.may_share_a_country(a.id, b.id));
        match numbers {
            Some(Why::SameNumber) => score = 99,
            Some(Why::LikeNumber) => score = (score + 5).clamp(90, 97),
            // A company has one number per register. People may be issued a new one.
            Some(Why::OtherNumber) if a.kind == EntityType::COMPANY => return None,
            Some(Why::OtherNumber) => score = score.saturating_sub(8),
            _ => {}
        }
        if numbers != Some(Why::SameNumber) && around.direct.contains(&(a.id, b.id)) {
            return None;
        }
        // Numbers are the strongest reason, so list them first.
        if let Some(n) = numbers {
            let at = if n == Why::OtherNumber { why.len() } else { 0 };
            why.insert(at, n);
        }
        if around.share(a.id, b.id) {
            why.push(Why::SameNeighbour);
            score = score.max((score + 4).min(96));
        }
        (u32::from(score) >= least).then_some(SamePair {
            one: a.id,
            other: b.id,
            one_name,
            other_name,
            score,
            why,
        })
    }
}
