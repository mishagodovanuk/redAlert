//! List sources. The list is downloaded and searched locally, so nobody sees the lookups.

use crate::{
    format,
    http::{HttpRunner, fill},
    mapping, parts,
    path::{path, texts},
    template::Vars,
};
use osint_engine::{
    Context, Http, ListEntry, ListInfo, ListStore, Pending, Reply, Runner, SourceError,
    names::{Alike, Known, Names, Why, country, readable},
};
use osint_model::{
    Confidence, Entity, ListCompare, ListRules, NameMeans, NameRule, Problem, ReplyFormat, SourceRecord,
};
use serde_json::{Value, json};
use serde_json_path::JsonPath;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fmt::Write,
    sync::{Arc, Mutex, PoisonError},
};
use tokio::task::spawn_blocking;

/// Back-off after a failed download, so that queued lookups don't each wait for it.
const WAIT: i64 = 60_000;
/// "Fresh" lookups only download the list if it is older than this.
const RECENT: i64 = 600_000;
const HELD: usize = 8;

struct Searchable {
    info: ListInfo,
    known: Vec<Known>,
    names: Names,
    values: HashMap<String, Vec<usize>>,
}

/// Shared by all list sources.
pub(crate) struct Lists {
    store: Arc<dyn ListStore>,
    /// Serialises downloads, so parallel lookups share one.
    loading: tokio::sync::Mutex<()>,
    ready: Mutex<HashMap<String, Arc<Searchable>>>,
    failed: Mutex<HashMap<String, (i64, SourceError)>>,
}

impl Lists {
    pub fn new(store: Arc<dyn ListStore>) -> Self {
        Self {
            store,
            loading: tokio::sync::Mutex::default(),
            ready: Mutex::default(),
            failed: Mutex::default(),
        }
    }

    pub fn forget(&self, source: &str) {
        for owner in [source.to_owned(), tried(source)] {
            // Leftovers only take up space.
            drop(self.store.forget(&owner));
        }
    }
}

/// Owner for test runs, so they never replace the saved list.
fn tried(source: &str) -> String {
    format!("?{source}")
}

pub(crate) struct ListRunner {
    http: HttpRunner,
    record: Arc<SourceRecord>,
    lists: Arc<Lists>,
    mark: String,
}

fn broken(what: &str) -> SourceError {
    SourceError::with(Problem::BadReply, what)
}

/// Hash of the address and all parsing rules.
fn mark(r: &SourceRecord) -> String {
    let all = json!([r.requests, r.auth, r.response, r.list, r.input.types]);
    let mut out = String::new();
    for b in Sha256::digest(all.to_string()) {
        let _ = write!(out, "{b:02x}");
    }
    out
}

struct ReadyName<'a> {
    rule: &'a NameRule,
    each: JsonPath,
    value: JsonPath,
}

/// List rules with parsed paths.
struct Reading<'a> {
    rules: &'a ListRules,
    record: &'a SourceRecord,
    names: Vec<ReadyName<'a>>,
    about: Option<JsonPath>,
    born: Option<JsonPath>,
    country: Option<JsonPath>,
}

fn optional(p: Option<&String>) -> Option<Option<JsonPath>> {
    p.map_or(Some(None), |p| path(p).map(Some))
}

impl<'a> Reading<'a> {
    fn new(record: &'a SourceRecord) -> Option<Self> {
        let rules = record.list.as_ref()?;
        let names = rules.names.iter().map(|rule| {
            Some(ReadyName {
                rule,
                each: path(&rule.each)?,
                value: path(&rule.value)?,
            })
        });
        Some(Self {
            rules,
            record,
            names: names.collect::<Option<_>>()?,
            about: optional(rules.about.as_ref())?,
            born: optional(rules.born.as_ref())?,
            country: optional(rules.country.as_ref())?,
        })
    }

