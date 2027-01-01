//! Locations of entities for the map.

use crate::{Case, CaseError};
use osint_model::{Confidence, EntityId, EntityRow, EntityType, LinkId, LinkRow, coordinates};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};

const MOST: usize = 20_000;
const COUNTRY: &str = "country";
const PRECISION: &str = "precision";

/// Precision, finest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Precision {
    Exact,
    City,
    Region,
    Country,
}

impl Precision {
    fn read(text: &str) -> Option<Self> {
        match text.trim().to_lowercase().as_str() {
            "exact" => Some(Self::Exact),
            "city" => Some(Self::City),
            "region" => Some(Self::Region),
            COUNTRY => Some(Self::Country),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Point {
    pub latitude: f64,
    pub longitude: f64,
}

/// An entity can have several places if its sources disagree.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Place {
    pub entity: EntityId,
    /// Entity with the coordinates. `None` if only the country is known.
    pub location: Option<EntityId>,
    /// `None` if only the country is known.
    pub point: Option<Point>,
    pub country: Option<String>,
    pub precision: Option<Precision>,
    pub links: Vec<LinkId>,
    pub weakest: Confidence,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Places {
    pub items: Vec<Place>,
    pub more: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stated {
    pub entity: EntityId,
    pub property: String,
    pub value: String,
    pub confidence: Confidence,
    pub by_user: bool,
}

/// Resolves the places of all entities.
///
/// Priority: own or linked location, location of the address, country named by a source.
pub fn places(case: &dyn Case) -> Result<Places, CaseError> {
    let entities = case.entities(None, u32::MAX)?;
    let links = case.links(None, u32::MAX)?;
    let stated = case.stated(&[COUNTRY, PRECISION])?;
    let mut items = find(&entities, &links, &stated);
    let more = u32::try_from(items.len().saturating_sub(MOST)).unwrap_or(u32::MAX);
    items.truncate(MOST);
    Ok(Places { items, more })
}

#[derive(Clone)]
struct Route {
    links: Vec<LinkId>,
    weakest: Confidence,
}

/// Values by entity and property. An entry of the user overrides all sources.
struct Said<'a>(HashMap<(EntityId, &'a str), Vec<&'a Stated>>);

impl<'a> Said<'a> {
    fn new(stated: &'a [Stated]) -> Self {
        let mut all: HashMap<_, Vec<&Stated>> = HashMap::new();
        for s in stated {
            let known = all.entry((s.entity, s.property.as_str())).or_default();
            if s.by_user {
                known.clear();
            }
            // Already overridden by the user.
            if s.by_user || known.first().is_none_or(|k| !k.by_user) {
                known.push(s);
            }
        }
        Self(all)
    }

    fn about(&self, entity: EntityId, property: &'a str) -> impl Iterator<Item = &'a Stated> + '_ {
        self.0.get(&(entity, property)).into_iter().flatten().copied()
    }

    /// On disagreement, use the least precise one.
    fn precision(&self, entity: EntityId) -> Option<Precision> {
        self.about(entity, PRECISION)
            .filter_map(|s| Precision::read(&s.value))
            .max()
    }

    fn countries(&self, entity: EntityId) -> BTreeMap<String, Confidence> {
        let mut all = BTreeMap::new();
        for s in self.about(entity, COUNTRY) {
            let code = s.value.trim().to_ascii_uppercase();
            if code.len() == 2 && code.bytes().all(|b| b.is_ascii_uppercase()) {
                let sure = all.entry(code).or_insert(s.confidence);
                *sure = (*sure).max(s.confidence);
            }
        }
        all
    }
}

fn find(entities: &[EntityRow], links: &[LinkRow], stated: &[Stated]) -> Vec<Place> {
    let said = Said::new(stated);
    let points: HashMap<EntityId, Point> = entities
        .iter()
        .filter(|e| e.kind == EntityType::LOCATION)
        .filter_map(|e| {
            let (latitude, longitude) = coordinates(&e.value)?;
            Some((e.id, Point { latitude, longitude }))
        })
        .collect();
    let addresses: HashSet<EntityId> = entities
        .iter()
        .filter(|e| e.kind == EntityType::ADDRESS)
        .map(|e| e.id)
        .collect();
    let mut near: HashMap<EntityId, BTreeMap<EntityId, Route>> = HashMap::new();
    for l in links.iter().filter(|l| l.from != l.to) {
        for (a, b) in [(l.from, l.to), (l.to, l.from)] {
            if points.contains_key(&b) || addresses.contains(&b) {
                let route = near.entry(a).or_default().entry(b).or_insert(Route {
                    links: Vec::new(),
                    weakest: l.support.confidence,
                });
                route.links.push(l.id);
                route.weakest = route.weakest.max(l.support.confidence);
            }
        }
    }
    let direct = |e: EntityId| {
        near.get(&e)
            .into_iter()
            .flatten()
            .filter(|(to, _)| points.contains_key(to))
    };
    let mut out = Vec::new();
    for e in entities {
        let mut there: BTreeMap<EntityId, Route> = BTreeMap::new();
        if points.contains_key(&e.id) {
            let itself = Route {
                links: Vec::new(),
                weakest: e.support.confidence,
            };
            there.insert(e.id, itself);
        } else {
            there.extend(direct(e.id).map(|(to, r)| (*to, r.clone())));
        }
        if there.is_empty() {
            for (address, first) in near.get(&e.id).into_iter().flatten() {
                for (to, second) in direct(*address) {
                    let route = Route {
                        links: [first.links.as_slice(), &second.links].concat(),
                        weakest: first.weakest.min(second.weakest),
                    };
                    if there.get(to).is_none_or(|known| known.weakest < route.weakest) {
                        there.insert(*to, route);
                    }
                }
            }
        }
        // IP geolocation is an estimate, so never show it as an exact spot.
        let vague = [EntityType::IP, EntityType::NETBLOCK, EntityType::ASN].contains(&e.kind);
        for (location, route) in &there {
            let precision = said.precision(*location);
            out.push(Place {
                entity: e.id,
                location: Some(*location),
                point: points.get(location).copied(),
                country: said.countries(*location).into_keys().next(),
                precision: if vague {
                    Some(precision.map_or(Precision::City, |p| p.max(Precision::City)))
                } else {
                    precision
                },
                links: route.links.clone(),
                weakest: route.weakest,
            });
        }
        if there.is_empty() {
            for (code, weakest) in said.countries(e.id) {
                out.push(Place {
                    entity: e.id,
                    location: None,
                    point: None,
                    country: Some(code),
                    precision: Some(Precision::Country),
                    links: Vec::new(),
                    weakest,
                });
            }
        }
    }
    out
}
