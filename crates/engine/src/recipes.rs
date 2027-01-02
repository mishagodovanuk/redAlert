//! Recipes: planning, editing and starting.

use crate::{
    CaseError, Engine, LibraryError, RunOptions,
    run::{RecipeRunId, Step},
};
use osint_model::{EntityId, EntityType, Recipe, SourceKind};
use serde::Serialize;
use std::{
    collections::{BTreeSet, HashSet},
    sync::Arc,
};

/// Stored recipe. Default and user recipes are not distinguished.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RecipeRow {
    pub id: String,
    pub revision: i64,
    pub recipe: Recipe,
}

/// Earlier or current revision of a recipe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RecipeVersion {
    pub revision: i64,
    /// Unix ms, `None` if it was not recorded.
    pub saved_at: Option<i64>,
    pub recipe: Recipe,
}

/// Why a source is skipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum LeftOutBecause {
    Missing,
    Off,
    NeedsKey,
    /// Input type not accepted, or a link source.
    DoesNotFit,
    Flawed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LeftOut {
    pub source: String,
    pub name: Option<String>,
    pub because: LeftOutBecause,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct StepSource {
    pub source: String,
    /// Maximum number of requests in this step, without retries.
    pub requests: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct StepPlan {
    pub types: Vec<EntityType>,
    pub most: u32,
    pub sources: Vec<StepSource>,
}

/// Dry run of a recipe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RecipePlan {
    pub name: String,
    /// Stops before the first step without a usable source.
    pub steps: Vec<StepPlan>,
    /// Hosts as `https://host`.
    pub hosts: Vec<String>,
    pub credentials: Vec<String>,
    /// Skipped sources, deduplicated.
    pub left_out: Vec<LeftOut>,
}

impl Engine {
    pub fn add_recipe(&self, recipe: &Recipe) -> Result<RecipeRow, LibraryError> {
        self.checked(recipe)?.add_recipe(recipe)
    }

    /// `base` is the revision that was edited. Fails if it is outdated.
    pub fn update_recipe(&self, id: &str, base: i64, recipe: &Recipe) -> Result<RecipeRow, LibraryError> {
        self.checked(recipe)?.update_recipe(id, base, recipe)
    }

    /// Reads and validates a recipe from YAML without saving it.
    pub fn parse_recipe(&self, text: &str) -> Result<Recipe, LibraryError> {
        let recipe = self.library()?.read_recipe(text)?;
        self.checked(&recipe)?;
        Ok(recipe)
    }

    fn checked(&self, recipe: &Recipe) -> Result<&dyn crate::Library, LibraryError> {
        let flaws = recipe.check();
        if flaws.is_empty() {
            self.library()
        } else {
            Err(LibraryError::Flawed(flaws))
        }
    }

    /// Plans a recipe for these entities, given with their types.
    pub fn plan_recipe(
        &self,
        id: &str,
        entities: &[(EntityId, EntityType)],
    ) -> Result<RecipePlan, LibraryError> {
        let start: Vec<EntityType> = entities.iter().map(|e| e.1.clone()).collect();
        let ids: Vec<EntityId> = entities.iter().map(|e| e.0).collect();
        let recipe = self.library()?.recipe(id)?.recipe;
        // The library file may have been edited by hand.
        let flaws = recipe.check();
        if !flaws.is_empty() {
            return Err(LibraryError::Flawed(flaws));
        }
        if start.is_empty() || start.iter().any(|t| !recipe.input.contains(t)) {
            return Err(LibraryError::NotAllowed);
        }
        let keys: HashSet<String> = self
            .credentials()?
            .into_iter()
            .filter(|(_, there)| *there)
            .map(|(c, _)| c.name)
            .collect();
        let mut plan = RecipePlan {
            name: recipe.name.clone(),
            steps: Vec::new(),
            hosts: Vec::new(),
            credentials: Vec::new(),
            left_out: Vec::new(),
        };
        let (mut hosts, mut credentials) = (BTreeSet::new(), BTreeSet::new());
        for (i, step) in recipe.steps.iter().enumerate() {
            let types = if i == 0 {
                start.to_vec()
            } else {
                step.types.clone()
            };
            let most = if i == 0 {
                u32::try_from(start.len()).unwrap_or(u32::MAX)
            } else {
                step.most
            };
            let mut sources = Vec::new();
            for source in &step.sources {
                let (name, looked) = self.look_at(source, &types, &keys)?;
                let because = match looked {
                    Ok(preview) => {
                        let entities = if i == 0 {
                            preview.fitting.saturating_add(self.more_lookups(source, &ids))
                        } else {
                            most
                        };
                        sources.push(StepSource {
                            source: source.clone(),
                            requests: preview.requests.saturating_mul(entities),
                        });
                        hosts.extend(preview.hosts);
                        credentials.extend(preview.credential);
                        continue;
                    }
                    Err(because) => because,
                };
                if plan.left_out.iter().all(|l| l.source != *source) {
                    plan.left_out.push(LeftOut {
                        source: source.clone(),
                        name,
                        because,
                    });
                }
            }
            if sources.is_empty() {
                break;
            }
            let mut unique = types;
            let mut seen = HashSet::new();
            unique.retain(|t| seen.insert(t.clone()));
            plan.steps.push(StepPlan {
                types: unique,
                most,
                sources,
            });
        }
        plan.hosts = hosts.into_iter().collect();
        plan.credentials = credentials.into_iter().collect();
        Ok(plan)
    }

    /// Lookups beyond one per entity, because an entity has several numbers.
    fn more_lookups(&self, source: &str, entities: &[EntityId]) -> u32 {
        let all = self.source_numbers(&[source.to_owned()], entities);
        let more = all.unwrap_or_default().into_iter().map(|n| n.lookups - 1);
        more.fold(0, u32::saturating_add)
    }

    fn look_at(
        &self,
        source: &str,
        types: &[EntityType],
        keys: &HashSet<String>,
    ) -> Result<(Option<String>, Result<Fits, LeftOutBecause>), LibraryError> {
        let entry = match self.library()?.get(source) {
            Ok(e) => e,
            Err(LibraryError::NotFound) => return Ok((None, Err(LeftOutBecause::Missing))),
            Err(e) => return Err(e),
        };
        let (row, record) = (entry.row, entry.record);
        let fitting = types.iter().filter(|t| row.inputs.contains(t)).count();
        let locked = !row.key_optional && row.credential.as_ref().is_some_and(|c| !keys.contains(c));
        let because = if row.deleted {
            LeftOutBecause::Missing
        } else if !row.enabled {
            LeftOutBecause::Off
        } else if fitting == 0 || row.kind == SourceKind::Link {
            LeftOutBecause::DoesNotFit
        } else if !self.kinds()?.check(&record).is_empty() {
            LeftOutBecause::Flawed
        } else if locked {
            LeftOutBecause::NeedsKey
        } else {
            let preview = self.kinds()?.preview(&record);
            let fits = Fits {
                fitting: u32::try_from(fitting).unwrap_or(u32::MAX),
                requests: preview.requests,
                hosts: preview.hosts,
                credential: preview.credential.filter(|c| keys.contains(c)),
            };
            return Ok((Some(row.name), Ok(fits)));
        };
        Ok((Some(row.name), Err(because)))
    }

    /// Runs the recipe within the limits of its plan. Returns immediately, progress comes through
    /// [`Engine::jobs`].
    pub fn start_recipe(
        &self,
        plan: &RecipePlan,
        entities: Vec<EntityId>,
        options: RunOptions,
    ) -> Result<RecipeRunId, CaseError> {
        let steps: Vec<Step> = plan
            .steps
            .iter()
            .map(|s| Step {
                sources: s.sources.iter().map(|s| s.source.clone()).collect(),
                types: s.types.clone(),
                most: usize::try_from(s.most).unwrap_or(usize::MAX),
            })
            .collect();
        // Held until the recipe is registered, so closing the case can't miss it.
        let current = self.current();
        let open = current.as_ref().ok_or(CaseError::NoneOpen)?;
        let case = (open.number, Arc::clone(&open.case));
        self.runs.start_recipe(case, &plan.name, steps, entities, options)
    }

    /// Cancels a recipe and its lookups. Saved results are kept.
    pub fn cancel_recipe(&self, run: RecipeRunId) -> Result<(), CaseError> {
        self.runs.cancel_recipe(run)
    }
}

struct Fits {
    fitting: u32,
    requests: u32,
    hosts: Vec<String>,
    credential: Option<String>,
}
