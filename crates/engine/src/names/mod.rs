//! Fuzzy matching of person and company names. Runs locally.
//!
//! Scores say how similar two names are, not that they belong to the same person.

mod countries;
mod pairs;
mod spelling;
mod usernames;

use crate::date;
use osint_model::{EntityType, NameMeans};
pub use pairs::Twins;
use serde::{Deserialize, Serialize};
use spelling::{Word, alike, words};
use std::{
    collections::{HashMap, HashSet},
    ops::RangeInclusive,
    sync::OnceLock,
};
use unicode_normalization::UnicodeNormalization;
pub use usernames::{CommonBecause, CommonName, common};

const WORDS: usize = 20;
/// Names of the looked-up entity that are compared.
const NAMES: usize = 20;
/// Cap for name-only matches: names are not unique.
const NAME_ONLY: f64 = 92.0;
/// Cap for common names.
const COMMON: f64 = 84.0;
const ONE_WORD: f64 = 82.0;
/// Taken off for a name that is itself uncertain.
const UNSURE: f64 = 5.0;

/// Reasons for and against a match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Why {
    SameName,
    OtherSpelling,
    WordOrder,
    /// One name has extra words.
    PartMissing,
    Initial,
    Alias,
    WeakAlias,
    /// Another name of the looked-up entity fits.
    OtherName,
    /// The same, but the case has that name only as possible.
    UnsureName,
    OneWord,
    CommonName,
    BornSame,
    BornDiffers,
    CountrySame,
    CountryDiffers,
    SameValue,
    SameNumber,
    /// Same number, but the register is unknown.
    LikeNumber,
    OtherNumber,
    SameNeighbour,
}

impl Why {
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::SameName => "same_name",
            Self::OtherSpelling => "other_spelling",
            Self::WordOrder => "word_order",
            Self::PartMissing => "part_missing",
            Self::Initial => "initial",
            Self::Alias => "alias",
            Self::WeakAlias => "weak_alias",
            Self::OtherName => "other_name",
            Self::UnsureName => "unsure_name",
            Self::OneWord => "one_word",
            Self::CommonName => "common_name",
            Self::BornSame => "born_same",
            Self::BornDiffers => "born_differs",
            Self::CountrySame => "country_same",
            Self::CountryDiffers => "country_differs",
            Self::SameValue => "same_value",
            Self::SameNumber => "same_number",
            Self::LikeNumber => "like_number",
            Self::OtherNumber => "other_number",
            Self::SameNeighbour => "same_neighbour",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Known {
    /// Any type if `None`.
    pub kind: Option<EntityType>,
    pub names: Vec<(NameMeans, String)>,
    pub born: Vec<String>,
    pub countries: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alike {
    pub at: usize,
    /// Name of the looked-up entity that fits best.
    pub searched: String,
    pub name: String,
    pub means: NameMeans,
    /// Similarity in percent, not a probability.
    pub score: u8,
    pub why: Vec<Why>,
}

struct Name {
    at: usize,
    means: NameMeans,
    shown: String,
    words: Vec<usize>,
}

struct Facts {
    kind: Option<EntityType>,
    born: Vec<Born>,
    countries: HashSet<&'static str>,
}

pub struct Names {
    /// Deduplicated, so each word is compared only once.
    words: Vec<Word>,
    counts: HashMap<String, usize>,
    names: Vec<Name>,
    facts: Vec<Facts>,
}

impl std::fmt::Debug for Names {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Names")
            .field("names", &self.names.len())
            .finish_non_exhaustive()
    }
}

/// Whether a name can be compared in full. Arabic, Hebrew, Chinese and others can't be turned into Latin.
#[must_use]
pub fn readable(name: &str) -> bool {
    spelling::readable(name)
}

#[must_use]
pub fn country(text: &str) -> Option<&'static str> {
    static BY_NAME: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    let by_name = BY_NAME.get_or_init(|| {
        let all = countries::COUNTRIES.iter();
        let names = all.flat_map(|(code, names)| names.iter().map(|n| (*n, *code)));
        // First entry wins.
        names.rev().collect()
    });
    let text = text.trim();
    if text.len() == 2 {
        let code = match text.to_ascii_uppercase().as_str() {
            "UK" => "GB".to_owned(),
            "EL" => "GR".to_owned(),
            c => c.to_owned(),
        };
        return countries::COUNTRIES
            .iter()
            .find(|(c, _)| *c == code)
            .map(|(c, _)| *c);
    }
    let mut plain = String::with_capacity(text.len());
    for c in text.nfkd().flat_map(char::to_lowercase) {
        match c {
            '&' => plain.push_str(" and "),
            c if c.is_alphanumeric() => plain.push(c),
            '\'' | '\u{2019}' | '\u{02BC}' | '\u{0300}'..='\u{036F}' => {}
            _ => plain.push(' '),
        }
    }
    let plain = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    by_name.get(plain.strip_prefix("the ").unwrap_or(&plain)).copied()
}

