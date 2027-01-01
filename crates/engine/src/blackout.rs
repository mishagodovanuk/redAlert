//! Redacts hidden names from every text of a report (ADR 0048).

use osint_model::EntityType;
use std::collections::{HashMap, HashSet};

/// Language neutral replacement.
pub const BLACK: &str = "■■■";

/// Shorter texts only match as whole words.
const LONG: usize = 5;
/// Compared from the end: the prefix may be written in several ways.
const DIGITS: usize = 9;
/// Longest case ending of a declined name: `Коваль`, `Ковалями`.
const ENDING: usize = 3;

/// Folds case, apostrophes and spaces.
fn same(c: char) -> impl Iterator<Item = char> {
    let c = match c {
        '\u{2019}' | '\u{02BC}' | '\u{2018}' | '`' => '\'',
        '\u{a0}' | '\u{202f}' | '\t' | '\n' => ' ',
        c => c,
    };
    c.to_lowercase()
}

fn folded(s: &str) -> Vec<char> {
    s.chars().flat_map(same).collect()
}

fn encoded(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

fn words(s: &str) -> Vec<&str> {
    s.split(|c: char| !c.is_alphanumeric() && !matches!(c, '\'' | '\u{2019}' | '\u{02BC}'))
        .filter(|w| !w.is_empty())
        .collect()
}

/// Name part without its case ending.
struct NamePart {
    stems: Vec<Vec<char>>,
    most: usize,
}

impl NamePart {
    fn new(word: &str) -> Option<Self> {
        let w = folded(word);
        if w.len() < 3 || w.iter().any(|c| c.is_numeric()) {
            return None;
        }
        let cut = match w.as_slice() {
            [.., 'и' | 'і', 'й'] if w.len() > 5 => 2,
            [.., 'а' | 'о' | 'я' | 'й' | 'ь' | 'a' | 'o' | 'y'] if w.len() >= 5 => 1,
            _ => 0,
        };
        let stem = w.get(..w.len() - cut)?.to_vec();
        let mut stems = vec![stem.clone()];
        // Consonant shift: Ольга, Ользі.
        if let ([.., 'а'], Some((last, rest))) = (w.as_slice(), stem.split_last()) {
            let other = match last {
                'г' => Some('з'),
                'к' => Some('ц'),
                'х' => Some('с'),
                _ => None,
            };
            stems.extend(other.map(|c| [rest, &[c]].concat()));
        }
        Some(Self {
            stems,
            most: w.len() + ENDING,
        })
    }

    fn is(&self, word: &[char]) -> bool {
        word.len() <= self.most && self.stems.iter().any(|s| word.starts_with(s))
    }
}

struct Looked<'t> {
    text: &'t str,
    letters: Vec<char>,
    at: Vec<(usize, usize)>,
}

impl<'t> Looked<'t> {
    fn new(text: &'t str) -> Self {
        let (mut letters, mut at) = (Vec::with_capacity(text.len()), Vec::with_capacity(text.len()));
        for (start, c) in text.char_indices() {
            for l in same(c) {
                letters.push(l);
                at.push((start, start + c.len_utf8()));
            }
        }
        Self { text, letters, at }
    }

    fn inside_word(&self, place: usize) -> bool {
        let is = |i: Option<usize>| {
            i.and_then(|i| self.letters.get(i))
                .is_some_and(|c| c.is_alphanumeric())
        };
        is(place.checked_sub(1)) && is(Some(place))
    }
}

#[derive(Default)]
pub(crate) struct Blackout {
    texts: HashMap<(char, Option<char>), HashSet<Vec<char>>>,
    numbers: Vec<Vec<char>>,
    names: Vec<NamePart>,
    hints: Vec<Vec<char>>,
}

impl Blackout {
    pub(crate) fn text(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        let parts = words(text);
        let mut all = vec![text.to_owned(), encoded(text), text.replace(' ', "%20")];
        all.push(encoded(text).replace('+', "%20"));
        if (2..=4).contains(&parts.len()) && text.contains(' ') {
            let mut back = parts.clone();
            back.rotate_left(parts.len() - 1);
            let mut front = parts.clone();
            front.rotate_left(1);
            for order in [&parts, &back, &front] {
                for between in ["", " ", "-", "_", ".", "+", ", "] {
                    all.push(order.join(between));
                }
                all.push(encoded(&order.join(" ")));
                all.push(encoded(&order.join(" ")).replace('+', "%20"));
            }
        }
        for letters in all.iter().map(|t| folded(t)) {
            if let Some(first) = letters.first() {
                let start = (*first, letters.get(1).copied());
                self.texts.entry(start).or_default().insert(letters);
            }
        }
    }

