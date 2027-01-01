//! Detects common usernames, which are weak evidence.

use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::OnceLock};

/// Shorter usernames are taken on nearly every site.
const SHORT: usize = 5;
/// More digits than a year make it distinctive again.
const YEAR: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum CommonBecause {
    Short,
    Name,
    Word,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct CommonName {
    pub username: String,
    pub why: CommonBecause,
}

/// Roles of a word in the list, as bit flags.
#[derive(Debug, Clone, Copy, Default)]
struct Is {
    given: bool,
    family: bool,
    word: bool,
    around: bool,
}

fn list() -> &'static HashMap<&'static str, Is> {
    static LIST: OnceLock<HashMap<&'static str, Is>> = OnceLock::new();
    LIST.get_or_init(|| {
        let mut all: HashMap<&str, Is> = HashMap::new();
        let mut part = "";
        for line in include_str!("usernames.txt").lines() {
            if line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') {
                part = line;
                continue;
            }
            for w in line.split_whitespace() {
                let is = all.entry(w).or_default();
                match part {
                    "[given]" => is.given = true,
                    "[family]" => is.family = true,
                    "[words]" => is.word = true,
                    _ => is.around = true,
                }
            }
        }
        all
    })
}

fn known(word: &str) -> Is {
    list().get(word).copied().unwrap_or_default()
}

/// Given and family name in any order, or a family name with an initial.
fn full_name(a: &str, b: &str) -> bool {
    let (x, y) = (known(a), known(b));
    let initial = |w: &str| w.chars().count() == 1;
    (x.given && (y.given || y.family))
        || (x.family && y.given)
        || (initial(a) && y.family)
        || (x.family && initial(b))
}

/// Same check without separators: `johnsmith`, `realmike`.
fn in_one(word: &str) -> Option<CommonBecause> {
    let is = known(word);
    if is.given || is.family {
        return Some(CommonBecause::Name);
    }
    if is.word || is.around {
        return Some(CommonBecause::Word);
    }
    word.char_indices().skip(1).find_map(|(at, _)| {
        let (a, b) = word.split_at(at);
        if full_name(a, b) {
            return Some(CommonBecause::Name);
        }
        let (x, y) = (known(a), known(b));
        // A single leading letter is an initial, not a prefix.
        if (x.around && a.len() > 1 && y.given) || (x.given && y.around && b.len() > 1) {
            Some(CommonBecause::Name)
        } else {
            None
        }
    })
}

/// Why a username is common, `None` if it seems rare. The word list is short, so `None` is not a guarantee.
#[must_use]
pub fn common(username: &str) -> Option<CommonBecause> {
    let name = username.trim().trim_start_matches('@');
    // Server part: `mike@server.example`.
    let name = name.split('@').next().unwrap_or(name).to_lowercase();
    if name.chars().filter(|c| c.is_alphanumeric()).count() < SHORT {
        return name
            .chars()
            .any(char::is_alphanumeric)
            .then_some(CommonBecause::Short);
    }
    let digits = name.chars().filter(char::is_ascii_digit).count();
    if digits > YEAR {
        return None;
    }
    let words: Vec<&str> = name
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .collect();
    let mut bare = words.clone();
    // Filler words like "the" and "real" only count if nothing else is left.
    bare.retain(|w| w.chars().count() == 1 || !known(w).around);
    match *(if bare.is_empty() { &words } else { &bare }).as_slice() {
        [one] => in_one(one),
        [a, b] if full_name(a, b) => Some(CommonBecause::Name),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn names_that_many_have_are_known() {
        for name in [
            "michael",
            "Mike1987",
            "john.smith",
            "smith_john",
            "johnsmith",
            "j.smith",
            "jsmith92",
            "the_real_olena",
            "therealolena",
            "olena@guild.example",
            "OLHA_KOVALENKO",
            "@sasha_99",
            "mr.anderson",
        ] {
            assert_eq!(common(name), Some(CommonBecause::Name), "{name}");
        }
        for name in ["admin", "dragon77", "Shadow_", "the_wolf", "official"] {
            assert_eq!(common(name), Some(CommonBecause::Word), "{name}");
        }
        for name in ["mike", "x", "q7z", "a.b_c", "оля"] {
            assert_eq!(common(name), Some(CommonBecause::Short), "{name}");
        }
    }

    #[test]
    fn rare_names_are_left_alone() {
        for name in [
            "sunfish_ada",
            "harbour-lane",
            "olena-prykladenko",
            "mike73920184",
            "blue.tiger.rider",
            "qwyjibor",
            "made_up_olena",
            "",
            "@",
            "___",
        ] {
            assert_eq!(common(name), None, "{name}");
        }
    }

    #[test]
    fn the_list_is_clean() {
        assert!(list().len() > 900);
        for w in list().keys() {
            assert!(w.chars().all(|c| c.is_ascii_lowercase()), "{w}");
        }
    }

    proptest! {
        #[test]
        // `@server.example` without a name is a username with a leading @.
        fn letter_case_and_the_server_change_nothing(name in "[a-zA-Z0-9._-]{1,24}", server in "[a-z]{1,8}\\.example") {
            let it = common(&name);
            prop_assert_eq!(common(&name.to_uppercase()), it);
            prop_assert_eq!(common(&format!("{name}@{server}")), it);
        }

        #[test]
        fn any_text_can_be_asked_about(name in ".{0,60}") {
            let _ = common(&name);
        }
    }
}