/// Year range of a date: "1962 to 1964" gives 1962..=1964.
fn years(text: &str) -> Option<RangeInclusive<i32>> {
    let numbers = text.split(|c: char| !c.is_ascii_digit()).filter(|n| n.len() == 4);
    let years = numbers
        .filter_map(|n| n.parse().ok())
        .filter(|y| (1800..2200).contains(y));
    let years: Vec<i32> = years.collect();
    Some(*years.iter().min()?..=*years.iter().max()?)
}

struct Born {
    years: RangeInclusive<i32>,
    /// Possible moments, if the text is a single date.
    within: Option<RangeInclusive<i64>>,
}

impl Born {
    fn fits(&self, other: &Self) -> bool {
        match (&self.within, &other.within) {
            (Some(a), Some(b)) => a.start() <= b.end() && b.start() <= a.end(),
            _ => self.near(other, 0),
        }
    }

    fn near(&self, other: &Self, slack: i32) -> bool {
        let (x, y) = (&self.years, &other.years);
        *x.start() - slack <= *y.end() && *y.start() - slack <= *x.end()
    }
}

fn birth(text: &str) -> Option<Born> {
    // Without the time, which some sources add.
    let date = date::read(text)
        .ok()
        .and_then(|d| date::read(&date::written(d)?).ok());
    Some(Born {
        years: years(text)?,
        within: date.map(|d| d.at..=d.last()),
    })
}

fn facts(k: &Known) -> Facts {
    Facts {
        kind: k.kind.clone(),
        born: k.born.iter().filter_map(|b| birth(b)).collect(),
        countries: k.countries.iter().filter_map(|c| country(c)).collect(),
    }
}

/// Words that carry meaning, without legal forms and particles.
fn telling<'w>(all: &[usize], word: impl Fn(usize) -> Option<&'w Word>, company: bool) -> Vec<usize> {
    let keep = |n: &&usize| word(**n).is_some_and(|w| !(w.little || company && w.legal));
    let left: Vec<usize> = all.iter().filter(keep).copied().collect();
    if left.is_empty() { all.to_vec() } else { left }
}

