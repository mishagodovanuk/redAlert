//! GraphML export (ADR 0044).

use crate::{
    Case, CaseError,
    table::{Whole, confidence_word, shares_of, sources_of, tags_of, told},
};
use osint_model::{EntityId, GraphId};
use std::collections::{HashMap, HashSet};

/// GraphML keys. The id equals the name, because tools disagree on which one they use. `label`, `x`, `y` and
/// `edgelabel` are special to Gephi.
const OF_NODES: [(&str, &str); 10] = [
    ("label", "string"),
    ("type", "string"),
    ("value", "string"),
    ("official", "string"),
    ("confidence", "string"),
    ("sources", "string"),
    ("used_by_many", "boolean"),
    ("tags", "string"),
    ("x", "double"),
    ("y", "double"),
];
const OF_LINKS: [(&str, &str); 4] = [
    ("relation", "string"),
    ("share", "string"),
    ("confidence", "string"),
    ("sources", "string"),
];

/// Escapes text and drops characters that are invalid in XML.
fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' | '\t' => out.push(c),
            '\u{fffe}' | '\u{ffff}' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
}

fn data(key: &str, value: &str, out: &mut String) {
    if value.is_empty() {
        return;
    }
    out.push_str("<data key=\"");
    out.push_str(key);
    out.push_str("\">");
    escape(value, out);
    out.push_str("</data>");
}

/// Writes a graph with confidence and sources, without notes and replies.
pub fn export_graph(case: &dyn Case, graph: GraphId) -> Result<String, CaseError> {
    let places: HashMap<EntityId, (f64, f64)> = case
        .positions(graph)?
        .into_iter()
        .map(|p| (p.entity, (p.x, p.y)))
        .collect();
    let mut rows = case.entities(None, u32::MAX)?;
    if graph != GraphId::MAIN {
        rows.retain(|e| places.contains_key(&e.id));
    }
    let whole = case.contents(false)?;
    let Whole { sources, members } = Whole::of(&whole);

    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<graphml xmlns=\"http://graphml.graphdrawing.org/xmlns\">\n",
    );
    // Key ids must be unique across nodes and edges.
    let link_key = |name: &str| match name {
        "relation" => "edgelabel".to_owned(),
        "confidence" | "sources" => format!("link_{name}"),
        _ => name.to_owned(),
    };
    for (name, kind) in OF_NODES {
        out.push_str(&format!(
            "<key id=\"{name}\" for=\"node\" attr.name=\"{name}\" attr.type=\"{kind}\"/>\n"
        ));
    }
    for (name, kind) in OF_LINKS {
        let id = link_key(name);
        out.push_str(&format!(
            "<key id=\"{id}\" for=\"edge\" attr.name=\"{name}\" attr.type=\"{kind}\"/>\n"
        ));
    }
    out.push_str("<graph id=\"G\" edgedefault=\"directed\">\n");
    let mut inside: HashSet<EntityId> = HashSet::with_capacity(rows.len());
    for e in &rows {
        inside.insert(e.id);
        let own = members.get(&e.id).map_or(&[][..], Vec::as_slice);
        let (value, official) = told(e);
        out.push_str(&format!("<node id=\"n{}\">", e.id.0));
        data("label", &e.display, &mut out);
        data("type", e.kind.as_str(), &mut out);
        data("value", value, &mut out);
        data("official", official, &mut out);
        data("confidence", confidence_word(e.support.confidence), &mut out);
        data(
            "sources",
            &sources_of(&sources, own.iter().flat_map(|m| &m.claims)),
            &mut out,
        );
        data("used_by_many", if e.shared { "true" } else { "false" }, &mut out);
        data("tags", &tags_of(own), &mut out);
        if let Some((x, y)) = places.get(&e.id) {
            data("x", &format!("{x:.1}"), &mut out);
            // Screen y points down, GraphML tools expect up.
            data("y", &format!("{:.1}", -y), &mut out);
        }
        out.push_str("</node>\n");
    }
    let said: HashMap<_, _> = whole.links.iter().map(|l| (l.id, &l.claims)).collect();
    for l in case.links(None, u32::MAX)? {
        if !inside.contains(&l.from) || !inside.contains(&l.to) {
            continue;
        }
        let claims = || said.get(&l.id).into_iter().copied().flatten();
        out.push_str(&format!(
            "<edge id=\"e{}\" source=\"n{}\" target=\"n{}\">",
            l.id.0, l.from.0, l.to.0
        ));
        data("edgelabel", &l.relation, &mut out);
        data("share", &shares_of(claims()), &mut out);
        data("link_confidence", confidence_word(l.support.confidence), &mut out);
        data("link_sources", &sources_of(&sources, claims()), &mut out);
        out.push_str("</edge>\n");
    }
    out.push_str("</graph>\n</graphml>\n");
    Ok(out)
}
