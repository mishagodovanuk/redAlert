//! Parses replies of any format into JSON, so all mapping rules are JSON paths (ADR 0012).

use csv::{ReaderBuilder, Trim};
use encoding_rs::{Encoding, UTF_8};
use html5ever::{
    Attribute, LocalName, Namespace, ParseOpts, QualName,
    interface::{ElementFlags, NodeOrText, QuirksMode, TreeSink},
    parse_document,
    tendril::{StrTendril, TendrilSink},
};
use osint_model::{ReplyFormat, ResponseRules};
use quick_xml::{Reader, events::Event};
use serde_json::{Map, Value};
use std::{
    borrow::Cow,
    cell::{Ref, RefCell},
};

/// `serde_json` has a similar limit.
const DEPTH: usize = 120;
/// Limits elements, attributes and cells: small text can take a multiple of its size in memory.
const PIECES: usize = 2_000_000;
const TEXT: &str = "#text";
/// Bytes searched for an encoding declaration.
const HEAD: usize = 1024;

/// `None` if the reply doesn't have the expected format.
pub(crate) fn read(rules: &ResponseRules, body: &[u8]) -> Option<Value> {
    match rules.format {
        ReplyFormat::Json => serde_json::from_slice(body.strip_prefix(b"\xef\xbb\xbf").unwrap_or(body)).ok(),
        ReplyFormat::JsonLines => {
            let text = decode(body, false);
            let lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
            lines.map(|l| serde_json::from_str::<Value>(l).ok()).collect()
        }
        ReplyFormat::Csv => table(&decode(body, false), &rules.columns),
        ReplyFormat::Xml => xml(&decode(body, true)),
        ReplyFormat::Html => html(&decode(body, true)),
        ReplyFormat::Text => {
            let text = decode(body, false);
            let lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
            Some(lines.map(Value::from).collect())
        }
    }
}

/// Decodes a reply. XML and HTML may declare an encoding, everything else is UTF-8.
pub(crate) fn decode(body: &[u8], named: bool) -> Cow<'_, str> {
    let name = || {
        let head = String::from_utf8_lossy(body.get(..HEAD).unwrap_or(body)).to_ascii_lowercase();
        let at = ["charset", "encoding"].iter().find_map(|w| {
            let rest = head.split_once(w)?.1.trim_start().strip_prefix('=')?;
            Some(rest.trim_start().trim_start_matches(['"', '\'']).to_owned())
        })?;
        let end = at.find(|c: char| !c.is_ascii_alphanumeric() && !"-_:.".contains(c));
        Encoding::for_label(&at.as_bytes()[..end.unwrap_or(at.len())])
    };
    let encoding = named.then(name).flatten().unwrap_or(UTF_8);
    encoding.decode(body).0 // a BOM wins
}

/// Adds a value, renaming duplicates (e.g. columns with the same title).
fn put(row: &mut Map<String, Value>, name: &str, value: &str) {
    let mut free = name.to_owned();
    let mut n = 2;
    while row.contains_key(&free) {
        free = format!("{name}_{n}");
        n += 1;
    }
    row.insert(free, value.into());
}

fn table(text: &str, columns: &[String]) -> Option<Value> {
    let mut out = Vec::new();
    let mut pieces = 0;
    rows(text, columns, &mut |row| {
        pieces += row.as_object().map_or(0, Map::len) + 1;
        out.push(row);
        pieces <= PIECES
    })?;
    Some(Value::Array(out))
}

