//! Finds all similar pairs in a set of names without comparing everything to everything.

use super::{Facts, Name, Names, Why, percent, spelling, telling, weigh};
use osint_model::{EntityType, NameMeans};
use std::collections::{HashMap, HashSet};

/// Blocking keys shared by more names than this are skipped.
const MOST_WITH_A_WORD: usize = 400;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Twins {
    pub one: usize,
    /// Index of the second name, always greater than the first.
    pub other: usize,
    pub names: (String, String),
    /// Similarity in percent, not a probability.
    pub score: u8,
    pub why: Vec<Why>,
}

/// Upper bound on missing letters for a similarity of 0.9, by length of the common prefix. Follows from the
/// weights in [`spelling::jaro_winkler`].
const MAY_MISS: [f64; 5] = [0.3, 1.0 / 3.0, 0.375, 3.0 / 7.0, 0.5];

/// Word with a letter signature for cheap rejection.
pub(super) struct Glance {
    word: usize,
    /// Bitmask of its letters, with repeated ones in the upper half. Collisions can only hide differences, so
    /// the filter never rejects a real match.
    letters: u128,
    start: [char; 4],
}

impl Glance {
    pub(super) fn new(word: usize, sound: &str) -> Self {
        let mut letters = 0;
        for c in sound.chars() {
            let bit = 1 << (u32::from(c) % 64);
            letters |= if letters & bit == 0 { bit } else { bit << 64 };
        }
        let mut all = sound.chars();
        let start = std::array::from_fn(|_| all.next().unwrap_or_default());
        Self { word, letters, start }
    }

    /// Cheap upper bound check before the real comparison.
    #[expect(clippy::cast_precision_loss, reason = "words are short")]
    pub(super) fn could_be(&self, other: &Self, mine: usize, theirs: usize) -> bool {
        // Lower bound of what is missing. Rejects almost all pairs.
        if (self.letters ^ other.letters).count_ones() as usize * 2 > mine.max(theirs) {
            return false;
        }
        let miss = f64::from((self.letters & !other.letters).count_ones()) / mine as f64
            + f64::from((other.letters & !self.letters).count_ones()) / theirs as f64;
        let same = self.start.iter().zip(&other.start).take_while(|(a, b)| a == b);
        MAY_MISS.get(same.count()).is_some_and(|m| miss <= m + 1e-9)
    }
}

impl Names {
    /// Similar words for every word, excluding itself.
    fn alike_words(&self) -> Vec<Vec<(usize, f64)>> {
        let mut near: Vec<Vec<(usize, f64)>> = vec![Vec::new(); self.words.len()];
        let mut note = |a: usize, b: usize| {
            let (Some(x), Some(y)) = (self.words.get(a), self.words.get(b)) else {
                return;
            };
            let s = spelling::alike(x, y);
            if s > 0.0 && !near.get(a).is_some_and(|n| n.iter().any(|(w, _)| *w == b)) {
                for (from, to) in [(a, b), (b, a)] {
                    if let Some(n) = near.get_mut(from) {
                        n.push((to, s));
                    }
                }
            }
        };
        let mut by_sound: HashMap<&str, Vec<usize>> = HashMap::new();
        let mut by_name: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut by_length: Vec<Vec<Glance>> = Vec::new();
        for (n, w) in self.words.iter().enumerate() {
            by_sound.entry(&w.sound).or_default().push(n);
            if let Some(g) = w.same_as {
                by_name.entry(g).or_default().push(n);
            }
            let long = w.sound.chars().count();
            if long >= 4 && !w.sound.contains(|c: char| c.is_ascii_digit()) {
                by_length.resize_with(by_length.len().max(long + 1), Vec::new);
                if let Some(l) = by_length.get_mut(long) {
                    l.push(Glance::new(n, &w.sound));
                }
            }
        }
        for same in by_sound.into_values().chain(by_name.into_values()) {
            for (i, a) in same.iter().enumerate() {
                same.iter().skip(i + 1).for_each(|b| note(*a, *b));
            }
        }
        for (x, short) in by_length.iter().enumerate() {
            for (y, long) in by_length.iter().enumerate().skip(x).take(4) {
                for (i, a) in short.iter().enumerate() {
                    // Few pairs get here, so the filter pays off.
                    let from = if x == y { i + 1 } else { 0 };
                    let some = long.iter().skip(from).filter(|b| a.could_be(b, x, y));
                    some.for_each(|b| note(a.word, b.word));
                }
            }
        }
        near
    }

