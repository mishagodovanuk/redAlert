//! Import of graph files from other tools. The files carry no evidence, so everything is saved as `Possible`
//! and marked as imported.

use crate::{CaseError, Engine, Entry, Open, Saved, files, table};
use osint_model::{
    Confidence, Entity, EntityType, Finding, Found, GraphId, Identity, Property, detect, tidy, with_derived,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    net::Ipv4Addr,
    sync::{Arc, PoisonError, atomic::Ordering},
};

/// The whole file is one undoable step.
pub const MOST_GRAPH_ITEMS: usize = 20_000;
pub const MOST_GRAPH_LINKS: usize = 60_000;
/// Relations are drawn on the link, so longer ones are cut.
const LONGEST_RELATION: usize = 200;
/// Rejected values listed in the preview.
const LISTED: usize = 100;
/// Source id prefix of an imported file, followed by its hash.
pub const GRAPH_SOURCE: &str = "graph:";

/// Property of a node or link.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphText {
    /// Internal name, e.g. `fqdn`.
    pub name: String,
    /// Display name, e.g. `Domain Name`.
    pub label: String,
    pub value: String,
    pub hidden: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GraphItem {
    /// Graph index within the file.
    pub graph: u32,
    /// E.g. `maltego.Domain`.
    pub kind: String,
    pub main: Option<String>,
    pub properties: Vec<GraphText>,
    pub note: Option<String>,
    pub at: Option<(f64, f64)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphEdge {
    pub from: u32,
    pub to: u32,
    pub properties: Vec<GraphText>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum GraphTrouble {
    NoGraph,
    /// A graph, but without entity types.
    NotMaltego,
    /// The newer `.mtgl` format. Proprietary.
    Index,
    Protected,
    Stopped,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GraphRead {
    pub graphs: u32,
    pub items: Vec<GraphItem>,
    pub links: Vec<GraphEdge>,
    pub loose: u32,
    pub partly: bool,
    pub trouble: Option<GraphTrouble>,
}

/// Value that doesn't fit its type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Misfit {
    pub value: String,
    pub said: String,
    pub becomes: EntityType,
}

/// Import preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct GraphFacts {
    /// Handle for adding the graph later.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub file: u64,
    pub name: String,
    pub graphs: u32,
    pub entities: BTreeMap<EntityType, u32>,
    pub links: u32,
    pub notes: u32,
    pub misfits: u32,
    pub misfit_rows: Vec<Misfit>,
    /// Nodes without a value. Skipped.
    pub empty: u32,
    /// Skipped links: dangling or self-referencing.
    pub lost_links: u32,
    pub arranged: bool,
    pub partly: bool,
    pub trouble: Option<GraphTrouble>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Arranged {
    pub name: String,
    pub places: Vec<(Entity, f64, f64)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphKept {
    pub file: Entity,
    pub name: String,
    pub about: Vec<Finding>,
    pub evidence: Vec<u8>,
    pub entries: Vec<Entry>,
    pub graphs: Vec<Arranged>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct GraphSaved {
    pub saved: Saved,
    pub graphs: Vec<GraphId>,
}

/// Last parsed file, kept until the user decides.
pub(crate) struct HeldGraph {
    file: u64,
    case: u64,
    name: String,
    size: u32,
    sha256: String,
    made: Made,
}

// ---- Types and values

/// `maltego.IPv4Address` to `IPv4Address`.
fn last_word(kind: &str) -> &str {
    kind.trim().rsplit('.').next().unwrap_or_default()
}

/// Custom type for unknown ones: `BuiltWithTechnology` to `built_with_technology`.
fn own_type(kind: &str) -> Option<EntityType> {
    let mut out = String::new();
    let mut small = false;
    for c in last_word(kind).chars().take(80) {
        if c.is_ascii_alphanumeric() {
            if c.is_ascii_uppercase() && small {
                out.push('_');
            }
            small = !c.is_ascii_uppercase();
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            small = false;
            out.push('_');
        }
    }
    // Nothing left for non-Latin names.
    named_type(out.trim_matches('_')).or_else(|| named_type("item"))
}

fn named_type(word: &str) -> Option<EntityType> {
    let short: String = word.chars().take(40).collect();
    EntityType::try_from(short).ok()
}

/// Properties that hold the value, by type and priority.
fn value_names(kind: &str) -> &'static [&'static str] {
    match last_word(kind).to_ascii_lowercase().as_str() {
        "domain" | "website" | "dnsname" | "mxrecord" | "nsrecord" => &["fqdn"],
        "ipv4address" => &["ipv4-address"],
        "ipv6address" => &["ipv6-address"],
        "url" => &["url"],
        "hash" => &["properties.hash"],
        "emailaddress" => &["email"],
        "netblock" => &["ipv4-range"],
        "as" => &["as.number"],
        "company" | "organization" => &["title"],
        "person" => &["person.fullname"],
        "phrase" => &["text"],
        "phonenumber" => &["phonenumber"],
        "alias" => &["alias"],
        "location" => &["location.name"],
        _ => &[],
    }
}

/// Value of a node and the property it came from.
fn value(item: &GraphItem) -> Option<(&str, &str)> {
    let full = |p: &&GraphText| !tidy(&p.value).is_empty();
    let named = |name: &str| item.properties.iter().filter(full).find(|p| p.name == name);
    value_names(&item.kind)
        .iter()
        .copied()
        .chain(item.main.as_deref())
        .find_map(named)
        .or_else(|| {
            let mut all = item.properties.iter().filter(full);
            all.clone()
                .find(|p| p.name.starts_with("properties."))
                .or_else(|| all.clone().find(|p| !p.hidden))
                .or_else(|| all.next())
        })
        .map(|p| (p.value.as_str(), p.name.as_str()))
}

/// `192.0.2.0-192.0.2.255` as CIDR, if it is exactly one block.
fn block(range: &str) -> Option<String> {
    let (from, to) = range.split_once('-')?;
    let from = u32::from(from.trim().parse::<Ipv4Addr>().ok()?);
    let to = u32::from(to.trim().parse::<Ipv4Addr>().ok()?);
    let size = u64::from(to.checked_sub(from)?) + 1;
    let whole = size.is_power_of_two() && u64::from(from) % size == 0;
    whole.then(|| format!("{}/{}", Ipv4Addr::from(from), 32 - size.trailing_zeros()))
}

/// Profile URL. Identifies an account better than its name.
fn page(item: &GraphItem) -> Option<Entity> {
    if !item.kind.to_ascii_lowercase().contains("affiliation") {
        return None;
    }
    let mut pages = item
        .properties
        .iter()
        .filter(|p| p.name.contains("profile") && p.name.contains("url"));
    pages.find_map(|p| {
        Entity::new(EntityType::URL, &p.value).ok()?;
        Entity::new(EntityType::ACCOUNT, &p.value).ok()
    })
}

/// Scope for people and companies, unique per file.
struct Names {
    scope: String,
    seen: HashMap<(EntityType, String), u32>,
}

impl Names {
    /// The author kept two nodes with the same name apart, so we do too.
    fn entity(&mut self, kind: EntityType, name: &str) -> Option<Entity> {
        let n = self
            .seen
            .entry((kind.clone(), osint_model::fold(name)))
            .and_modify(|n| *n += 1)
            .or_insert(1);
        let scope = if *n == 1 {
            self.scope.clone()
        } else {
            format!("{}-{n}", self.scope)
        };
        Entity::named(kind, name, Identity::Within(&scope)).ok()
    }

    /// Entity for a value, and whether the type had to be changed.
    fn read(&mut self, item: &GraphItem, value: &str) -> Option<(Entity, bool)> {
        if let Some(account) = page(item) {
            return Some((account, false));
        }
        let Some(kind) = table::type_named(&item.kind) else {
            return Entity::new(own_type(&item.kind)?, value).ok().map(|e| (e, false));
        };
        if kind.needs_identity() {
            return self.entity(kind, value).map(|e| (e, false));
        }
        let range = (kind == EntityType::NETBLOCK).then(|| block(value)).flatten();
        if let Ok(e) = Entity::new(kind.clone(), range.as_deref().unwrap_or(value)) {
            return Some((e, false));
        }
        // E.g. an address in a name field.
        if table::telling(value)
            && let Some(e) = detect(value).into_iter().find_map(|t| Entity::new(t, value).ok())
        {
            return Some((e, true));
        }
        let plain = named_type(&format!("{kind}_text"))?;
        Entity::new(plain, value).ok().map(|e| (e, true))
    }
}

fn relation(link: &GraphEdge) -> String {
    [
        "maltego.link.manual.type",
        "maltego.link.label",
        "maltego.link.transform.display-name",
    ]
    .iter()
    .find_map(|name| {
        let p = link.properties.iter().find(|p| p.name == *name)?;
        Some(tidy(&p.value).chars().take(LONGEST_RELATION).collect::<String>()).filter(|s| !s.is_empty())
    })
    .unwrap_or_else(|| table::RELATED.to_owned())
}

#[derive(Default)]
struct Made {
    entries: Vec<Entry>,
    places: Vec<Vec<(Entity, f64, f64)>>,
    misfits: Vec<Misfit>,
    empty: u32,
    lost_links: u32,
}

fn make(read: &GraphRead, sha256: &str) -> Made {
    let mut names = Names {
        scope: format!("graph-{}", sha256.get(..16).unwrap_or(sha256)),
        seen: HashMap::new(),
    };
    let said = |found| Finding::new(found, Confidence::Possible);
    let entry = |findings, note| Entry {
        findings,
        tags: Vec::new(),
        note,
        common_tag: None,
    };
    let mut out = Made::default();
    let mut placed = HashSet::new();
    let entities: Vec<Option<Entity>> = read
        .items
        .iter()
        .map(|item| {
            let found = value(item)
                .filter(|_| !item.kind.trim().is_empty())
                .and_then(|(v, name)| Some((v, name, names.read(item, v)?)));
            let Some((v, main, (entity, changed))) = found else {
                out.empty += 1;
                return None;
            };
            if changed {
                out.misfits.push(Misfit {
                    value: v.chars().take(80).collect(),
                    said: last_word(&item.kind).to_owned(),
                    becomes: entity.kind().clone(),
                });
            }
            let mut findings = vec![said(Found::Entity(entity.clone()))];
            // Skip the value itself, unless the entity is identified by something else (a page).
            let known = |p: &GraphText| p.name == main && !entity.value().contains("://");
            for p in item.properties.iter().filter(|p| !p.hidden && !known(p)) {
                let label = if tidy(&p.label).is_empty() {
                    &p.name
                } else {
                    &p.label
                };
                findings.extend(
                    Property::new(label, &p.value)
                        .filter(|p| p.value != entity.value())
                        .map(|p| said(Found::Property(entity.clone(), p))),
                );
            }
            if let Some((x, y)) = item.at
                && x.is_finite()
                && y.is_finite()
                && placed.insert((item.graph, entity.clone()))
            {
                let graph = usize::try_from(item.graph).unwrap_or(usize::MAX);
                if graph < MOST_GRAPH_ITEMS {
                    if out.places.len() <= graph {
                        out.places.resize_with(graph + 1, Vec::new);
                    }
                    out.places[graph].push((entity.clone(), x, y));
                }
            }
            let note = item.note.as_deref().map(str::trim).filter(|n| !n.is_empty());
            out.entries
                .push(entry(with_derived(findings), note.map(ToOwned::to_owned)));
            Some(entity)
        })
        .collect();
    out.lost_links = read.loose;
    for link in &read.links {
        let end = |i: u32| entities.get(usize::try_from(i).ok()?)?.clone();
        let (Some(from), Some(to)) = (end(link.from), end(link.to)) else {
            out.lost_links += 1;
            continue;
        };
        if from == to {
            out.lost_links += 1;
            continue;
        }
        let relation = relation(link);
        // Links have no properties here, so keep it with the source entity.
        let text = link
            .properties
            .iter()
            .find(|p| p.name == "maltego.link.manual.description");
        let words = [text.map(|p| p.value.trim()), link.note.as_deref().map(str::trim)];
        let words: Vec<&str> = words.into_iter().flatten().filter(|s| !s.is_empty()).collect();
        let note = (!words.is_empty()).then(|| {
            let (from, to) = (from.display(), to.display());
            format!("{from} → {to} ({relation}):\n{}", words.join("\n"))
        });
        if let Some(note) = note {
            out.entries
                .push(entry(vec![said(Found::Entity(from.clone()))], Some(note)));
        }
        let link = Found::Link {
            from,
            to,
            relation,
            share: None,
        };
        out.entries.push(entry(vec![said(link)], None));
    }
    out
}

/// Scales a layout to our spacing and centres it.
fn spread(places: &mut [(Entity, f64, f64)], gap: f64) {
    // Median nearest-neighbour distance of a sample.
    let step = (places.len() / 200).max(1);
    let mut nearest: Vec<f64> = places
        .iter()
        .step_by(step)
        .filter_map(|(_, x, y)| {
            let far = places.iter().map(|(_, a, b)| (a - x).hypot(b - y));
            far.filter(|d| *d > 0.0).min_by(f64::total_cmp)
        })
        .collect();
    nearest.sort_by(f64::total_cmp);
    let usual = nearest.get(nearest.len() / 2).copied().unwrap_or(gap);
    let scale = (gap / usual).clamp(1e-3, 1e3);
    let middle = |of: fn(&(Entity, f64, f64)) -> f64| {
        let (low, high) = places
            .iter()
            .map(of)
            .fold((f64::MAX, f64::MIN), |(l, h), n| (l.min(n), h.max(n)));
        f64::midpoint(low, high)
    };
    let (mx, my) = (middle(|p| p.1), middle(|p| p.2));
    for (_, x, y) in places {
        (*x, *y) = ((*x - mx) * scale, (*y - my) * scale);
    }
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn facts(file: u64, name: &str, read: &GraphRead, made: &Made) -> GraphFacts {
    let findings = made.entries.iter().flat_map(|e| &e.findings);
    let (entities, links) = table::totals(findings);
    GraphFacts {
        file,
        name: name.to_owned(),
        graphs: read.graphs,
        entities,
        links,
        notes: count(made.entries.iter().filter(|e| e.note.is_some()).count()),
        misfits: count(made.misfits.len()),
        misfit_rows: made.misfits.iter().take(LISTED).cloned().collect(),
        empty: made.empty,
        lost_links: made.lost_links,
        arranged: made.places.iter().any(|p| p.len() > 1),
        partly: read.partly,
        trouble: read
            .trouble
            .or_else(|| made.entries.is_empty().then_some(GraphTrouble::NoGraph)),
    }
}

fn keep(h: &HeldGraph, gap: Option<f64>) -> Result<GraphKept, CaseError> {
    let file = Entity::file(&h.sha256, &h.name)?;
    let sure = |found| Finding::new(found, Confidence::Confirmed);
    let mut about = vec![sure(Found::Entity(file.clone()))];
    for (name, value) in [("file_name", h.name.clone()), ("file_size", h.size.to_string())] {
        about.extend(Property::new(name, &value).map(|p| sure(Found::Property(file.clone(), p))));
    }
    let evidence = serde_json::to_vec_pretty(&serde_json::json!({
        "name": h.name,
        "size": h.size,
        "sha256": h.sha256,
    }));
    let stem = h.name.rsplit_once('.').map_or(h.name.as_str(), |(s, _)| s);
    let stem = if tidy(stem).is_empty() { &h.name } else { stem };
    let mut graphs = Vec::new();
    if let Some(gap) = gap {
        for places in h.made.places.iter().filter(|p| p.len() > 1) {
            let mut places = places.clone();
            spread(&mut places, gap);
            let name = match graphs.len() {
                0 => stem.to_owned(),
                n => format!("{stem} {}", n + 1),
            };
            graphs.push(Arranged { name, places });
        }
    }
    Ok(GraphKept {
        file,
        name: h.name.clone(),
        about,
        evidence: evidence.map_err(|e| CaseError::Storage(Box::new(e)))?,
        entries: h.made.entries.clone(),
        graphs,
    })
}

impl Engine {
    /// Parses a Base64 graph file for preview. Nothing is saved.
    pub async fn read_graph(&self, name: &str, data: String) -> Result<GraphFacts, CaseError> {
        let case = self.writable()?;
        let reader = self.reader.as_ref().map(Arc::clone);
        let reader = reader.ok_or(CaseError::NotAllowed)?;
        let (bytes, size) = files::content(data)?;
        let (sha256, read) = reader.read_graph(bytes).await;
        let name = files::named_or(name, &sha256);
        let made = make(&read, &sha256);
        let file = self.counter.fetch_add(1, Ordering::Relaxed);
        let facts = facts(file, &name, &read, &made);
        *self.held_graph.lock().unwrap_or_else(PoisonError::into_inner) = Some(HeldGraph {
            file,
            case,
            name,
            size,
            sha256,
            made,
        });
        Ok(facts)
    }

    /// Imports the last parsed file as one undoable step. With `gap`, each graph of the file becomes a graph
    /// with the same layout, scaled to that spacing.
    pub fn add_graph_file(&self, file: u64, gap: Option<f64>) -> Result<GraphSaved, CaseError> {
        let (number, case) = {
            let current = self.current();
            let Open { number, case, .. } = current.as_ref().ok_or(CaseError::NoneOpen)?;
            (*number, Arc::clone(case))
        };
        let mut held = self.held_graph.lock().unwrap_or_else(PoisonError::into_inner);
        let h = held
            .as_ref()
            .filter(|h| h.file == file && h.case == number)
            .ok_or(CaseError::NotFound)?;
        if h.made.entries.is_empty() || gap.is_some_and(|g| !(1.0..=10_000.0).contains(&g)) {
            return Err(CaseError::NotAllowed);
        }
        let saved = case.add_graph_file(&keep(h, gap)?)?;
        *held = None;
        Ok(saved)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed test should stop")]
    use super::*;

    fn text(name: &str, value: &str) -> GraphText {
        GraphText {
            name: name.to_owned(),
            label: String::new(),
            value: value.to_owned(),
            hidden: false,
        }
    }

    fn item(kind: &str, properties: Vec<GraphText>) -> GraphItem {
        GraphItem {
            kind: kind.to_owned(),
            properties,
            ..GraphItem::default()
        }
    }

    #[test]
    fn a_type_that_is_not_ours_keeps_a_readable_name() {
        for (kind, becomes) in [
            ("maltego.Phrase", "phrase"),
            ("example.BuiltWithTechnology", "built_with_technology"),
            ("maltego.X509Certificate", "x509_certificate"),
            ("example.two words!", "two_words"),
            ("example.Фраза", "item"),
            ("example.7up", "item"),
            ("", "item"),
        ] {
            assert_eq!(own_type(kind).unwrap().as_str(), becomes, "{kind}");
        }
        let long = own_type(&"Ab".repeat(100)).unwrap();
        assert!(long.as_str().len() <= 40);
    }

    #[test]
    fn a_range_is_a_block_only_if_it_is_exactly_one() {
        for (range, is) in [
            ("192.0.2.0-192.0.2.255", Some("192.0.2.0/24")),
            ("192.0.2.4 - 192.0.2.7", Some("192.0.2.4/30")),
            ("192.0.2.1-192.0.2.1", Some("192.0.2.1/32")),
            ("0.0.0.0-255.255.255.255", Some("0.0.0.0/0")),
            ("192.0.2.1-192.0.2.4", None),
            ("192.0.2.4-192.0.2.1", None),
            ("192.0.2.0", None),
        ] {
            assert_eq!(block(range).as_deref(), is, "{range}");
        }
    }

    #[test]
    fn the_value_is_found_however_the_file_names_it() {
        let mut one = item("maltego.Domain", vec![text("whois", "a"), text("fqdn", "b")]);
        assert_eq!(value(&one), Some(("b", "fqdn")));
        one.kind = "example.Thing".to_owned();
        assert_eq!(
            value(&one),
            Some(("a", "whois")),
            "the first one, if nothing else is known"
        );
        one.main = Some("fqdn".to_owned());
        assert_eq!(value(&one), Some(("b", "fqdn")));
        one.main = None;
        one.properties.push(text("properties.thing", "c"));
        assert_eq!(
            value(&one),
            Some(("c", "properties.thing")),
            "as older files have it"
        );
        assert_eq!(value(&item("maltego.Domain", vec![text("fqdn", " ")])), None);
    }

    #[test]
    fn a_name_in_two_files_is_not_one_person() {
        let read = GraphRead {
            items: vec![
                item("maltego.Person", vec![text("person.fullname", "Ada Example")]),
                item("maltego.Person", vec![text("person.fullname", "ada  example")]),
            ],
            ..GraphRead::default()
        };
        let values = |sha: &str| -> Vec<String> {
            let made = make(&read, sha);
            let first = |e: &Entry| match &e.findings[0].found {
                Found::Entity(e) => e.value().to_owned(),
                _ => String::new(),
            };
            made.entries.iter().map(first).collect()
        };
        let (a, b) = (values(&"a".repeat(64)), values(&"b".repeat(64)));
        assert_ne!(a[0], a[1]);
        assert!(!a.contains(&b[0]) && !a.contains(&b[1]));
        assert_eq!(a, values(&"a".repeat(64)), "the same file names the same people");
    }

    #[test]
    fn links_need_two_ends_and_keep_their_words() {
        let mut read = GraphRead {
            items: vec![
                item("maltego.Domain", vec![text("fqdn", "a.example")]),
                item("maltego.Website", vec![text("fqdn", "A.example")]),
                item("maltego.Phrase", vec![text("text", "b")]),
            ],
            ..GraphRead::default()
        };
        let link = |from, to, words: &str| GraphEdge {
            from,
            to,
            properties: vec![text("maltego.link.manual.type", words)],
            note: None,
        };
        read.links = vec![
            link(0, 1, "same"),
            link(0, 9, "nowhere"),
            link(0, 2, &"x".repeat(900)),
            link(2, 0, " "),
        ];
        let made = make(&read, "c");
        assert_eq!(made.lost_links, 2);
        let relations: Vec<_> = made
            .entries
            .iter()
            .flat_map(|e| &e.findings)
            .filter_map(|f| match &f.found {
                Found::Link { relation, .. } => Some(relation.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(relations, ["x".repeat(LONGEST_RELATION).as_str(), table::RELATED]);
    }

    #[test]
    fn a_drawing_keeps_its_shape_and_gets_our_distances() {
        let at = |n: u8, x, y| {
            (
                Entity::new(EntityType::IP, &format!("192.0.2.{n}")).unwrap(),
                x,
                y,
            )
        };
        let mut places = vec![
            at(1, 1000.0, 1000.0),
            at(2, 1010.0, 1000.0),
            at(3, 1000.0, 1010.0),
        ];
        spread(&mut places, 90.0);
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(close(places[1].1 - places[0].1, 90.0) && close(places[2].2 - places[0].2, 90.0));
        assert!(close(places[0].1, -45.0), "the middle is at 0");
        // Degenerate layouts must still give finite numbers.
        for mut odd in [
            vec![at(1, 5.0, 5.0), at(2, 5.0, 5.0)],
            vec![at(1, -1e9, 0.0), at(2, 1e9, 0.0)],
        ] {
            spread(&mut odd, 90.0);
            assert!(odd.iter().all(|p| p.1.is_finite() && p.2.is_finite()));
        }
    }
}