/// Streams CSV rows as objects until the callback fails. Column names come from the record or the first row.
pub(crate) fn rows(text: &str, columns: &[String], each: &mut dyn FnMut(Value) -> bool) -> Option<()> {
    let mut text = text;
    if !columns.is_empty() {
        // Files without a header often start with comments.
        while text.starts_with('#') {
            text = text.split_once('\n').map_or("", |(_, rest)| rest);
        }
    }
    let mut quoted = false;
    let mut counts = [(b',', 0), (b';', 0), (b'\t', 0), (b'|', 0)];
    for c in text.bytes() {
        match c {
            b'"' => quoted = !quoted,
            b'\n' if !quoted => break,
            c if !quoted => counts
                .iter_mut()
                .filter(|(s, _)| *s == c)
                .for_each(|(_, n)| *n += 1),
            _ => {}
        }
    }
    // First maximum wins, so the comma is used for a single column.
    let separator = counts.iter().rev().max_by_key(|(_, n)| *n)?.0;
    let mut reader = ReaderBuilder::new()
        .delimiter(separator)
        .has_headers(false)
        .flexible(true)
        .trim(Trim::All)
        .from_reader(text.as_bytes());
    let mut rows = reader.records();
    let titles: Vec<String> = if columns.is_empty() {
        match rows.next() {
            Some(first) => first.ok()?.iter().map(str::to_owned).collect(),
            None => return Some(()),
        }
    } else {
        columns.to_vec()
    };
    for row in rows {
        let row = row.ok()?;
        // Renaming duplicates is quadratic in the number of cells.
        if row.len() > 10_000 {
            return None;
        }
        let mut made = Map::new();
        for (i, cell) in row.iter().enumerate() {
            let title = titles.get(i).filter(|t| !t.is_empty());
            let title = title.cloned().unwrap_or_else(|| format!("column_{}", i + 1));
            put(&mut made, &title, cell);
        }
        if !each(Value::Object(made)) {
            return None;
        }
    }
    Some(())
}

/// Element under construction. Children are always arrays, so a path keeps working whether there is one or
/// several.
#[derive(Default)]
struct Element {
    made: Map<String, Value>,
    text: String,
}

impl Element {
    fn add(&mut self, name: String, child: Self) {
        let child = child.done();
        match self.made.get_mut(&name) {
            Some(Value::Array(all)) => all.push(child),
            _ => {
                self.made.insert(name, Value::Array(vec![child]));
            }
        }
    }

    fn done(mut self) -> Value {
        let text = self.text.trim();
        if !text.is_empty() {
            self.made.insert(TEXT.to_owned(), text.into());
        }
        Value::Object(self.made)
    }
}

/// Parses XML. No DTD, no external entities.
fn xml(text: &str) -> Option<Value> {
    elements(text, &[], &mut |_, _| true)
}

/// Streaming version of [`xml`]: passes the elements at the given path to the callback and returns the rest.
pub(crate) fn elements(
    text: &str,
    places: &[Vec<&str>],
    each: &mut dyn FnMut(&str, Value) -> bool,
) -> Option<Value> {
    let mut reader = Reader::from_str(text);
    let mut open: Vec<(String, Element)> = Vec::new();
    let mut top = Element::default();
    let mut pieces = 0;
    let mut around = 0;
    loop {
        let event = reader.read_event().ok()?;
        pieces += 1;
        match event {
            Event::Start(ref e) | Event::Empty(ref e) => {
                let mut element = Element::default();
                for a in e.attributes().with_checks(false) {
                    let a = a.ok()?;
                    pieces += 1;
                    let raw: &str = &a.value;
                    let value = quick_xml::escape::unescape(raw).unwrap_or(Cow::Borrowed(raw));
                    element
                        .made
                        .insert(format!("@{}", a.key.as_ref()), value.trim().into());
                }
                let name = e.name().as_ref().to_owned();
                if matches!(event, Event::Start(_)) {
                    if open.len() >= DEPTH {
                        return None;
                    }
                    open.push((name, element));
                } else if is_at(&open, &name, places) {
                    if !each(&name, element.done()) {
                        return None;
                    }
                } else {
                    open.last_mut().map_or(&mut top, |(_, e)| e).add(name, element);
                }
            }
            Event::End(_) => {
                let (name, element) = open.pop()?;
                if is_at(&open, &name, places) {
                    // Count only what stays in memory.
                    pieces = around;
                    if !each(&name, element.done()) {
                        return None;
                    }
                    continue;
                }
                if !places.iter().any(|p| is_inside(&open, p)) {
                    around = pieces;
                }
                open.last_mut().map_or(&mut top, |(_, e)| e).add(name, element);
            }
            Event::Text(t) => {
                if let Some((_, e)) = open.last_mut() {
                    e.text.push_str(&t);
                }
            }
            Event::CData(t) => {
                if let Some((_, e)) = open.last_mut() {
                    e.text.push_str(&t);
                }
            }
            Event::GeneralRef(r) => {
                if let Some((_, e)) = open.last_mut() {
                    let name: &str = &r;
                    match (
                        r.resolve_char_ref(),
                        quick_xml::escape::resolve_predefined_entity(name),
                    ) {
                        (Ok(Some(c)), _) => e.text.push(c),
                        (_, Some(s)) => e.text.push_str(s),
                        _ => {} // custom entity
                    }
                }
            }
            Event::Eof => break,
            Event::Comment(_) | Event::Decl(_) | Event::PI(_) | Event::DocType(_) => {}
        }
        if pieces > PIECES {
            return None;
        }
    }
    // Needs a root element with everything closed. Rejects truncated downloads.
    (open.is_empty() && !top.made.is_empty()).then(|| top.done())
}

