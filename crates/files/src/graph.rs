//! Maltego graphs: `.mtgx` archives and GraphML.
//!
//! The format is undocumented. Elements are matched by name, since the keys differ between files.
//! Interpreting the types is up to the engine.

use crate::zip::Archive;
use crate::{
    Kind, kind,
    xml::{Step, walk},
};
use osint_engine::{
    GraphEdge, GraphItem, GraphRead, GraphText, GraphTrouble, MOST_GRAPH_ITEMS, MOST_GRAPH_LINKS,
};
use std::collections::HashMap;

/// Same limit as in the engine.
const LONGEST: usize = 4096;
const LONGEST_NOTE: usize = 64 << 10;
const MOST_PROPERTIES: usize = 200;
/// Total text per file, bounds the output.
const ALL_TEXTS: usize = 24 << 20;

/// Parses the graphs in a file. Invalid files return a reason.
#[must_use]
pub fn read_graph(bytes: &[u8]) -> GraphRead {
    let mut out = Out {
        left: ALL_TEXTS,
        ..Out::default()
    };
    let trouble = if kind(bytes) == Some(Kind::Zip) {
        archive(bytes, &mut out)
    } else {
        out.graph(bytes);
        None
    };
    let mut read = out.read;
    read.trouble = trouble.or_else(|| {
        let foreign = if out.graphml {
            GraphTrouble::NotMaltego
        } else {
            GraphTrouble::NoGraph
        };
        read.items.is_empty().then_some(foreign)
    });
    read
}

fn archive(bytes: &[u8], out: &mut Out) -> Option<GraphTrouble> {
    let archive = Archive::open(bytes)?;
    let is_graph = |name: &str| name.to_ascii_lowercase().ends_with(".graphml");
    let graphs: Vec<_> = archive.entries.iter().filter(|e| is_graph(&e.name)).collect();
    if graphs.is_empty() {
        // Search index written by newer versions, undocumented.
        let index = |name: &str| name.starts_with("Graphs/") && name.contains("/DataEntities");
        return archive
            .entries
            .iter()
            .any(|e| index(&e.name))
            .then_some(GraphTrouble::Index);
    }
    if graphs.iter().all(|e| e.locked()) {
        return Some(GraphTrouble::Protected);
    }
    for entry in graphs {
        if let Some(xml) = archive.unpack(entry) {
            out.graph(&xml);
        }
    }
    out.read.partly |= archive.partly.get();
    None
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Now {
    #[default]
    Nothing,
    Item(usize),
    Link(usize),
}

#[derive(Default)]
struct Out {
    read: GraphRead,
    left: usize,
    graphml: bool,
}

/// Local name, since namespace prefixes are arbitrary.
fn bare(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn attribute<'a>(all: &'a [(String, String)], name: &str) -> &'a str {
    all.iter()
        .find(|(n, _)| n == name)
        .map_or("", |(_, v)| v.as_str())
}