    /// Searchable names of an entry. `None` if its kind isn't mapped.
    fn known(&self, place: &str, entry: &Value) -> Option<Known> {
        let kind = if self.rules.types.is_empty() {
            None
        } else {
            let about = match &self.about {
                Some(p) => texts(p, entry).into_iter().next()?,
                None => place.to_owned(),
            };
            Some(self.rules.types.get(about.trim())?.clone())
        };
        let mut names: Vec<(NameMeans, String)> = Vec::new();
        for n in &self.names {
            for named in n.each.query(entry).all() {
                let mut found = texts(&n.value, named);
                found.retain(|t| !t.trim().is_empty());
                if let Some(between) = n.rule.join.as_ref().filter(|_| !found.is_empty()) {
                    found = vec![found.join(between)];
                }
                for name in found {
                    let name = osint_model::tidy(&name);
                    if !name.is_empty() && !names.iter().any(|(_, n)| *n == name) {
                        names.push((n.rule.means, name));
                    }
                }
            }
        }
        let all = |p: &Option<JsonPath>| {
            let mut all = p.as_ref().map(|p| texts(p, entry)).unwrap_or_default();
            all.retain(|t| !t.trim().is_empty());
            all.sort_unstable();
            all.dedup();
            all
        };
        Some(Known {
            kind,
            names,
            born: all(&self.born),
            countries: all(&self.country),
        })
    }

    /// Parses a list, passes on its entries and returns its date.
    fn read(
        &self,
        body: &[u8],
        take: &mut dyn FnMut(ListEntry) -> Result<(), SourceError>,
    ) -> Result<Option<String>, SourceError> {
        let (mut entries, mut named) = (0_u32, false);
        let mut each = |place: &str, entry: Value| {
            let Some(known) = self.known(place, &entry) else {
                return Ok(());
            };
            entries += 1;
            named |= !known.names.is_empty();
            let body = entry.to_string();
            take(ListEntry { known, body })
        };
        let head = parts::read(&self.record.response, &self.rules.entries, body, &mut each)?;
        // An empty list is most likely an error. Keep the old one.
        if entries == 0 {
            return Err(broken("list.entries"));
        }
        if !named {
            return Err(broken("list.names"));
        }
        let dated = optional(self.rules.dated.as_ref()).flatten();
        Ok(dated.and_then(|p| texts(&p, &head).into_iter().find(|t| !t.trim().is_empty())))
    }
}

/// Normalised value for comparison, lower case if it can't be normalised.
fn plain(record: &SourceRecord, value: &str) -> Vec<String> {
    let types = record.input.types.iter().filter(|t| !t.needs_identity());
    let known = types.filter_map(|t| Entity::new(t.clone(), value).ok());
    let mut all: Vec<String> = known.map(|e| e.value().to_lowercase()).collect();
    all.push(value.to_lowercase());
    all.sort_unstable();
    all.dedup();
    all
}

/// Match explanation, translated by the UI: percent, reasons, both names.
fn reason(m: &Alike) -> String {
    let why: Vec<&str> = m.why.iter().map(|w| w.code()).collect();
    format!("{} | {} | {} = {}", m.score, why.join(", "), m.searched, m.name)
}

/// The searched name first, then the others the case has for it, the surest ones first.
fn names_of(searched: &str, context: &Context) -> Vec<(NameMeans, String)> {
    let mut others = context.said_surely("name");
    others.extend(context.said_surely("other_name"));
    others.sort_by_key(|(_, sure)| std::cmp::Reverse(*sure));
    let mut all = vec![(NameMeans::Name, searched.to_owned())];
    for (name, sure) in others {
        if !all.iter().any(|(_, n)| *n == name) {
            let means = if sure == Confidence::Possible {
                NameMeans::WeakAlias
            } else {
                NameMeans::Alias
            };
            all.push((means, name));
        }
    }
    all
}

fn day(moment: i64) -> String {
    osint_engine::date::day(&moment.to_string()).unwrap_or_default()
}

const fn means(m: NameMeans) -> &'static str {
    match m {
        NameMeans::Name => "name",
        NameMeans::Alias => "alias",
        NameMeans::WeakAlias => "weak_alias",
    }
}

impl ListRunner {
    pub fn new(http: Arc<dyn Http>, record: Arc<SourceRecord>, lists: Arc<Lists>) -> Self {
        Self {
            http: HttpRunner::new(http, Arc::clone(&record)),
            mark: mark(&record),
            record,
            lists,
        }
    }

    fn saved(&self) -> Result<Option<ListInfo>, SourceError> {
        self.lists.store.info(&self.mark)
    }