fn is_at(open: &[(String, Element)], name: &str, places: &[Vec<&str>]) -> bool {
    places.iter().any(|p| {
        p.split_last().is_some_and(|(last, above)| {
            *last == name && open.iter().map(|(n, _)| n.as_str()).eq(above.iter().copied())
        })
    })
}

fn is_inside(open: &[(String, Element)], place: &[&str]) -> bool {
    open.len() >= place.len() && open.iter().zip(place).all(|((n, _), p)| n == p)
}

/// Parses HTML5 like a browser, so the structure matches the browser's dev tools.
fn html(text: &str) -> Option<Value> {
    let page = parse_document(Page::default(), ParseOpts::default()).one(text);
    let nodes = page.0.into_inner();
    if nodes.len() > PIECES {
        return None;
    }
    let made = build(&nodes, 0, 0)?;
    (!made.made.is_empty()).then(|| made.done())
}

fn build(nodes: &[Node], at: usize, depth: usize) -> Option<Element> {
    if depth > DEPTH {
        return None;
    }
    let node = nodes.get(at)?;
    let mut out = Element::default();
    for (name, value) in &node.attributes {
        out.made.insert(format!("@{}", &**name), value.trim().into());
    }
    for child in &node.children {
        match child {
            Child::Text(t) => {
                for word in t.split_whitespace() {
                    if !out.text.is_empty() {
                        out.text.push(' ');
                    }
                    out.text.push_str(word);
                }
            }
            Child::Node(i) => {
                let name = nodes.get(*i)?.name.local.to_string();
                if !name.is_empty() {
                    out.add(name, build(nodes, *i, depth + 1)?);
                }
            }
        }
    }
    Some(out)
}

enum Child {
    Text(StrTendril),
    Node(usize),
}

struct Node {
    /// Comments and the document node have no name.
    name: QualName,
    attributes: Vec<(LocalName, StrTendril)>,
    children: Vec<Child>,
    parent: Option<usize>,
}

impl Node {
    const fn new(name: QualName, attributes: Vec<(LocalName, StrTendril)>) -> Self {
        Self {
            name,
            attributes,
            children: Vec::new(),
            parent: None,
        }
    }
}

fn nameless() -> QualName {
    QualName::new(None, Namespace::default(), LocalName::default())
}

/// DOM for html5ever, nodes refer to each other by index.
struct Page(RefCell<Vec<Node>>);

impl Default for Page {
    fn default() -> Self {
        Self(RefCell::new(vec![Node::new(nameless(), Vec::new())]))
    }
}

fn plain(attributes: Vec<Attribute>) -> Vec<(LocalName, StrTendril)> {
    attributes.into_iter().map(|a| (a.name.local, a.value)).collect()
}