impl Out {
    fn graph(&mut self, xml: &[u8]) {
        let number = self.read.graphs;
        let first_item = self.read.items.len();
        let first_link = self.read.links.len();
        let mut names: HashMap<String, usize> = HashMap::new();
        // Edges refer to nodes by name and may come before them.
        let mut ends: Vec<(String, String)> = Vec::new();
        let mut now = Now::Nothing;
        // Whether the last property was kept, so a following value isn't assigned to the wrong one.
        let mut open = false;
        let whole = walk(xml, |step| match step {
            Step::Open(_, name, attributes) => match bare(name) {
                "graphml" => self.graphml = true,
                "node" => {
                    now = Now::Nothing;
                    if self.read.items.len() == MOST_GRAPH_ITEMS {
                        self.read.partly = true;
                        return;
                    }
                    now = Now::Item(self.read.items.len());
                    names.insert(attribute(attributes, "id").to_owned(), self.read.items.len());
                    self.read.items.push(GraphItem {
                        graph: number,
                        ..GraphItem::default()
                    });
                }
                "edge" => {
                    now = Now::Nothing;
                    if self.read.links.len() == MOST_GRAPH_LINKS {
                        self.read.partly = true;
                        return;
                    }
                    now = Now::Link(self.read.links.len());
                    let end = |name| attribute(attributes, name).to_owned();
                    ends.push((end("source"), end("target")));
                    self.read.links.push(GraphEdge::default());
                }
                "MaltegoEntity" => {
                    if let Now::Item(i) = now {
                        let kind = attribute(attributes, "type");
                        self.read.items[i].kind = kind.chars().take(200).collect();
                    }
                }
                "Properties" => {
                    if let Now::Item(i) = now {
                        let main = attribute(attributes, "value");
                        self.read.items[i].main =
                            (!main.is_empty()).then(|| main.chars().take(200).collect());
                    }
                }
                "Property" => {
                    let text = |name| attribute(attributes, name).chars().take(200).collect();
                    let property = GraphText {
                        name: text("name"),
                        label: text("displayName"),
                        value: String::new(),
                        hidden: attribute(attributes, "hidden") == "true",
                    };
                    // Count names as well, otherwise a small file could produce a huge output.
                    let size = property.name.len() + property.label.len() + 64;
                    let room = size <= self.left;
                    match self.properties(now) {
                        Some(all) if room && all.len() < MOST_PROPERTIES => {
                            all.push(property);
                            self.left -= size;
                            open = true;
                        }
                        Some(_) => {
                            self.read.partly = true;
                            open = false;
                        }
                        None => open = false,
                    }
                }
                "Position" => {
                    let number = |name| {
                        attribute(attributes, name)
                            .parse::<f64>()
                            .ok()
                            .filter(|n| n.abs() < 1e9)
                    };
                    if let (Now::Item(i), Some(x), Some(y)) = (now, number("x"), number("y")) {
                        self.read.items[i].at = Some((x, y));
                    }
                }
                _ => {}
            },
            Step::Text(path, text) => match path.last().map(|n| bare(n)) {
                Some("Value") if open && path.iter().any(|n| bare(n) == "Property") => {
                    // Drop long values instead of truncating them.
                    if text.len() > LONGEST || text.len() > self.left {
                        self.read.partly = true;
                        return;
                    }
                    if let Some(p) = self.properties(now).and_then(|all| all.last_mut())
                        && p.value.is_empty()
                    {
                        text.clone_into(&mut p.value);
                        self.left -= text.len();
                    }
                }
                Some("Notes" | "Note") => {
                    if text.len() > LONGEST_NOTE || text.len() > self.left {
                        self.read.partly = true;
                        return;
                    }
                    let note = match now {
                        Now::Item(i) => &mut self.read.items[i].note,
                        Now::Link(i) => &mut self.read.links[i].note,
                        Now::Nothing => return,
                    };
                    *note = Some(text.to_owned());
                    self.left -= text.len();
                }
                _ => {}
            },
        });
        self.read.partly |= !whole;
        // Generic GraphML without entity types.
        if self.read.items[first_item..].iter().all(|i| i.kind.is_empty()) {
            self.read.items.truncate(first_item);
            self.read.links.truncate(first_link);
            return;
        }
        let mut ends = ends.into_iter();
        let mut at = 0;
        self.read.links.retain_mut(|link| {
            at += 1;
            if at <= first_link {
                return true;
            }
            let Some((from, to)) = ends.next() else {
                return false;
            };
            let end = |name| names.get(name).and_then(|i| u32::try_from(*i).ok());
            let (Some(from), Some(to)) = (end(&from), end(&to)) else {
                self.read.loose = self.read.loose.saturating_add(1);
                return false;
            };
            (link.from, link.to) = (from, to);
            true
        });
        self.read.graphs += 1;
    }

    fn properties(&mut self, now: Now) -> Option<&mut Vec<GraphText>> {
        match now {
            Now::Item(i) => Some(&mut self.read.items[i].properties),
            Now::Link(i) => Some(&mut self.read.links[i].properties),
            Now::Nothing => None,
        }
    }
}