impl Names {
    pub fn new<'a>(all: impl IntoIterator<Item = &'a Known>) -> Self {
        let mut made = Self {
            words: Vec::new(),
            counts: HashMap::new(),
            names: Vec::new(),
            facts: Vec::new(),
        };
        let mut known: HashMap<String, usize> = HashMap::new();
        for (at, k) in all.into_iter().enumerate() {
            let mut own: HashSet<String> = HashSet::new();
            for (means, shown) in &k.names {
                let mut list = Vec::new();
                for word in words(shown).into_iter().take(WORDS) {
                    own.insert(word.sound.clone());
                    list.push(*known.entry(word.plain.clone()).or_insert_with(|| {
                        made.words.push(word);
                        made.words.len() - 1
                    }));
                }
                if !list.is_empty() {
                    made.names.push(Name {
                        at,
                        means: *means,
                        shown: shown.clone(),
                        words: list,
                    });
                }
            }
            for sound in own {
                *made.counts.entry(sound).or_default() += 1;
            }
            made.facts.push(facts(k));
        }
        made
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    fn count(&self, w: &Word) -> usize {
        self.counts.get(&w.sound).copied().unwrap_or(0)
    }

    #[expect(clippy::cast_precision_loss, reason = "counts of names are small")]
    fn weight(&self, w: &Word) -> f64 {
        (1.0 + self.facts.len() as f64 / (1.0 + self.count(w) as f64)).ln()
    }

    /// Matches with at least `least` percent, best first. Every name of `who` is compared and the best one
    /// counts, so more names never add up. An alias of `who` is another name, a weak one is only possible. Birth and
    /// country adjust the score but never drop a match, because lists contain errors.
    #[must_use]
    pub fn search(&self, who: &Known, least: u32) -> Vec<Alike> {
        let me = facts(who);
        let mut best: HashMap<usize, (Alike, f64)> = HashMap::new();
        let mut done: HashSet<Vec<String>> = HashSet::new();
        // Names share words, and comparing one with the whole list takes most of the time.
        let mut known: HashMap<String, Vec<f64>> = HashMap::new();
        for (own, searched) in &who.names {
            let mine: Vec<Word> = words(searched).into_iter().take(WORDS).collect();
            if done.len() >= NAMES || !done.insert(mine.iter().map(|w| w.plain.clone()).collect()) {
                continue;
            }
            for m in &mine {
                known
                    .entry(m.plain.clone())
                    .or_insert_with(|| self.words.iter().map(|w| alike(m, w)).collect());
            }
            let table: Vec<&[f64]> = mine
                .iter()
                .map(|m| known.get(&m.plain).map_or(&[][..], Vec::as_slice))
                .collect();
            let mine: Vec<&Word> = mine.iter().collect();
            let sim = |i: usize, w: usize| table.get(i).and_then(|r| r.get(w)).copied().unwrap_or(0.0);
            for n in &self.names {
                let Some(facts) = self.facts.get(n.at) else {
                    continue;
                };
                if me.kind.is_some() && facts.kind.is_some() && me.kind != facts.kind {
                    continue;
                }
                let Some((mut name_score, mut why)) = self.compare(&mine, sim, n, me.kind.as_ref()) else {
                    continue;
                };
                match own {
                    NameMeans::Name => {}
                    NameMeans::Alias => why.push(Why::OtherName),
                    NameMeans::WeakAlias => {
                        why.push(Why::UnsureName);
                        name_score -= UNSURE;
                    }
                }
                if name_score < f64::from(least) {
                    continue;
                }
                let score = weigh(name_score, &mut why, &me, facts);
                let better = best.get(&n.at).is_none_or(|(b, exact)| {
                    let simpler = b.searched == *searched && b.means != NameMeans::Name;
                    score > *exact || simpler && score >= *exact
                });
                if better {
                    let found = Alike {
                        at: n.at,
                        searched: searched.clone(),
                        name: n.shown.clone(),
                        means: n.means,
                        score: percent(score),
                        why,
                    };
                    best.insert(n.at, (found, score));
                }
            }
        }
        let mut all: Vec<(Alike, f64)> = best.into_values().collect();
        all.sort_by(|(a, x), (b, y)| y.total_cmp(x).then(a.at.cmp(&b.at)));
        all.into_iter().map(|(a, _)| a).collect()
    }

    /// Name similarity in percent. `sim` compares one of my words with any word.
    fn compare(
        &self,
        mine: &[&Word],
        sim: impl Fn(usize, usize) -> f64,
        other: &Name,
        kind: Option<&EntityType>,
    ) -> Option<(f64, Vec<Why>)> {
        let company = kind == Some(&EntityType::COMPANY);
        let person = kind == Some(&EntityType::PERSON);
        let a = telling(
            &(0..mine.len()).collect::<Vec<_>>(),
            |i| mine.get(i).copied(),
            company,
        );
        let b = telling(&other.words, |w| self.words.get(w), company);
        let mut free: Vec<usize> = (0..b.len()).collect();
        let mut pairs: Vec<(usize, usize, f64)> = Vec::new();
        // Greedy: best pairs first.
        let mut all: Vec<(usize, usize, f64)> = a
            .iter()
            .enumerate()
            .flat_map(|(i, x)| b.iter().enumerate().map(move |(j, y)| (i, j, *x, *y)))
            .map(|(i, j, x, y)| (i, j, sim(x, y)))
            .filter(|(_, _, s)| *s > 0.0)
            .collect();
        if all.is_empty() && a.len() == b.len() {
            return None;
        }
        all.sort_by(|x, y| y.2.total_cmp(&x.2));
        for (i, j, s) in all {
            if free.contains(&j) && !pairs.iter().any(|p| p.0 == i) {
                free.retain(|f| *f != j);
                pairs.push((i, j, s));
            }
        }
        pairs.sort_by_key(|p| p.0);
        let word = |i: usize| a.get(i).and_then(|n| mine.get(*n)).copied();
        let theirs = |j: usize| b.get(j).and_then(|n| self.words.get(*n));
        let sound = |list: Vec<&Word>| list.iter().map(|w| w.sound.as_str()).collect::<String>();
        let one = sound((0..a.len()).filter_map(word).collect());
        // "Al Qasr" vs "Alqasr".
        let joined = a.len() != b.len()
            && one.chars().count() > 4
            && one == sound((0..b.len()).filter_map(theirs).collect());
        let mut why = Vec::new();
        let mut score = if joined {
            why.push(Why::OtherSpelling);
            98.0
        } else {
            // A single shared word (e.g. a surname) only counts if it is the whole name.
            let enough = pairs.len() >= 2 || (a.len() == 1 && b.len() == 1) || !person;
            let initial = |s: f64| (s - spelling::INITIAL).abs() < 1e-9;
            // Initials alone match too much.
            if pairs.iter().all(|p| initial(p.2)) || !enough {
                return None;
            }
            // Use the weight of the matched word. A new spelling only looks rare.
            let rare = |i: usize| {
                let pair = pairs.iter().find(|p| p.0 == i).and_then(|p| theirs(p.1));
                pair.or_else(|| word(i)).map_or(0.0, |w| self.weight(w))
            };
            let total_a: f64 = (0..a.len()).map(rare).sum();
            let total_b: f64 = (0..b.len()).filter_map(theirs).map(|w| self.weight(w)).sum();
            let (mut have_a, mut have_b) = (0.0, 0.0);
            for (i, j, s) in &pairs {
                have_a += rare(*i) * s;
                have_b += theirs(*j).map_or(0.0, |w| self.weight(w)) * s;
            }
            let (cover_a, cover_b) = (have_a / total_a, have_b / total_b);
            let (short, long) = if a.len() <= b.len() {
                (cover_a, cover_b)
            } else {
                (cover_b, cover_a)
            };
            // People often omit a name part such as the patronymic. For companies it means another company.
            let share = if person { 0.75 } else { 0.5 };
            let all_same = pairs.iter().all(|p| p.2 >= 1.0);
            let whole = pairs.len() == a.len() && pairs.len() == b.len();
            why.push(if all_same && whole {
                Why::SameName
            } else if all_same {
                Why::PartMissing
            } else {
                Why::OtherSpelling
            });
            if !all_same && !whole {
                why.push(Why::PartMissing);
            }
            if pairs.iter().any(|p| initial(p.2)) {
                why.push(Why::Initial);
            }
            if !pairs.is_sorted_by_key(|p| p.1) {
                why.push(Why::WordOrder);
            }
            100.0 * short.mul_add(share, long * (1.0 - share))
        };
        match other.means {
            NameMeans::Name => {}
            NameMeans::Alias => why.push(Why::Alias),
            NameMeans::WeakAlias => {
                why.push(Why::WeakAlias);
                score -= UNSURE;
            }
        }
        if person && a.len() == 1 {
            why.push(Why::OneWord);
            score = score.min(ONE_WORD);
        }
        // 0.3 %, but at least five.
        let many = (self.facts.len() * 3 / 1000).max(5);
        let shared = pairs.iter().filter_map(|p| theirs(p.1));
        if !pairs.is_empty() && shared.map(|w| self.count(w)).all(|n| n >= many) {
            why.push(Why::CommonName);
            score = score.min(COMMON);
        }
        Some((score.clamp(0.0, 100.0), why))
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "between 0 and 100"
)]
fn percent(score: f64) -> u8 {
    score.round() as u8
}