impl Page {
    fn new_node(&self, name: QualName, attributes: Vec<(LocalName, StrTendril)>) -> usize {
        let mut nodes = self.0.borrow_mut();
        nodes.push(Node::new(name, attributes));
        nodes.len() - 1
    }

    fn detach(nodes: &mut [Node], node: usize) {
        if let Some(parent) = nodes[node].parent.take() {
            // Usually near the end.
            let children = &mut nodes[parent].children;
            if let Some(i) = children
                .iter()
                .rposition(|c| matches!(c, Child::Node(n) if *n == node))
            {
                children.remove(i);
            }
        }
    }

    fn insert(&self, parent: usize, at: Option<usize>, child: NodeOrText<usize>) {
        let nodes = &mut *self.0.borrow_mut();
        let child = match child {
            NodeOrText::AppendText(t) => Child::Text(t),
            NodeOrText::AppendNode(n) => {
                Self::detach(nodes, n);
                nodes[n].parent = Some(parent);
                Child::Node(n)
            }
        };
        let children = &mut nodes[parent].children;
        let at = at.unwrap_or(children.len()).min(children.len());
        // Merge adjacent text.
        if let (Child::Text(new), Some(Child::Text(old))) =
            (&child, at.checked_sub(1).and_then(|i| children.get_mut(i)))
        {
            old.push_tendril(new);
            return;
        }
        children.insert(at, child);
    }
}

impl TreeSink for Page {
    type Handle = usize;
    type Output = Self;
    type ElemName<'a> = Ref<'a, QualName>;

    fn finish(self) -> Self {
        self
    }