    /// Current list, downloading it if it is outdated. Falls back to the old one and reports the problem.
    async fn current(&self, context: &Context) -> Result<Option<SourceError>, SourceError> {
        let keep = i64::from(self.record.limits.keep_hours) * 3_600_000;
        let good = |saved: Option<&ListInfo>| {
            let age = saved.map(|i| context.now() - i.fetched_at);
            let again = context.is_fresh() && !context.is_test();
            age.is_some_and(|a| (0..keep).contains(&a) && !(again && a > RECENT))
        };
        if good(self.saved()?.as_ref()) {
            return Ok(None);
        }
        let _turn = self.lists.loading.lock().await;
        let saved = self.saved()?;
        if good(saved.as_ref()) {
            return Ok(None); // updated by another lookup meanwhile
        }
        let failed = |e: SourceError| if saved.is_some() { Ok(Some(e)) } else { Err(e) };
        let before = {
            let all = self.lists.failed.lock().unwrap_or_else(PoisonError::into_inner);
            all.get(&self.mark).cloned()
        };
        let before_failed = before.is_some();
        if let Some((at, e)) = before
            && !context.is_test()
            && (0..WAIT).contains(&(context.now() - at))
        {
            return failed(e);
        }
        // The cached reply may have been the broken one.
        let anew = before_failed && !context.is_test();
        match self.download(context, anew).await {
            Ok(()) => Ok(None),
            Err(e) => failed(e),
        }
    }

    /// Downloads, parses and replaces the list.
    async fn download(&self, context: &Context, fresh: bool) -> Result<(), SourceError> {
        let result = self.replace(context, fresh).await;
        let mut failed = self.lists.failed.lock().unwrap_or_else(PoisonError::into_inner);
        match &result {
            Ok(()) => failed.remove(&self.mark),
            Err(e) => failed.insert(self.mark.clone(), (context.now(), e.clone())),
        };
        result
    }

