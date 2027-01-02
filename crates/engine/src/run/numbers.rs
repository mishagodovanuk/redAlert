//! Register numbers a lookup can use (ADR 0055).
//!
//! An entity can be known by the numbers of all entries merged into it, and by numbers that sources or the
//! user stated about it: a property with the name of a register holds a number of this register.

use super::{Runner, Source};
use crate::{Case, CaseError};
use osint_model::{AskedWith, Confidence, Entity, EntityId, EntityRow, EntityType, Identity, Maker, Problem};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct KnownNumber {
    pub with: AskedWith,
    /// `false` for the number of the entity or of one merged into it.
    pub stated: bool,
}

/// Numbers a source can use for an entity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SourceNumbers {
    pub source: String,
    pub entity: EntityId,
    /// Empty if the source can only search by name, or not at all.
    pub numbers: Vec<KnownNumber>,
    /// Several numbers of one register are stated, so the user has to pick.
    pub pick: bool,
    /// Lookups it takes without a pick.
    pub lookups: u32,
}

/// One lookup with at most one number.
pub(super) struct Lookup {
    pub input: EntityId,
    pub entity: Entity,
    pub with: Option<AskedWith>,
    pub problem: Option<Problem>,
}

struct Usable {
    input: EntityId,
    entity: Entity,
    with: AskedWith,
    /// The number of the shown entity itself.
    own: bool,
}

#[derive(Default)]
struct Found {
    sure: Vec<Usable>,
    /// By register.
    stated: Vec<Vec<Usable>>,
}

pub(super) fn official(kind: &EntityType, name: &str, number: &str) -> Option<Entity> {
    let (register, number) = number.split_once(':')?;
    Entity::named(kind.clone(), name, Identity::Official { register, number }).ok()
}

fn split(e: &Entity) -> Option<(&str, &str)> {
    e.value()
        .split_once(':')
        .filter(|(r, _)| e.kind().needs_identity() && !r.starts_with('?'))
}

fn known(case: &dyn Case, runner: &dyn Runner, row: &EntityRow) -> Result<Found, CaseError> {
    let registers = runner.registers(&row.kind);
    let mut out = Found::default();
    if registers.is_empty() {
        return Ok(out);
    }
    for (id, entity) in case.parts(row.id)? {
        if !split(&entity).is_some_and(|(r, _)| registers.iter().any(|x| x == r)) {
            continue;
        }
        let with = AskedWith {
            number: entity.value().to_owned(),
            by: Vec::new(),
            by_user: false,
            confidence: Confidence::Confirmed,
        };
        out.sure.push(Usable {
            own: id == row.id,
            input: id,
            entity,
            with,
        });
    }
    // Numbers of people, such as tax numbers, are never followed.
    if row.kind != EntityType::COMPANY {
        return Ok(out);
    }
    let itself =
        Entity::stored(row.kind.clone(), &row.value, &row.display).map_err(|_| CaseError::Damaged)?;
    let claims = case.entity(row.id)?.claims;
    for register in registers {
        let has = |u: &Usable| split(&u.entity).is_some_and(|(r, _)| r == register);
        if out.sure.iter().any(has) {
            continue;
        }
        let mut stated: Vec<Usable> = Vec::new();
        for c in &claims {
            let (Some(property), Some(value)) = (&c.property, &c.value) else {
                continue;
            };
            let number = Identity::Official {
                register: &register,
                number: value,
            };
            if *property != register {
                continue;
            }
            let Ok(number) = Entity::named(row.kind.clone(), &row.display, number) else {
                continue;
            };
            let at = stated.iter().position(|u| u.with.number == number.value());
            let at = at.unwrap_or_else(|| {
                stated.push(Usable {
                    input: row.id,
                    entity: itself.clone(),
                    with: AskedWith {
                        number: number.value().to_owned(),
                        by: Vec::new(),
                        by_user: false,
                        confidence: c.confidence,
                    },
                    own: false,
                });
                stated.len() - 1
            });
            let Some(Usable { with, .. }) = stated.get_mut(at) else {
                continue;
            };
            with.confidence = with.confidence.max(c.confidence);
            match &c.source {
                Some(name) if c.maker != Maker::User => {
                    if !with.by.contains(name) {
                        with.by.push(name.clone());
                    }
                }
                _ => with.by_user = true,
            }
        }
        // A malformed number only matters if there is no other one.
        let fits = |u: &Usable| {
            let number = u.with.number.split_once(':').map_or("", |(_, n)| n);
            runner.fits(&register, number)
        };
        if stated.iter().any(fits) {
            stated.retain(fits);
        } else {
            stated.truncate(1);
        }
        if !stated.is_empty() {
            out.stated.push(stated);
        }
    }
    Ok(out)
}

/// Lookups for an entity: one per number, or a single one without a number. `only` is a number the user
/// picked.
pub(super) fn lookups(
    case: &dyn Case,
    runner: &dyn Runner,
    row: &EntityRow,
    only: Option<&str>,
) -> Result<Vec<Lookup>, CaseError> {
    let Found { sure, stated } = known(case, runner, row)?;
    let lookup = |u: Usable| Lookup {
        input: u.input,
        entity: u.entity,
        with: (!u.own).then_some(u.with),
        problem: None,
    };
    if let Some(only) = only {
        let mut all = sure.into_iter().chain(stated.into_iter().flatten());
        let picked = all.find(|u| u.with.number == only);
        return Ok(vec![lookup(picked.ok_or(CaseError::NotAllowed)?)]);
    }
    let plain = |problem| {
        let entity = Entity::stored(row.kind.clone(), &row.value, &row.display);
        Ok::<_, CaseError>(Lookup {
            input: row.id,
            entity: entity.map_err(|_| CaseError::Damaged)?,
            with: None,
            problem,
        })
    };
    let mut all: Vec<Lookup> = sure.into_iter().map(lookup).collect();
    for mut same in stated {
        match (same.pop(), same.is_empty()) {
            (Some(one), true) => all.push(lookup(one)),
            _ => all.push(plain(Some(Problem::NeedsNumber))?),
        }
    }
    if all.is_empty() {
        all.push(plain(None)?);
    }
    Ok(all)
}

pub(super) fn numbers(
    case: &dyn Case,
    source: &Source,
    row: &EntityRow,
) -> Result<Option<SourceNumbers>, CaseError> {
    if source.runner.registers(&row.kind).is_empty() {
        return Ok(None);
    }
    let Found { sure, stated } = known(case, &*source.runner, row)?;
    let pick = stated.iter().any(|same| same.len() > 1);
    let lookups = (sure.len() + stated.len()).max(1);
    let all = |of: Vec<Usable>, stated| of.into_iter().map(move |u| KnownNumber { with: u.with, stated });
    Ok(Some(SourceNumbers {
        source: source.id.clone(),
        entity: row.id,
        pick,
        lookups: u32::try_from(lookups).unwrap_or(u32::MAX),
        numbers: all(sure, false)
            .chain(all(stated.into_iter().flatten().collect(), true))
            .collect(),
    }))
}
