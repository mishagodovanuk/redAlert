//! Parser entry points for the targets in `fuzz/`. Only compiled for fuzzing.
#![allow(clippy::panic, reason = "not part of the app")]

use crate::{change, check, curl, format, http, mapping, path, template};
use osint_engine::{
    date,
    names::{Known, Names},
};
use osint_model::{
    Entity, EntityType, Finding, NameMeans, ReplyFormat, ResponseRules, ServerLookup, SourceRecord,
};
use serde_json::Value;
use std::collections::BTreeMap;

/// `None` if the record doesn't accept this input.
pub fn findings(record: &SourceRecord, reply: &Value, input: &Entity) -> Option<Vec<Finding>> {
    let mut vars = template::Vars::of(&record.input, input, &BTreeMap::new()).ok()?;
    let mut all = Vec::new();
    for id in record.requests.iter().map(|q| q.id.as_str()) {
        let found = mapping::read(&record.mapping, id, reply, input, &vars, "source");
        let read = found.unwrap_or_else(|| panic!("a rule that passed the check does not work"));
        all.extend(read.found);
        vars.keep_made(read.made);
    }
    Some(all)
}

pub fn formats(reply: &[u8]) {
    use ReplyFormat as F;
    for format in [F::JsonLines, F::Csv, F::Xml, F::Html, F::Text] {
        for columns in [Vec::new(), vec!["a".to_owned()]] {
            let rules = ResponseRules {
                format,
                columns,
                ..ResponseRules::default()
            };
            if let Some(v) = format::read(&rules, reply) {
                let _ = format::sample(&v, &mut 100);
            }
        }
    }
}

pub fn script(said: &[u8], input: &Entity) -> Vec<Finding> {
    let told = crate::script::read(said, input, "source");
    for f in &told.found {
        assert!(f.period.is_valid());
    }
    // Deterministic, including generated identities.
    assert_eq!(told.found, crate::script::read(said, input, "source").found);
    told.found
}

/// Any draft can be validated.
pub fn command(text: &str) {
    if let Some(d) = curl::draft(text, "example.com") {
        let _ = check::check(&d.record);
    }
}

pub fn is_sound(record: &SourceRecord) -> bool {
    check::check(record).is_empty()
}

pub fn server(l: &ServerLookup, list: &Value, value: &str) -> Option<String> {
    http::best_server(l, list, value)
}

pub fn address(record: &SourceRecord, template: &str, input: &Entity) -> Option<String> {
    let vars = template::Vars::of(&record.input, input, &BTreeMap::new()).ok()?;
    template::address(template, &vars).ok()
}

pub fn pieces(text: &str, sample: &Value) {
    if let Some(d) = date::day(text) {
        assert_eq!(date::day(&d).as_deref(), Some(d.as_str()));
    }
    if let Some(d) = date::stated(text)
        && let Some(short) = date::written(d)
    {
        assert_eq!(date::stated(&short).and_then(date::written), Some(short));
        assert!(osint_model::Period::new(Some(d), Some(d)).is_valid());
    }
    let _ = (template::parts(text), template::host(text));
    if let Ok(e) = Entity::new(EntityType::PHONE, text) {
        for home in [None, Some("UA"), Some("US"), Some("AR")] {
            let _ = crate::phone::read(e.value(), home);
        }
    }
    if let Some(p) = path::path(text) {
        let _ = path::texts(&p, sample);
    }
    if let Some(p) = change::pattern(text) {
        let _ = p.is_match(text);
    }
}

/// Site check, including the made-up name.
pub fn site(record: &SourceRecord, page: &str, input: &Entity) {
    let Some(rules) = &record.site else { return };
    let rule = record.input.pattern.as_deref();
    if let (Some(name), Some(p)) = (crate::site::made_up(rule), rule.and_then(change::pattern)) {
        assert!(p.is_match(&name));
    }
    if let Ok(vars) = template::Vars::of(&record.input, input, &BTreeMap::new()) {
        let texts = crate::site::Texts::of(rules, &vars).expect("a checked template can be filled");
        let _ = texts.judge(page);
        let _ = template::address(&rules.page, &vars);
    }
}

/// Parses a list and searches a name in it.
pub fn list(record: &SourceRecord, name: &str, body: &[u8]) {
    let Ok((_, entries)) = crate::list::read_all(record, body) else {
        return;
    };
    let least = record.list.as_ref().map_or(0, |l| l.least);
    let names = Names::new(entries.iter().map(|e| &e.known));
    let first = entries.first().and_then(|e| e.known.names.first());
    for wanted in [Some(name), first.map(|(_, n)| n.as_str())].into_iter().flatten() {
        let who = Known {
            names: vec![
                (NameMeans::Name, wanted.to_owned()),
                (NameMeans::WeakAlias, name.chars().rev().collect()),
            ],
            born: vec![name.to_owned()],
            countries: vec![name.to_owned()],
            ..Known::default()
        };
        for hit in names.search(&who, least) {
            assert!(hit.at < entries.len() && u32::from(hit.score) >= least && hit.score <= 100);
            assert!(!hit.why.is_empty(), "every match says why");
        }
    }
    for e in entries {
        assert!(serde_json::from_str::<Value>(&e.body).is_ok());
    }
}
