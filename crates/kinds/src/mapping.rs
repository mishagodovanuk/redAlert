//! Maps replies to findings using the rules of the record.

use crate::{
    change::{self, pattern},
    path::{path, texts, texts_and_lists},
    template::Vars,
};
use osint_engine::date;
use osint_model::{
    Entity, EntityType, Finding, Found, Identity, MappingRule, OfficialPath, PercentPath, Period, Property,
    Share,
};
use regex::Regex;
use serde_json::Value;
use serde_json_path::JsonPath;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};

struct Ready<'a> {
    rule: &'a MappingRule,
    value: JsonPath,
    keep: Option<Regex>,
    skip: Option<Regex>,
    number: Option<(&'a OfficialPath, JsonPath)>,
    percent: Option<(&'a PercentPath, JsonPath)>,
    from: Option<JsonPath>,
    to: Option<JsonPath>,
}

/// Different shares per row and link.
const MOST_SHARES: usize = 16;

fn filter(p: Option<&String>, vars: &Vars) -> Option<Option<Regex>> {
    // Escape the value, it is data and not part of the pattern.
    p.map_or(Some(None), |p| {
        let filled = vars.fill(p, |v| regex::escape(v).into())?;
        pattern(&filled).map(Some)
    })
}

fn optional(p: Option<&String>) -> Option<Option<JsonPath>> {
    p.map_or(Some(None), |p| path(p).map(Some))
}

impl<'a> Ready<'a> {
    fn new(rule: &'a MappingRule, vars: &Vars) -> Option<Self> {
        Some(Self {
            rule,
            value: path(&rule.value)?,
            keep: filter(rule.keep_matching.as_ref(), vars)?,
            skip: filter(rule.skip_matching.as_ref(), vars)?,
            number: match &rule.official {
                Some(o) => Some((o, path(&o.number)?)),
                None => None,
            },
            percent: match &rule.percent {
                Some(p) => Some((p, path(&p.value)?)),
                None => None,
            },
            from: optional(rule.valid_from.as_ref())?,
            to: optional(rule.valid_to.as_ref())?,
        })
    }

    fn values(&self, row: &Value) -> Vec<String> {
        let keep = |v: &String| {
            !v.is_empty()
                && self.keep.as_ref().is_none_or(|k| k.is_match(v))
                && self.skip.as_ref().is_none_or(|s| !s.is_match(v))
        };
        let found = match &self.rule.join {
            Some(between) => {
                let mut parts = texts_and_lists(&self.value, row);
                parts.retain(|p| !p.trim().is_empty());
                if parts.is_empty() {
                    parts
                } else {
                    vec![parts.join(between)]
                }
            }
            None => texts(&self.value, row),
        };
        let changed = change::apply(&self.rule.change, found);
        changed.into_iter().filter(keep).collect()
    }

    /// Shares stated for a link, or a single `None`. Invalid ones are ignored and the link is kept. Capped,
    /// since replies are untrusted.
    fn shares(&self, row: &Value) -> Vec<Option<Share>> {
        let mut all = Vec::new();
        if let Some((rule, p)) = &self.percent {
            for text in change::apply(&rule.change, texts(p, row)) {
                let share = Share::parse(&text);
                if share.is_some() && !all.contains(&share) {
                    all.push(share);
                }
                if all.len() == MOST_SHARES {
                    break;
                }
            }
        }
        if all.is_empty() { vec![None] } else { all }
    }

    fn period(&self, row: &Value) -> Period {
        let first = |p: &Option<JsonPath>| texts(p.as_ref()?, row).iter().find_map(|t| date::stated(t));
        let period = Period::new(first(&self.from), first(&self.to));
        // Ignore periods that end before they start.
        if period.is_valid() {
            period
        } else {
            Period::default()
        }
    }
}

/// Identities for people and companies without a number.
///
/// Namesakes in one reply may be different people, so each gets its own identity. It is derived from the
/// source and the input, so repeated lookups give the same entities.
pub(crate) struct Nameless {
    scope: String,
    seen: HashMap<(EntityType, String), usize>,
}

impl Nameless {
    pub fn new(source: &str, input: &Entity) -> Self {
        let mut hash = Sha256::new();
        for part in [source, input.kind().as_str(), input.value()] {
            hash.update((part.len() as u64).to_le_bytes());
            hash.update(part);
        }
        let hash = hash.finalize();
        Self {
            scope: hash.iter().take(12).map(|b| format!("{b:02x}")).collect(),
            seen: HashMap::new(),
        }
    }

    pub fn entity(&mut self, kind: EntityType, name: &str) -> Option<Entity> {
        let count = self
            .seen
            .entry((kind.clone(), osint_model::fold(name)))
            .or_default();
        *count += 1;
        Entity::named(kind, name, Identity::Within(&format!("{}-{count}", self.scope))).ok()
    }
}

#[derive(Debug, Default)]
pub(crate) struct Read {
    pub found: Vec<Finding>,
    pub rows: usize,
    /// Entities created by whole-reply rules, by id. Rules of later requests can refer to them.
    pub made: BTreeMap<String, Vec<Entity>>,
}

/// Applies all rules to a reply. Values that don't fit their type are skipped.
///
/// `None` for malformed rules, which validation should have caught.
pub(crate) fn read(
    rules: &[MappingRule],
    request: &str,
    reply: &Value,
    input: &Entity,
    vars: &Vars,
    source: &str,
) -> Option<Read> {
    let mine = |r: &&MappingRule| r.request.as_deref().is_none_or(|id| id == request);
    // Group rules by row path and process row by row, so that truncated results contain complete rows.
    let mut groups: Vec<(&str, Vec<Ready<'_>>)> = Vec::new();
    for rule in rules.iter().filter(mine) {
        let ready = Ready::new(rule, vars)?;
        match groups.iter_mut().find(|(each, _)| *each == rule.each) {
            Some((_, group)) => group.push(ready),
            None => groups.push((&rule.each, vec![ready])),
        }
    }
    let mut nameless = Nameless::new(source, input);
    let mut out = Vec::new();
    let mut known: HashSet<Finding> = HashSet::new();
    let mut rows = 0;
    let mut kept = BTreeMap::new();
    for (each, group) in &groups {
        for row in path(each)?.query(reply).all() {
            // `$` isn't a row: it exists on an empty page too.
            rows += usize::from(*each != "$");
            let mut made: HashMap<&str, Vec<Entity>> = HashMap::new();
            for r in group {
                for finding in one(r, row, input, vars, &mut made, &mut nameless) {
                    if known.insert(finding.clone()) {
                        out.push(finding);
                    }
                }
            }
            if *each == "$" {
                kept.extend(made.into_iter().map(|(id, all)| (id.to_owned(), all)));
            }
        }
    }
    let rows = if groups.iter().all(|(each, _)| *each == "$") {
        out.len()
    } else {
        rows
    };
    Some(Read {
        found: out,
        rows,
        made: kept,
    })
}

fn one<'a>(
    r: &Ready<'a>,
    row: &Value,
    input: &Entity,
    vars: &Vars,
    made: &mut HashMap<&'a str, Vec<Entity>>,
    nameless: &mut Nameless,
) -> Vec<Finding> {
    let starts = match r.rule.from.as_deref() {
        Some(id) => made.get(id).cloned().unwrap_or_else(|| vars.made(id).to_vec()),
        None => vec![input.clone()],
    };
    let period = r.period(row);
    let finding = |found| Finding {
        period,
        verdict: r.rule.verdict,
        ..Finding::new(found, r.rule.confidence)
    };
    let mut out = Vec::new();
    for value in r.values(row) {
        if let Some(name) = &r.rule.property {
            let Some(p) = Property::new(name, &value) else {
                continue;
            };
            out.extend(
                starts
                    .iter()
                    .map(|e| finding(Found::Property(e.clone(), p.clone()))),
            );
            continue;
        }
        let Some(kind) = r.rule.kind.clone() else { continue };
        let number = r.number.as_ref().and_then(|(o, p)| {
            let number = change::apply(&o.change, texts(p, row))
                .into_iter()
                .find(|n| !n.trim().is_empty())?;
            Some((o.register.as_str(), number))
        });
        let entity = match number {
            Some((register, number)) => {
                let identity = Identity::Official {
                    register,
                    number: &number,
                };
                Entity::named(kind, &value, identity).ok()
            }
            None if kind.needs_identity() => nameless.entity(kind, &value),
            None => Entity::new(kind, &value).ok(),
        };
        let Some(mut entity) = entity else { continue };
        if vars.is_asked(&entity) {
            entity = input.clone();
        }
        if let Some(id) = &r.rule.id {
            made.entry(id).or_default().push(entity.clone());
        }
        let Some(relation) = r.rule.relation.as_ref().filter(|r| !r.trim().is_empty()) else {
            out.push(finding(Found::Entity(entity)));
            continue;
        };
        for start in &starts {
            if start.kind() == entity.kind() && start.value() == entity.value() {
                continue; // subject equals the input
            }
            let (from, to) = if r.rule.reverse {
                (entity.clone(), start.clone())
            } else {
                (start.clone(), entity.clone())
            };
            out.extend(r.shares(row).into_iter().map(|share| {
                finding(Found::Link {
                    from: from.clone(),
                    to: to.clone(),
                    relation: relation.clone(),
                    share,
                })
            }));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed test should stop")]

    use super::*;
    use crate::check::check;
    use osint_model::SourceRecord;
    use proptest::{collection, option, prelude::*, sample::select};
    use serde_json::json;
    use std::collections::BTreeMap;

    /// Paths, patterns and names, some of them invalid.
    fn path_text() -> impl Strategy<Value = String> {
        select(vec![
            "$",
            "$[*]",
            "$.a",
            "$.a[*]",
            "$..b",
            "$[?@.a=='x']",
            "$.a[-1]",
            "$[1:3]",
            "$..*",
            "$['a','b']",
            "$[",
            "",
            "a",
            "$..a..b..c",
            "$[?$.a]",
            "$[?length(@.a)>1]",
            "$[?match(@.a, '.*')]",
        ])
        .prop_map(str::to_owned)
    }

    fn change() -> impl Strategy<Value = Value> {
        select(vec![
            json!("lowercase"),
            json!("trim"),
            json!("trim_dot"),
            json!("strip_wildcard"),
            json!("strip_www"),
            json!("split_lines"),
            json!("date"),
            json!({"split": ","}),
            json!({"split": ""}),
            json!({"extract": "(x)?a"}),
            json!({"extract": "("}),
            json!({"default": "a.example"}),
            json!({"replace": {"find": "", "with": "$1$0x"}}),
        ])
    }

    fn rule() -> impl Strategy<Value = Value> {
        let kinds = vec![
            "domain",
            "ip",
            "company",
            "person",
            "email",
            "url",
            "certificate",
            "my_type",
        ];
        let names = || option::of(select(vec!["one", "two", "resolves_to", ""]));
        let what = (
            path_text(),
            path_text(),
            collection::vec(change(), 0..3),
            option::of(select(kinds)),
        );
        let how = (names(), names(), names(), names(), any::<bool>());
        let more = (
            option::of(select(vec![
                "{{input.value}}$",
                "(",
                "[{{input.value}}]",
                "a{1000}{1000}",
                ".",
            ])),
            option::of(path_text()),
            option::of(path_text()),
        );
        (what, how, more).prop_map(|(a, b, c)| {
            let mut r = json!({"each": a.0, "value": a.1, "change": a.2, "reverse": b.4});
            let mut put = |name: &str, v: Option<Value>| {
                if let Some(v) = v {
                    r[name] = v;
                }
            };
            put("type", a.3.map(Value::from));
            put("id", b.0.map(Value::from));
            put("from", b.1.map(Value::from));
            put("relation", b.2.map(Value::from));
            put("property", b.3.map(Value::from));
            put("keep_matching", c.0.map(Value::from));
            put("skip_matching", c.0.map(Value::from));
            put("join", b.1.map(Value::from));
            put("valid_from", c.1.clone().map(Value::from));
            put("valid_to", c.2.map(Value::from));
            put("percent", c.1.clone().map(|p| json!({"value": p, "change": ["trim"]})));
            put("official", c.1.map(|p| json!({"register": "lei", "number": p, "change": ["trim", {"extract": "^0*(\\w+)$"}]})));
            r
        })
    }

    fn reply() -> impl Strategy<Value = Value> {
        let leaf = prop_oneof![
            Just(Value::Null),
            any::<bool>().prop_map(Value::from),
            any::<i64>().prop_map(Value::from),
            select(vec![
                "x",
                "a.example",
                "b.example",
                "192.0.2.1",
                "2024-01-31",
                "a,b\nc",
                "",
                "::1",
                "a@b.example"
            ])
            .prop_map(Value::from),
            "\\PC{0,8}".prop_map(Value::from),
        ];
        leaf.prop_recursive(4, 40, 6, |inner| {
            prop_oneof![
                collection::vec(inner.clone(), 0..6).prop_map(Value::from),
                collection::btree_map(select(vec!["a", "b", "c"]), inner, 0..4).prop_map(|m| json!(m)),
            ]
        })
    }

    /// Mostly valid rules, otherwise the property is trivial.
    fn good_rule() -> impl Strategy<Value = Value> {
        rule().prop_map(|mut r| {
            let o = r.as_object_mut().unwrap();
            for (field, wrong) in [("from", true), ("id", false)] {
                if wrong || o.get(field).is_some_and(|v| v == "") {
                    o.remove(field);
                }
            }
            if o.get("property").is_some_and(|p| p != "") {
                o.retain(|k, _| {
                    !["type", "relation", "id", "official", "reverse", "percent"].contains(&k.as_str())
                });
            } else {
                o.remove("property");
                o.insert("relation".to_owned(), "related_to".into());
                o.entry("type").or_insert("domain".into());
                if !["company", "person"].contains(&o["type"].as_str().unwrap()) {
                    o.remove("official");
                }
            }
            r
        })
    }

    fn record(rules: &[Value]) -> SourceRecord {
        serde_json::from_value(json!({
            "name": "a", "kind": "http", "input": {"types": ["domain"]},
            "requests": [{"id": "main", "url": "https://one.example/"}],
            "mapping": rules,
        }))
        .unwrap()
    }

    thread_local!(static ACCEPTED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) });

    fn holds(r: &SourceRecord, reply: &Value) -> Result<(), TestCaseError> {
        let flaws = check(r);
        let input = Entity::new(EntityType::DOMAIN, "a.example").unwrap();
        let vars = Vars::of(&r.input, &input, &BTreeMap::new()).unwrap();
        let read = || read(&r.mapping, "main", reply, &input, &vars, "s");
        let found = read().map(|r| r.found);
        if flaws.is_empty() {
            ACCEPTED.set(ACCEPTED.get() + 1);
            prop_assert!(found.is_some(), "the check accepted a rule that cannot run");
        }
        let unique: HashSet<_> = found.iter().flatten().collect();
        prop_assert_eq!(unique.len(), found.as_ref().map_or(0, Vec::len));
        prop_assert!(found.iter().flatten().all(|f| f.period.is_valid()));
        prop_assert_eq!(read().map(|r| r.found), found, "the same lookup finds the same");
        Ok(())
    }

    #[test]
    fn shares_are_read_as_stated_and_never_without_end() {
        let rule = json!({"each": "$[*]", "value": "$.name", "type": "username", "relation": "owned_by",
            "percent": {"value": "$.held[*]", "change": ["trim"]}});
        let r = record(&[rule]);
        assert!(check(&r).is_empty());
        let shares = |held: Value| -> Vec<Option<String>> {
            let input = Entity::new(EntityType::DOMAIN, "a.example").unwrap();
            let vars = Vars::of(&r.input, &input, &BTreeMap::new()).unwrap();
            let reply = json!([{"name": "holder", "held": held}]);
            let found = read(&r.mapping, "main", &reply, &input, &vars, "s")
                .unwrap()
                .found;
            let links = found.into_iter().filter_map(|f| match f.found {
                Found::Link { share, .. } => Some(share.map(|s| s.to_string())),
                _ => None,
            });
            links.collect()
        };
        let some = |list: &[&str]| -> Vec<_> { list.iter().map(|s| Some((*s).to_owned())).collect() };
        assert_eq!(
            shares(json!([" 25 - 50 % ", 12.5, "12,50", "votes"])),
            some(&["25-50", "12.5"])
        );
        // The link is kept without a share.
        for nothing in [json!([]), json!(["all of it", 101, -1, null])] {
            assert_eq!(shares(nothing), [None]);
        }
        let flood: Vec<f64> = (1..300_000).map(|n| f64::from(n) / 10_000.0).collect();
        assert_eq!(shares(json!(flood)).len(), MOST_SHARES);
    }

    #[test]
    fn what_the_check_accepts_can_run_on_any_reply() {
        // Identities are counted per runner.
        let runner = proptest::test_runner::TestRunner::default;
        let mixed = (collection::vec(rule(), 0..4), reply());
        runner()
            .run(&mixed, |(rules, reply)| holds(&record(&rules), &reply))
            .unwrap();
        ACCEPTED.set(0);
        let good = (collection::vec(good_rule(), 1..3), reply());
        runner()
            .run(&good, |(rules, reply)| holds(&record(&rules), &reply))
            .unwrap();
        assert!(
            ACCEPTED.get() > 20,
            "only {} records were accepted",
            ACCEPTED.get()
        );
    }
}
