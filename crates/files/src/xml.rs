//! Streaming XML reader. Custom entities are dropped, and nothing external is loaded.

use quick_xml::{Reader, events::Event};
use std::borrow::Cow;

/// Real files stay below 30.
const DEEPEST: usize = 200;

pub enum Step<'a> {
    /// Element start: ancestors, local name, attributes.
    Open(&'a [String], &'a str, &'a [(String, String)]),
    Text(&'a [String], &'a str),
}

/// Calls `see` for every element and text. Returns false for truncated XML.
pub fn walk(xml: &[u8], mut see: impl FnMut(Step<'_>)) -> bool {
    let xml = decoded(xml);
    let mut reader = Reader::from_str(&xml);
    reader.config_mut().check_end_names = false;
    let mut path: Vec<String> = Vec::new();
    let mut words = String::new();
    loop {
        let Ok(event) = reader.read_event() else {
            return false;
        };
        match event {
            Event::Text(t) => {
                words.push_str(&t);
                continue;
            }
            Event::CData(t) => {
                words.push_str(&t);
                continue;
            }
            Event::GeneralRef(r) => {
                match r.resolve_char_ref() {
                    Ok(Some(c)) => words.push(c),
                    _ => {
                        let name: &str = &r;
                        if let Some(s) = quick_xml::escape::resolve_predefined_entity(name) {
                            words.push_str(s);
                        }
                    }
                }
                continue;
            }
            _ => {}
        }
        if !words.trim().is_empty() {
            see(Step::Text(&path, words.trim()));
        }
        words.clear();
        match event {
            Event::Start(ref e) | Event::Empty(ref e) => {
                let name = e.name().as_ref().to_owned();
                let attributes: Vec<(String, String)> = e
                    .attributes()
                    .with_checks(false)
                    .flatten()
                    .take(200)
                    .map(|a| {
                        let raw: &str = &a.value;
                        let value = quick_xml::escape::unescape(raw).unwrap_or(Cow::Borrowed(raw));
                        (a.key.as_ref().to_owned(), value.into_owned())
                    })
                    .collect();
                see(Step::Open(&path, &name, &attributes));
                if matches!(event, Event::Start(_)) {
                    if path.len() == DEEPEST {
                        return false;
                    }
                    path.push(name);
                }
            }
            Event::End(_) => {
                path.pop();
            }
            Event::Eof => return path.is_empty(),
            _ => {}
        }
    }
}

fn decoded(xml: &[u8]) -> Cow<'_, str> {
    encoding_rs::Encoding::for_bom(xml)
        .map_or(encoding_rs::UTF_8, |(e, _)| e)
        .decode(xml)
        .0
}