    /// Hides an entity value in all its common spellings.
    pub(crate) fn value(&mut self, kind: &EntityType, text: &str) {
        self.text(text);
        let mut hint = |w: &str| {
            let w = folded(w);
            if w.len() >= 4 {
                self.hints.push(w);
            }
        };
        if *kind == EntityType::PERSON {
            for w in words(text) {
                hint(w);
                self.names.extend(NamePart::new(w));
            }
        } else if *kind == EntityType::EMAIL {
            hint(text.split('@').next().unwrap_or_default());
        } else if *kind == EntityType::USERNAME || *kind == EntityType::ACCOUNT {
            hint(text.rsplit(['/', '@']).next().unwrap_or_default());
        } else if *kind == EntityType::PHONE {
            let digits: Vec<char> = text.chars().filter(char::is_ascii_digit).collect();
            if digits.len() >= 7 {
                self.numbers
                    .push(digits[digits.len().saturating_sub(DIGITS)..].to_vec());
            }
        }
    }

    fn places(&self, t: &Looked<'_>) -> Vec<(usize, usize)> {
        let mut found = Vec::new();
        for (start, first) in t.letters.iter().enumerate() {
            let next = t.letters.get(start + 1).copied();
            let either = [Some((*first, next)), next.map(|_| (*first, None))];
            for text in either
                .iter()
                .flatten()
                .filter_map(|k| self.texts.get(k))
                .flatten()
            {
                let end = start + text.len();
                if t.letters.get(start..end) == Some(text)
                    && (text.len() >= LONG || !(t.inside_word(start) || t.inside_word(end)))
                {
                    found.push((start, end));
                }
            }
        }
        for number in &self.numbers {
            for start in 0..t.letters.len() {
                let mut at = start;
                let all = number.iter().all(|digit| {
                    while at > start && matches!(t.letters.get(at), Some(' ' | '-' | '(' | ')' | '.' | '/')) {
                        at += 1;
                    }
                    at += 1;
                    t.letters.get(at - 1) == Some(digit)
                });
                if all {
                    found.push((start, at));
                }
            }
        }
        if !self.names.is_empty() {
            let mut start = 0;
            while start < t.letters.len() {
                let in_word = |i: &usize| t.letters.get(*i).is_some_and(|c| c.is_alphabetic() || *c == '\'');
                let end = (start..).find(|i| !in_word(i)).unwrap_or(start);
                let word = t.letters.get(start..end).unwrap_or_default();
                // Names are capitalised. The same word in lower case usually isn't one.
                let large =
                    t.at.get(start)
                        .and_then(|(from, _)| t.text.get(*from..))
                        .and_then(|s| s.chars().next())
                        .is_some_and(|c| !c.is_lowercase());
                if large && !word.is_empty() && self.names.iter().any(|n| n.is(word)) {
                    found.push((start, end));
                }
                start = end.max(start + 1);
            }
        }
        found
    }

    /// Returns the redacted text and whether anything was replaced.
    pub(crate) fn strike(&self, text: &mut String) -> bool {
        let looked = Looked::new(text);
        let mut places = self.places(&looked);
        if places.is_empty() {
            return false;
        }
        places.sort_unstable();
        let mut out = String::with_capacity(text.len());
        let mut done = 0;
        for (start, end) in places {
            let (Some((from, _)), Some((_, to))) = (looked.at.get(start), looked.at.get(end - 1)) else {
                continue;
            };
            if *to <= done {
                continue;
            }
            // Merge overlapping and adjacent ranges.
            if *from > done || !out.ends_with(BLACK) {
                out.push_str(text.get(done..*from).unwrap_or_default());
                out.push_str(BLACK);
            }
            done = *to;
        }
        out.push_str(text.get(done..).unwrap_or_default());
        *text = out;
        true
    }