    async fn replace(&self, context: &Context, fresh: bool) -> Result<(), SourceError> {
        let q = self.record.requests.first().ok_or(Problem::NotAccepted)?;
        let local = context.local_addresses().await;
        let filled = fill(q, &Vars::default())?;
        let wanted = Sha256::digest(json!([q, self.record.auth]).to_string());
        let wanted: String = wanted.iter().fold(String::new(), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        });
        let reply = context
            .download(&wanted, fresh, || self.http.send(&filled, context, &local))
            .await?;
        let (record, lists, mark) = (
            Arc::clone(&self.record),
            Arc::clone(&self.lists),
            self.mark.clone(),
        );
        let id = context.source_id();
        let owner = if context.is_test() {
            tried(id)
        } else {
            id.to_owned()
        };
        let work = move || {
            let reading = Reading::new(&record).ok_or(Problem::NotAccepted)?;
            lists.store.replace(&mark, &owner, reply.fetched_at, &mut |take| {
                reading.read(&reply.body, take)
            })
        };
        spawn_blocking(work).await.map_err(|_| broken("list"))?.map(drop)
    }

    /// Prepared search index. Building it takes longer than searching.
    async fn searchable(&self) -> Result<Arc<Searchable>, SourceError> {
        let (lists, mark, record) = (
            Arc::clone(&self.lists),
            self.mark.clone(),
            Arc::clone(&self.record),
        );
        let work = move || {
            let info = lists.store.info(&mark)?;
            let held = || lists.ready.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(s) = held().get(&mark).filter(|s| Some(&s.info) == info.as_ref()) {
                return Ok(Arc::clone(s));
            }
            let (info, known) = lists
                .store
                .known(&mark)?
                .ok_or_else(|| SourceError::with(Problem::NotSaved, "list"))?;
            let by_value = record
                .list
                .as_ref()
                .is_some_and(|l| l.compare == ListCompare::Value);
            let mut values: HashMap<String, Vec<usize>> = HashMap::new();
            if by_value {
                for (at, k) in known.iter().enumerate() {
                    for v in k.names.iter().flat_map(|(_, n)| plain(&record, n)) {
                        let places = values.entry(v).or_default();
                        if places.last() != Some(&at) {
                            places.push(at);
                        }
                    }
                }
            }
            let made = Arc::new(Searchable {
                names: Names::new(if by_value { &[] } else { known.as_slice() }),
                info,
                known,
                values,
            });
            let mut held = held();
            if held.len() >= HELD {
                held.clear();
            }
            held.insert(mark, Arc::clone(&made));
            Ok(made)
        };
        spawn_blocking(work).await.map_err(|_| broken("list"))?
    }

    async fn look_up(&self, input: &Entity, context: &Context) -> Result<(), SourceError> {
        let vars = Vars::of(&self.record.input, input, context.params())?;
        let old = self.current(context).await?;
        // The list may be replaced between the two steps. Retry once.
        let (reply, info) = match self.search(input, &vars, context).await {
            Err(e) if e.problem == Problem::NotSaved => self.search(input, &vars, context).await?,
            other => other?,
        };
        let id = self.record.requests.first().map_or("", |q| q.id.as_str());
        let reply = Arc::new(reply);
        let body = reply.to_string().into_bytes();
        context.show(id, &self.record.name, None, &body);
        context.show_data(id, || format::sample(&reply, &mut 3000));
        let kept = Reply {
            body: body.into(),
            fetched_at: info.fetched_at,
        };
        let source = context.source_id();
        let findings = mapping::read(&self.record.mapping, id, &reply, input, &vars, source);
        let read = findings.ok_or_else(|| broken("mapping"))?;
        context.found(read.found, Some(&kept)).await?;
        let by_name = self
            .record
            .list
            .as_ref()
            .is_some_and(|l| l.compare == ListCompare::Name);
        let names = names_of(vars.value(), context);
        // A name that is only possible is no replacement.
        let sure = names.iter().filter(|(m, _)| *m != NameMeans::WeakAlias);
        if by_name && !sure.into_iter().any(|(_, n)| readable(n)) {
            return Err(Problem::NameNotRead.into());
        }
        old.map_or(Ok(()), |_| {
            Err(SourceError::with(Problem::OldList, day(info.fetched_at)))
        })
    }

    /// Returns matching entries with the reason for the match.
    async fn search(
        &self,
        input: &Entity,
        vars: &Vars,
        context: &Context,
    ) -> Result<(Value, ListInfo), SourceError> {
        let list = self.searchable().await?;
        let who = Known {
            kind: Some(input.kind().clone()),
            names: names_of(vars.value(), context),
            born: context.said("born"),
            countries: context.said("country"),
        };
        let (store, mark, record) = (
            Arc::clone(&self.lists.store),
            self.mark.clone(),
            Arc::clone(&self.record),
        );
        let work = move || {
            let rules = record.list.as_ref().ok_or(Problem::NotAccepted)?;
            let name = who.names.first().map_or("", |(_, n)| n.as_str());
            let others: Vec<&str> = who.names.iter().skip(1).map(|(_, n)| n.as_str()).collect();
            let mut found = match rules.compare {
                ListCompare::Name => list.names.search(&who, rules.least),
                ListCompare::Value => {
                    let mut at: Vec<usize> = plain(&record, name)
                        .iter()
                        .filter_map(|v| list.values.get(v))
                        .flatten()
                        .copied()
                        .collect();
                    at.sort_unstable();
                    at.dedup();
                    let same = |at| Alike {
                        at,
                        searched: name.to_owned(),
                        name: name.to_owned(),
                        means: NameMeans::Name,
                        score: 100,
                        why: vec![Why::SameValue],
                    };
                    at.into_iter().map(same).collect()
                }
            };
            // One extra, to detect truncated results.
            found.truncate(record.limits.results as usize + 1);
            let at: Vec<usize> = found.iter().map(|f| f.at).collect();
            let bodies = store.bodies(&mark, list.info.fetched_at, &at)?;
            let mut entries = Vec::with_capacity(found.len());
            for (m, body) in found.iter().zip(bodies) {
                let known = list.known.get(m.at).ok_or_else(|| broken("list"))?;
                let entry: Value = serde_json::from_str(&body).map_err(|_| broken("list"))?;
                let names = known.names.iter();
                let names = names.map(|(m, n)| json!({ "name": n, "means": means(*m) }));
                let mut countries: Vec<&str> = known.countries.iter().filter_map(|c| country(c)).collect();
                countries.sort_unstable();
                countries.dedup();
                entries.push(json!({
                    "type": known.kind.as_ref().map(osint_model::EntityType::as_str),
                    "name": known.names.first().map(|(_, n)| n),
                    "names": names.collect::<Vec<_>>(),
                    "born": known.born,
                    "countries": countries,
                    "match": {
                        "searched": m.searched,
                        "name": m.name,
                        "means": means(m.means),
                        "score": m.score,
                        "why": m.why,
                        "text": reason(m),
                    },
                    "entry": entry,
                }));
            }
            let reply = json!({
                "list": {
                    "dated": list.info.dated,
                    "downloaded": day(list.info.fetched_at),
                    "entries": list.info.entries,
                },
                "searched": { "name": name, "names": others, "born": who.born, "countries": who.countries },
                "entries": entries,
            });
            Ok((reply, list.info.clone()))
        };
        spawn_blocking(work).await.map_err(|_| broken("list"))?
    }
}

