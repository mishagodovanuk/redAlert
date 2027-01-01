//! Insight rules.

use crate::{EntityType, Flaw, FlawKind, LocalText};
use serde::{Deserialize, Serialize};

/// Upper limit for the distance of two dates.
pub const MOST_DAYS: u32 = 3660;
pub const MOST_THINGS: u32 = 10_000;

/// Pattern to look for. A match is a hint, not a proof.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// Used as the headline of a match.
    pub name: LocalText,
    #[serde(default)]
    pub description: LocalText,
    pub types: Vec<EntityType>,
    /// Shared neighbour. Without it, entities are checked one by one.
    #[serde(default)]
    pub common: Option<Common>,
    /// Minimum number of entities. Domains below the same registered name count once.
    #[serde(default = "one")]
    pub at_least: u32,
    #[serde(default)]
    pub dates: Option<Dates>,
}

/// Neighbour shared by all entities of a match.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct Common {
    pub types: Vec<EntityType>,
    /// Relations in either direction, any if empty.
    #[serde(default)]
    pub relations: Vec<String>,
    /// Allow shared infrastructure as the neighbour.
    #[serde(default)]
    pub used_by_many: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct Dates {
    pub first: When,
    /// Date to compare with. If unset, the first dates of all entities are compared with each other.
    #[serde(default)]
    pub second: Option<When>,
    pub days: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum When {
    /// Start of the link to the shared neighbour.
    Link,
    Thing(String),
    Common(String),
}

const fn one() -> u32 {
    1
}

impl Rule {
    #[must_use]
    pub fn check(&self) -> Vec<Flaw> {
        let mut flaws = Vec::new();
        let mut wrong = |is: bool, field: &str, flaw| {
            if is {
                flaws.push(Flaw::new(field, flaw));
            }
        };
        let blank = |s: &String| s.trim().is_empty();
        wrong(self.name.any().is_empty(), "name", FlawKind::Missing);
        wrong(self.types.is_empty(), "types", FlawKind::Missing);
        if let Some(c) = &self.common {
            wrong(c.types.is_empty(), "common.types", FlawKind::Missing);
            wrong(
                c.relations.iter().any(blank),
                "common.relations",
                FlawKind::Missing,
            );
        }
        // A single linked entity is not a pattern, nor is a date compared with itself.
        let compares = self.dates.as_ref().is_some_and(|d| d.second.is_some());
        let least = if compares { 1 } else { 2 };
        wrong(
            self.common.is_some() && !(least..=MOST_THINGS).contains(&self.at_least),
            "at_least",
            FlawKind::OutOfRange,
        );
        match &self.dates {
            None => wrong(self.common.is_none(), "dates", FlawKind::Missing),
            Some(d) => {
                wrong(d.days > MOST_DAYS, "dates.days", FlawKind::OutOfRange);
                wrong(
                    self.common.is_none() && d.second.is_none(),
                    "dates.second",
                    FlawKind::Missing,
                );
                wrong(
                    d.second.as_ref() == Some(&d.first),
                    "dates.second",
                    FlawKind::Duplicate,
                );
                for (field, when) in [
                    ("dates.first", Some(&d.first)),
                    ("dates.second", d.second.as_ref()),
                ] {
                    let missing = match when {
                        // Requires a shared neighbour.
                        Some(When::Link) => self.common.is_none(),
                        Some(When::Common(p)) => self.common.is_none() || blank(p),
                        Some(When::Thing(p)) => blank(p),
                        None => false,
                    };
                    wrong(missing, field, FlawKind::Missing);
                }
                // The neighbour's date is the same for all entities.
                wrong(
                    d.second.is_none() && matches!(d.first, When::Common(_)),
                    "dates.first",
                    FlawKind::OutOfRange,
                );
            }
        }
        flaws
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(r: &Rule) -> Vec<(String, FlawKind)> {
        r.check().into_iter().map(|f| (f.field, f.flaw)).collect()
    }
    fn thing(p: &str) -> When {
        When::Thing(p.to_owned())
    }

    #[test]
    fn a_rule_asks_for_something_that_can_be_a_pattern() {
        let together = Rule {
            name: LocalText::One("A".to_owned()),
            types: vec![EntityType::DOMAIN],
            common: Some(Common {
                types: vec![EntityType::IP],
                ..Common::default()
            }),
            at_least: 2,
            ..Rule::default()
        };
        assert_eq!(fields(&together), []);
        let near = |first, second| Rule {
            at_least: 1,
            dates: Some(Dates {
                first,
                second,
                days: 0,
            }),
            ..together.clone()
        };
        let alone = |first, second| Rule {
            common: None,
            ..near(first, second)
        };
        assert_eq!(fields(&near(thing("a"), Some(When::Link))), []);
        assert_eq!(fields(&alone(thing("a"), Some(thing("b")))), []);

        let is = |r: &Rule, expected: &[(&str, FlawKind)]| {
            let expected: Vec<_> = expected.iter().map(|(f, k)| ((*f).to_owned(), *k)).collect();
            assert_eq!(fields(r), expected);
        };
        use FlawKind::{Duplicate, Missing, OutOfRange};
        is(
            &Rule::default(),
            &[("name", Missing), ("types", Missing), ("dates", Missing)],
        );
        is(
            &Rule {
                at_least: 1,
                ..together.clone()
            },
            &[("at_least", OutOfRange)],
        );
        is(&near(thing("a"), None), &[("at_least", OutOfRange)]);
        is(&alone(thing("a"), None), &[("dates.second", Missing)]);
        is(
            &alone(When::Link, Some(thing(" "))),
            &[("dates.first", Missing), ("dates.second", Missing)],
        );
        is(
            &near(thing("a"), Some(thing("a"))),
            &[("dates.second", Duplicate)],
        );
        let named = |code: &str, name: &str| Rule {
            name: LocalText::PerLanguage([(code.to_owned(), name.to_owned())].into()),
            ..together.clone()
        };
        is(&named("uk", "Правило"), &[]);
        is(&named("en", " "), &[("name", Missing)]);
        let mut bad = near(When::Common("a".to_owned()), None);
        bad.at_least = 2;
        is(&bad, &[("dates.first", OutOfRange)]);
        if let Some(d) = &mut bad.dates {
            d.second = Some(When::Link);
            d.days = MOST_DAYS + 1;
        }
        is(&bad, &[("dates.days", OutOfRange)]);
    }
}