    /// Pairs with at least `least` percent, each once, scored by their best names. Unlike [`Names::search`]
    /// it uses all names on both sides.
    #[must_use]
    pub fn pairs(&self, least: u32) -> Vec<Twins> {
        let near = self.alike_words();
        let facts = |n: &Name| self.facts.get(n.at);
        let kind = |n: &Name| facts(n).and_then(|f| f.kind.as_ref());
        let told: Vec<Vec<usize>> = self
            .names
            .iter()
            .map(|n| {
                let company = kind(n) == Some(&EntityType::COMPANY);
                telling(&n.words, |w| self.words.get(w), company)
            })
            .collect();
        let single = |w: &usize| {
            let mut sound = self.words.get(*w).into_iter().flat_map(|w| w.sound.chars());
            sound.next().is_some_and(char::is_alphabetic) && sound.next().is_none()
        };
        let mut with_word: Vec<Vec<usize>> = vec![Vec::new(); self.words.len()];
        // Catches "Al Qasr" vs "Alqasr" and people with common names, which share no usable word.
        let mut whole: HashMap<String, Vec<usize>> = HashMap::new();
        for (n, words) in told.iter().enumerate() {
            for w in words.iter().filter(|w| !single(w)) {
                if let Some(l) = with_word.get_mut(*w).filter(|l| l.last() != Some(&n)) {
                    l.push(n);
                }
            }
            let sounds = words.iter().filter_map(|w| self.words.get(*w));
            let joined: String = sounds.map(|w| w.sound.as_str()).collect();
            whole.entry(joined).or_default().push(n);
        }
        let mut same_whole: HashMap<usize, &[usize]> = HashMap::new();
        for same in whole
            .values()
            .filter(|s| (2..=MOST_WITH_A_WORD).contains(&s.len()))
        {
            same_whole.extend(same.iter().map(|n| (*n, same.as_slice())));
        }

        let mut best: HashMap<(usize, usize), (Twins, f64)> = HashMap::new();
        for (n, (name, words)) in self.names.iter().zip(&told).enumerate() {
            let person = kind(name) == Some(&EntityType::PERSON);
            let mut shared: HashMap<usize, usize> = HashMap::new();
            for w in words.iter().filter(|w| !single(w)) {
                let others = near.get(*w).into_iter().flatten().map(|(v, _)| *v);
                let lists = std::iter::once(*w).chain(others).filter_map(|v| with_word.get(v));
                // Two spellings within one name count as one shared word.
                let of_this: HashSet<usize> = lists
                    .filter(|l| l.len() <= MOST_WITH_A_WORD)
                    .flat_map(|l| l.iter().copied())
                    .filter(|o| *o > n)
                    .collect();
                for o in of_this {
                    *shared.entry(o).or_default() += 1;
                }
            }
            // For people, one shared word is only enough if nothing but initials is left.
            let short = |w: &[usize]| w.len() == 1 || w.iter().any(&single);
            let mine_short = short(words);
            shared.retain(|o, count| {
                !person || *count >= 2 || mine_short || told.get(*o).is_some_and(|w| short(w))
            });
            let whole = same_whole.get(&n).copied().unwrap_or_default();
            let others: HashSet<usize> = shared
                .into_keys()
                .chain(whole.iter().copied().filter(|o| *o > n))
                .collect();
            for o in others {
                let Some(other) = self.names.get(o) else { continue };
                let (Some(me), Some(them)) = (facts(name), facts(other)) else {
                    continue;
                };
                if name.at == other.at || me.kind != them.kind {
                    continue;
                }
                if let Some((twins, score)) = self.twins(name, other, me, them, &near, least) {
                    let old = best.get(&(twins.one, twins.other));
                    // On a tie, prefer the simpler explanation.
                    let better = old.is_none_or(|(b, s)| {
                        score > *s || (score - s).abs() < 1e-9 && twins.why.len() < b.why.len()
                    });
                    if better {
                        best.insert((twins.one, twins.other), (twins, score));
                    }
                }
            }
        }
        let mut all: Vec<Twins> = best.into_values().map(|(t, _)| t).collect();
        all.sort_by_key(|t| (t.one, t.other));
        all
    }

    fn twins(
        &self,
        name: &Name,
        other: &Name,
        me: &Facts,
        them: &Facts,
        near: &[Vec<(usize, f64)>],
        least: u32,
    ) -> Option<(Twins, f64)> {
        let mine: Vec<_> = name.words.iter().filter_map(|w| self.words.get(*w)).collect();
        let sim = |i: usize, w: usize| {
            let Some(v) = name.words.get(i) else { return 0.0 };
            if *v == w {
                return 1.0;
            }
            let known = near.get(*v).and_then(|n| n.iter().find(|(x, _)| *x == w));
            match (known, self.words.get(*v), self.words.get(w)) {
                (Some((_, s)), _, _) => *s,
                // Initials are not in the similarity table, as they match too much.
                (None, Some(a), Some(b)) if a.sound.len() == 1 || b.sound.len() == 1 => spelling::alike(a, b),
                _ => 0.0,
            }
        };
        let (score, mut why) = self.compare(&mine, sim, other, me.kind.as_ref())?;
        if score < f64::from(least) {
            return None;
        }
        if name.means != NameMeans::Name && other.means == NameMeans::Name {
            why.push(Why::Alias);
        }
        let score = weigh(score, &mut why, me, them);
        let (first, second) = if name.at < other.at {
            (name, other)
        } else {
            (other, name)
        };
        let twins = Twins {
            one: first.at,
            other: second.at,
            names: (first.shown.clone(), second.shown.clone()),
            score: percent(score),
            why,
        };
        Some((twins, score))
    }
}