fn weigh(name: f64, why: &mut Vec<Why>, me: &Facts, other: &Facts) -> f64 {
    let person = me.kind == Some(EntityType::PERSON);
    let mut score = name;
    let mut confirmed = false;
    if !me.born.is_empty() && !other.born.is_empty() {
        let any = |same: &dyn Fn(&Born, &Born) -> bool| {
            me.born.iter().any(|x| other.born.iter().any(|y| same(x, y)))
        };
        if any(&Born::fits) {
            why.push(Why::BornSame);
            confirmed = true;
            score += 6.0;
        } else if !any(&|x, y| x.near(y, 1)) {
            why.push(Why::BornDiffers);
            score -= 15.0;
        }
    }
    if !me.countries.is_empty() && !other.countries.is_empty() {
        if me.countries.is_disjoint(&other.countries) {
            why.push(Why::CountryDiffers);
            score -= 4.0;
        } else {
            why.push(Why::CountrySame);
            score += 3.0;
        }
    }
    let most = if why.contains(&Why::CommonName) && !confirmed {
        COMMON
    } else if person && !confirmed || why.contains(&Why::CommonName) {
        NAME_ONLY
    } else {
        99.0 // a name never proves who it is
    };
    score.clamp(0.0, most)
}

#[cfg(test)]
mod tests;