    fn parse_error(&self, _: Cow<'static, str>) {}

    fn get_document(&self) -> usize {
        0
    }

    fn elem_name<'a>(&'a self, target: &'a usize) -> Ref<'a, QualName> {
        Ref::map(self.0.borrow(), |nodes| &nodes[*target].name)
    }

    fn create_element(&self, name: QualName, attributes: Vec<Attribute>, _: ElementFlags) -> usize {
        self.new_node(name, plain(attributes))
    }

    fn create_comment(&self, _: StrTendril) -> usize {
        self.new_node(nameless(), Vec::new())
    }

    fn create_pi(&self, _: StrTendril, _: StrTendril) -> usize {
        self.new_node(nameless(), Vec::new())
    }

    fn append(&self, parent: &usize, child: NodeOrText<usize>) {
        self.insert(*parent, None, child);
    }

    fn append_based_on_parent_node(&self, element: &usize, previous: &usize, child: NodeOrText<usize>) {
        if self.0.borrow()[*element].parent.is_some() {
            self.append_before_sibling(element, child);
        } else {
            self.append(previous, child);
        }
    }

    fn append_doctype_to_document(&self, _: StrTendril, _: StrTendril, _: StrTendril) {}

    fn get_template_contents(&self, target: &usize) -> usize {
        *target
    }

    fn same_node(&self, x: &usize, y: &usize) -> bool {
        x == y
    }

    fn set_quirks_mode(&self, _: QuirksMode) {}

    fn append_before_sibling(&self, sibling: &usize, child: NodeOrText<usize>) {
        if let NodeOrText::AppendNode(n) = &child {
            Self::detach(&mut self.0.borrow_mut(), *n);
        }
        let place = {
            let nodes = self.0.borrow();
            nodes[*sibling].parent.map(|p| {
                let at = nodes[p]
                    .children
                    .iter()
                    .rposition(|c| matches!(c, Child::Node(n) if n == sibling));
                (p, at)
            })
        };
        if let Some((parent, at)) = place {
            self.insert(parent, at, child);
        }
    }

    fn add_attrs_if_missing(&self, target: &usize, attributes: Vec<Attribute>) {
        let known = &mut self.0.borrow_mut()[*target].attributes;
        for (name, value) in plain(attributes) {
            if !known.iter().any(|(n, _)| *n == name) {
                known.push((name, value));
            }
        }
    }

    fn remove_from_parent(&self, target: &usize) {
        Self::detach(&mut self.0.borrow_mut(), *target);
    }

    fn reparent_children(&self, node: &usize, new_parent: &usize) {
        let nodes = &mut *self.0.borrow_mut();
        let children = std::mem::take(&mut nodes[*node].children);
        for c in &children {
            if let Child::Node(n) = c {
                nodes[*n].parent = Some(*new_parent);
            }
        }
        nodes[*new_parent].children.extend(children);
    }
}

/// Items per list and characters per string in a sample.
const ITEMS: usize = 20;
const LETTERS: usize = 300;

/// Truncated copy for display. Paths stay valid for the full reply.
pub(crate) fn sample(v: &Value, room: &mut usize) -> Value {
    *room = room.saturating_sub(1);
    match v {
        Value::String(s) if s.len() > LETTERS => {
            s.chars().take(LETTERS).chain(['…']).collect::<String>().into()
        }
        Value::Array(a) => {
            let mut out = Vec::new();
            for v in a.iter().take(ITEMS) {
                if *room == 0 {
                    break;
                }
                out.push(sample(v, room));
            }
            Value::Array(out)
        }
        Value::Object(o) => {
            let mut out = Map::new();
            for (k, v) in o {
                if *room == 0 {
                    break;
                }
                out.insert(k.clone(), sample(v, room));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed test should stop")]

    use super::*;
    use proptest::prelude::*;
    use serde_json::json;

    fn reads(format: ReplyFormat, body: impl AsRef<[u8]>) -> Option<Value> {
        read(
            &ResponseRules {
                format,
                ..ResponseRules::default()
            },
            body.as_ref(),
        )
    }

    #[test]
    fn lines_are_lists() {
        assert_eq!(
            reads(ReplyFormat::JsonLines, "{\"a\":1}\r\n\n[2]\n"),
            Some(json!([{"a": 1}, [2]]))
        );
        assert_eq!(reads(ReplyFormat::JsonLines, "{\"a\":1}\n{\"a\""), None);
        assert_eq!(reads(ReplyFormat::JsonLines, ""), Some(json!([])));
        assert_eq!(
            reads(ReplyFormat::Text, "\u{feff}a.example\n\n b.example \n"),
            Some(json!(["a.example", "b.example"]))
        );
    }

    #[test]
    fn tables_have_a_value_per_column() {
        let both = json!([{"name": "a, b", "ip": "192.0.2.1"}, {"name": "c"}]);
        assert_eq!(
            reads(ReplyFormat::Csv, "name,ip\n\"a, b\",192.0.2.1\nc\n"),
            Some(both.clone())
        );
        assert_eq!(
            reads(ReplyFormat::Csv, "name;ip\r\n\"a, b\"; 192.0.2.1\r\nc"),
            Some(both)
        );
        assert_eq!(
            reads(ReplyFormat::Csv, "a,a,\n1,2,3,4\n"),
            Some(json!([{"a": "1", "a_2": "2", "column_3": "3", "column_4": "4"}]))
        );
        assert_eq!(
            reads(ReplyFormat::Csv, "name\nа.укр\n"),
            Some(json!([{"name": "а.укр"}]))
        );
        assert_eq!(reads(ReplyFormat::Csv, ""), Some(json!([])));
        let rules = ResponseRules {
            format: ReplyFormat::Csv,
            columns: vec!["when".into(), "what".into()],
            ..ResponseRules::default()
        };
        assert_eq!(
            read(&rules, b"# made today\n# when,what\n1,x\n"),
            Some(json!([{"when": "1", "what": "x"}]))
        );
    }

    #[test]
    fn xml_is_a_tree_of_lists() {
        let text = "<?xml version='1.0'?><!DOCTYPE r><r:list n='1 &amp; 2'><!-- x --><item>a &lt;<b>c</b> &#x41;&own;</item>\
                    <item><![CDATA[<x>]]></item><none/></r:list>";
        assert_eq!(
            reads(ReplyFormat::Xml, text),
            Some(json!({"r:list": [{
                "@n": "1 & 2",
                "item": [{"#text": "a < A", "b": [{"#text": "c"}]}, {"#text": "<x>"}],
                "none": [{}],
            }]}))
        );
        for broken in ["", "text", "<a>", "<a></b>", "<a", "{\"a\": 1}"] {
            assert_eq!(reads(ReplyFormat::Xml, broken), None, "{broken}");
        }
    }

    #[test]
    fn xml_cannot_load_files_or_explode() {
        let bomb = "<!DOCTYPE a [<!ENTITY x 'xxxxxxxxxx'><!ENTITY y '&x;&x;&x;'><!ENTITY f SYSTEM 'file:///etc/passwd'>]>\
                    <a b='&y;'>&y;&f;</a>";
        assert_eq!(reads(ReplyFormat::Xml, bomb), Some(json!({"a": [{"@b": "&y;"}]})));
        assert_eq!(
            reads(ReplyFormat::Xml, "<a>".repeat(5000) + &"</a>".repeat(5000)),
            None
        );
    }

    #[test]
    fn pages_are_read_like_browsers_do() {
        let page = "<title>Two &amp; more</title><table><tr><td>a<td>b <i>c</i>\n d</table><p class=x>1<p>2<!-- 3 -->";
        let v = reads(ReplyFormat::Html, page).unwrap();
        let body = &v["html"][0]["body"][0];
        assert_eq!(v["html"][0]["head"][0]["title"][0]["#text"], "Two & more");
        assert_eq!(
            body["table"][0]["tbody"][0]["tr"][0]["td"],
            json!([{"#text": "a"}, {"#text": "b d", "i": [{"#text": "c"}]}])
        );
        assert_eq!(body["p"], json!([{"@class": "x", "#text": "1"}, {"#text": "2"}]));
        // Foster parenting: misplaced content moves in front of the table.
        let odd = reads(ReplyFormat::Html, "<table>x<b>y</b><tr><td>z</table>").unwrap();
        assert_eq!(odd["html"][0]["body"][0]["#text"], "x");
        assert_eq!(odd["html"][0]["body"][0]["b"][0]["#text"], "y");
        assert_eq!(reads(ReplyFormat::Html, "<div>".repeat(5000)), None);
    }

    #[test]
    fn documents_may_name_their_encoding() {
        let word = [0xcf, 0xf0, 0xe8, 0xe2, 0xb3, 0xf2]; // "Привіт" in Windows-1251
        let mut page = b"<html><meta charset=windows-1251><p>".to_vec();
        page.extend(word);
        let v = reads(ReplyFormat::Html, page).unwrap();
        assert_eq!(v["html"][0]["body"][0]["p"][0]["#text"], "Привіт");
        let mut doc = b"<?xml version=\"1.0\" encoding=\"windows-1251\"?><a>".to_vec();
        doc.extend(word);
        doc.extend(b"</a>");
        assert_eq!(
            reads(ReplyFormat::Xml, doc),
            Some(json!({"a": [{"#text": "Привіт"}]}))
        );
    }

    #[test]
    fn a_sample_stays_small() {
        let v = json!({"rows": vec![json!({"a": "ж".repeat(1000), "b": [1, 2]}); 5000]});
        let mut room = 60;
        let s = sample(&v, &mut room);
        assert!(s["rows"].as_array().unwrap().len() <= 20);
        assert_eq!(s["rows"][0]["a"].as_str().unwrap().chars().count(), 301);
        assert!(s.to_string().len() < 20_000);
    }

    proptest! {
        #[test]
        fn no_text_stops_the_app(text in "(<[a-c/!?]{0,3}[ a=\"']{0,4}>?|&[a#x1;]{0,4}|[a,;\"\n#]{0,4}|</?(table|tr|td|p|b|form|template|select|svg)>){0,40}") {
            for f in [ReplyFormat::JsonLines, ReplyFormat::Csv, ReplyFormat::Xml, ReplyFormat::Html, ReplyFormat::Text] {
                let _ = reads(f, &text);
            }
        }
    }
}
