//! Recipes: saved chains of lookups.

use crate::{EntityType, Flaw, FlawKind, LocalText};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Results get irrelevant beyond a few hops.
pub const MOST_STEPS: usize = 4;
pub const MOST_SOURCES: usize = 20;
pub const MOST_ENTITIES: u32 = 50;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub name: String,
    #[serde(default)]
    pub description: LocalText,
    pub input: Vec<EntityType>,
    pub steps: Vec<RecipeStep>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct RecipeStep {
    pub sources: Vec<String>,
    /// Entity types to follow from the previous step. Ignored in the first step.
    #[serde(default)]
    pub types: Vec<EntityType>,
    /// Across all types.
    #[serde(default = "ten")]
    pub most: u32,
}

const fn ten() -> u32 {
    10
}

impl Recipe {
    /// Validates the recipe. Doesn't check that its sources exist, since those come and go.
    #[must_use]
    pub fn check(&self) -> Vec<Flaw> {
        let mut flaws = Vec::new();
        let mut wrong = |is: bool, field: String, flaw| {
            if is {
                flaws.push(Flaw::new(field, flaw));
            }
        };
        wrong(self.name.trim().is_empty(), "name".to_owned(), FlawKind::Missing);
        wrong(self.input.is_empty(), "input".to_owned(), FlawKind::Missing);
        wrong(self.steps.is_empty(), "steps".to_owned(), FlawKind::Missing);
        wrong(
            self.steps.len() > MOST_STEPS,
            "steps".to_owned(),
            FlawKind::OutOfRange,
        );
        for (i, s) in self.steps.iter().enumerate() {
            let field = |name: &str| format!("steps[{i}].{name}");
            let once = s.sources.iter().collect::<HashSet<_>>().len() == s.sources.len();
            let blank = s.sources.iter().any(|id| id.trim().is_empty());
            wrong(s.sources.is_empty() || blank, field("sources"), FlawKind::Missing);
            wrong(!once, field("sources"), FlawKind::Duplicate);
            wrong(
                s.sources.len() > MOST_SOURCES,
                field("sources"),
                FlawKind::OutOfRange,
            );
            if i > 0 {
                wrong(s.types.is_empty(), field("types"), FlawKind::Missing);
                let fits = (1..=MOST_ENTITIES).contains(&s.most);
                wrong(!fits, field("most"), FlawKind::OutOfRange);
            }
        }
        flaws
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(sources: &[&str], types: &[EntityType], most: u32) -> RecipeStep {
        RecipeStep {
            sources: sources.iter().map(|&s| s.to_owned()).collect(),
            types: types.to_vec(),
            most,
        }
    }

    #[test]
    fn a_recipe_has_a_start_and_an_end() {
        let good = Recipe {
            name: "A".to_owned(),
            input: vec![EntityType::DOMAIN],
            steps: vec![step(&["a"], &[], 0), step(&["a", "b"], &[EntityType::IP], 50)],
            ..Recipe::default()
        };
        assert_eq!(good.check(), []);
        let fields = |r: &Recipe| -> Vec<_> { r.check().into_iter().map(|f| (f.field, f.flaw)).collect() };
        assert_eq!(fields(&Recipe::default()).len(), 3);

        let mut bad = good.clone();
        bad.steps[0].sources = vec!["a".to_owned(), "a".to_owned()];
        bad.steps[1] = step(&[], &[], 51);
        assert_eq!(
            fields(&bad),
            [
                ("steps[0].sources".to_owned(), FlawKind::Duplicate),
                ("steps[1].sources".to_owned(), FlawKind::Missing),
                ("steps[1].types".to_owned(), FlawKind::Missing),
                ("steps[1].most".to_owned(), FlawKind::OutOfRange),
            ]
        );
        bad.steps = vec![good.steps[1].clone(); MOST_STEPS + 1];
        assert_eq!(fields(&bad), [("steps".to_owned(), FlawKind::OutOfRange)]);
    }
}