impl Runner for ListRunner {
    fn run<'a>(&'a self, input: &'a Entity, context: &'a Context) -> Pending<'a, Result<(), SourceError>> {
        Box::pin(self.look_up(input, context))
    }

    fn list(&self) -> Result<Option<Option<ListInfo>>, SourceError> {
        self.saved().map(Some)
    }

    fn update_list<'a>(&'a self, context: &'a Context) -> Pending<'a, Result<(), SourceError>> {
        Box::pin(async {
            let _turn = self.lists.loading.lock().await;
            self.download(context, true).await
        })
    }
}

/// Formats that can be streamed.
pub(crate) const fn can_read(f: ReplyFormat) -> bool {
    !matches!(f, ReplyFormat::Html)
}

/// Parses a list without saving it, for tests and fuzzing.
#[cfg(any(test, fuzzing))]
pub(crate) fn read_all(
    record: &SourceRecord,
    body: &[u8],
) -> Result<(Option<String>, Vec<ListEntry>), SourceError> {
    let mut all = Vec::new();
    let reading = Reading::new(record).ok_or(Problem::NotAccepted)?;
    let dated = reading.read(body, &mut |e| {
        all.push(e);
        Ok(())
    })?;
    Ok((dated, all))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed test should stop")]

    use super::*;
    use crate::check::check;

    fn record(list: &Value, response: &Value) -> SourceRecord {
        serde_json::from_value(json!({
            "name": "List", "kind": "list", "input": {"types": ["person", "company"]},
            "requests": [{"id": "list", "url": "https://list.example/all"}],
            "response": response, "list": list,
            "mapping": [{"each": "$.entries[*]", "value": "$.name", "type": "person", "relation": "possible_match"}],
        }))
        .unwrap()
    }

    fn xml() -> SourceRecord {
        record(
            &json!({
                "entries": ["l/people/p", "l/firms/f"], "dated": "$.l[0]['@made']",
                "types": {"p": "person", "f": "company"},
                "names": [
                    {"value": "$['first','last'][*]['#text']", "join": " "},
                    {"each": "$.aka[*]", "value": "$['#text']", "means": "alias"},
                ],
                "born": "$.born[*]['#text']",
            }),
            &json!({"format": "xml"}),
        )
    }

    const XML: &str = "<l made='2026-01-02'><note>x</note><people>
        <p><first>Ada</first><last>Muster</last><aka>A. Muster</aka><aka/><born>1970</born></p>
        <p><last>Zrazok</last></p></people><firms><f><last>Beispiel AG</last></f></firms></l>";

    #[test]
    fn entries_are_read_one_by_one() {
        let r = xml();
        assert_eq!(check(&r), []);
        let (dated, all) = read_all(&r, XML.as_bytes()).unwrap();
        assert_eq!(dated.as_deref(), Some("2026-01-02"));
        let names: Vec<_> = all.iter().map(|e| e.known.names.clone()).collect();
        let name = |m, n: &str| (m, n.to_owned());
        assert_eq!(
            names,
            [
                vec![
                    name(NameMeans::Name, "Ada Muster"),
                    name(NameMeans::Alias, "A. Muster")
                ],
                vec![name(NameMeans::Name, "Zrazok")],
                vec![name(NameMeans::Name, "Beispiel AG")],
            ]
        );
        assert_eq!(all[0].known.born, ["1970"]);
        assert_eq!(all[2].known.kind.as_ref().unwrap().as_str(), "company");
        assert!(all[0].body.contains("Muster"));
    }

    #[test]
    fn a_list_that_broke_off_or_is_empty_is_not_used() {
        let r = xml();
        for (n, _) in XML.char_indices().skip(1) {
            assert!(read_all(&r, &XML.as_bytes()[..n]).is_err(), "cut at {n}");
        }
        for (list, what) in [
            ("<l><people/></l>", "list.entries"),
            ("<l><people><p><x>1</x></p></people></l>", "list.names"),
        ] {
            let e = read_all(&r, list.as_bytes()).unwrap_err();
            assert_eq!((e.problem, e.detail.as_deref()), (Problem::BadReply, Some(what)));
        }
    }

    #[test]
    fn json_and_tables_work_the_same_way() {
        let names = json!([{"value": "$.n"}]);
        let deep = record(
            &json!({"entries": ["a/b"], "names": names, "dated": "$.day"}),
            &json!({}),
        );
        let text =
            r#"{"day": 5, "a": [{"b": [{"n": "x"}, {"n": "y"}]}, {"c": 1, "b": {"n": "z"}}], "more": [1]}"#;
        let (dated, all) = read_all(&deep, text.as_bytes()).unwrap();
        assert_eq!(dated.as_deref(), Some("5"));
        let found = |all: &[ListEntry]| -> String {
            let names = all.iter().flat_map(|e| &e.known.names);
            names.map(|(_, n)| n.as_str()).collect()
        };
        assert_eq!(found(&all), "xyz");
        for n in 1..text.len() {
            assert!(read_all(&deep, &text.as_bytes()[..n]).is_err(), "cut at {n}");
        }
        assert!(read_all(&deep, format!("{text} x").as_bytes()).is_err());

        for (response, text) in [
            (json!({}), r#"[{"n": "x"}, {"n": "y"}]"#),
            (
                json!({"format": "json_lines"}),
                "{\"n\": \"x\"}\n\n{\"n\": \"y\"}",
            ),
            (json!({"format": "csv"}), "n,m\nx,1\ny,2\n"),
            (
                json!({"format": "csv", "columns": ["m", "n"]}),
                "# note\n1;x\n2;y\n",
            ),
        ] {
            let r = record(&json!({"names": names}), &response);
            assert_eq!(check(&r), [], "{text}");
            assert_eq!(found(&read_all(&r, text.as_bytes()).unwrap().1), "xy", "{text}");
        }
        let lines = record(&json!({"names": [{"value": "$"}]}), &json!({"format": "text"}));
        assert_eq!(found(&read_all(&lines, b"x\ny\n").unwrap().1), "xy");
    }

    #[test]
    fn what_is_looked_up_never_gets_into_the_request() {
        let mut r = xml();
        r.requests[0].url = "https://list.example/?q={{input.value}}".to_owned();
        assert_eq!(check(&r)[0].field, "requests[0].url");
        let mut r = xml();
        r.requests[0]
            .headers
            .insert("X-Name".to_owned(), "{{input.value}}".to_owned());
        assert_eq!(check(&r)[0].field, "requests[0].headers.X-Name");
        let mut r = xml();
        r.requests[0].choose = true;
        r.requests.push(r.requests[0].clone());
        r.limits.keep_hours = 0;
        r.list.as_mut().unwrap().least = 10;
        r.list.as_mut().unwrap().entries.push("l/people".to_owned());
        let wrong: Vec<String> = check(&r).into_iter().map(|f| f.field).collect();
        for field in [
            "requests",
            "requests[0].choose",
            "limits.keep_hours",
            "list.least",
            "list.entries[0]",
        ] {
            assert!(wrong.iter().any(|w| w == field), "{field}: {wrong:?}");
        }
    }

    #[test]
    fn another_address_or_rule_is_another_list() {
        let (a, mut b) = (xml(), xml());
        b.mapping.clear();
        b.name = "Other".to_owned();
        assert_eq!(mark(&a), mark(&b));
        b.list.as_mut().unwrap().born = None;
        assert_ne!(mark(&a), mark(&b));
        let mut c = xml();
        c.requests[0].url.push('2');
        assert_ne!(mark(&a), mark(&c));
    }
}