    /// Whether a remaining text could still identify someone who was hidden.
    pub(crate) fn is_near(&self, text: &str) -> bool {
        let letters = folded(text);
        self.hints
            .iter()
            .any(|h| letters.windows(h.len()).any(|w| w == h.as_slice()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn without(kind: &EntityType, value: &str, text: &str) -> String {
        let mut b = Blackout::default();
        b.value(kind, value);
        let mut out = text.to_owned();
        b.strike(&mut out);
        out
    }

    #[test]
    fn a_name_goes_in_every_form_in_which_people_write_it() {
        for (text, left) in [
            ("JANE ROE owns it", "■■■ owns it"),
            ("Roe, Jane was there", "■■■ was there"),
            ("Mrs Roe and Jane’s car", "Mrs ■■■ and ■■■ car"),
            ("https://a.example/jane-roe/x", "https://a.example/■■■/x"),
            (
                "https://a.example/?q=Jane%20Roe&p=1",
                "https://a.example/?q=■■■&p=1",
            ),
            ("https://a.example/?q=jane+roe", "https://a.example/?q=■■■"),
            ("janeroe77", "■■■77"),
            ("Nobody roams here", "Nobody roams here"),
        ] {
            assert_eq!(without(&EntityType::PERSON, "Jane Roe", text), left, "{text}");
        }
    }

    #[test]
    fn a_ukrainian_name_goes_when_it_is_declined() {
        for (name, text) in [
            ("Ольга Вигаданенко", "Ользі Вигаданенко"),
            ("Тарас Вигаданенко", "Вигаданенкові Тарасу"),
            ("Марія Вигадана", "Марії Вигаданої"),
            ("Ігор Вигадливський", "Ігорем Вигадливським"),
            ("Лук’ян Вигадько", "Лук'яна Вигадька"),
        ] {
            let left = without(&EntityType::PERSON, name, &format!("Про {text}, нічого."));
            assert!(
                left == "Про ■■■ ■■■, нічого." || left == "Про ■■■, нічого.",
                "{text}: {left}"
            );
        }
        let address = "https://a.example/%D0%A2%D0%B0%D1%80%D0%B0%D1%81%20%D0%92%D0%B8%D0%B3";
        assert_eq!(
            without(&EntityType::PERSON, "Тарас Виг", address),
            "https://a.example/■■■"
        );
    }

    #[test]
    fn a_phone_number_goes_however_it_is_written() {
        for text in ["+380 44 123 45 67", "(044) 123-45-67", "00380441234567"] {
            let left = without(&EntityType::PHONE, "+380441234567", text);
            assert!(!left.contains("123") && left.contains(BLACK), "{left}");
        }
        assert_eq!(without(&EntityType::PHONE, "+380441234567", "1234567"), "1234567");
    }

    #[test]
    fn a_short_value_goes_only_as_a_word() {
        assert_eq!(
            without(&EntityType::USERNAME, "al", "al is not also al."),
            "■■■ is not also ■■■."
        );
    }

    #[test]
    fn what_points_to_somebody_is_noticed() {
        let mut b = Blackout::default();
        b.value(&EntityType::PERSON, "Jane Roebuck");
        b.value(&EntityType::EMAIL, "harbour7@mail.example");
        assert!(b.is_near("j.roebuck@mail.example") && b.is_near("https://a.example/Harbour7"));
        assert!(!b.is_near("other@mail.example"));
    }

    proptest! {
        #[test]
        fn nothing_left_out_stays(before in "\\PC{0,12}", value in "[\\w.@/' -]{5,20}", after in "\\PC{0,12}", upper: bool) {
            prop_assume!(!value.trim().is_empty());
            let value = value.trim();
            let shown = if upper { value.to_uppercase() } else { value.to_owned() };
            let mut text = format!("{before}{shown}{after}");
            let mut b = Blackout::default();
            b.text(value);
            b.strike(&mut text);
            let (left, gone) = (folded(&text), folded(value));
            if gone.len() >= LONG {
                prop_assert!(!left.windows(gone.len()).any(|w| w == gone.as_slice()), "{text}");
            }
        }

        #[test]
        fn what_has_nothing_to_go_stays_as_it_is(text in "[a-m \\PC]{0,40}") {
            let mut same = text.clone();
            let mut b = Blackout::default();
            b.text("zzzzzz");
            prop_assume!(!text.to_lowercase().contains("zzzzzz"));
            prop_assert!(!b.strike(&mut same));
            prop_assert_eq!(same, text);
        }
    }
}
