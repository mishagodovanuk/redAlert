//! Sources end to end. Only the network is fake.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed test should stop")]

use osint_api::Api;
use osint_engine::{
    Consent, Dns, DnsAnswer, Engine, Http, HttpReply, HttpRequest, Language, LibraryError, Pending, Ports,
    Problem, ScriptLook, Secret, SecretStore, SourceError, origin,
};
use osint_kinds::AllKinds;
use osint_library::LibraryFile;
use osint_platform::SessionKeys;
use osint_plugins::Scripts;
use osint_store::{CaseFolder, ListFile, ReplyFile};
use serde_json::{Value, json};
use std::{
    fs,
    net::IpAddr,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

#[path = "sources/keys.rs"]
mod keys;
#[path = "sources/lists.rs"]
mod lists;
#[path = "sources/scripts.rs"]
mod scripts;
#[path = "sources/sites.rs"]
mod sites;

const KEY: &str = "K3y/that+must=never&leak 1";

fn fixture(name: &str) -> Vec<u8> {
    fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures")
            .join(name),
    )
    .unwrap()
}

fn ok(body: impl Into<Vec<u8>>) -> HttpReply {
    HttpReply {
        status: 200,
        body: body.into(),
        ..HttpReply::default()
    }
}
fn status(status: u16) -> HttpReply {
    HttpReply {
        status,
        ..HttpReply::default()
    }
}
fn to(status: u16, location: &str) -> HttpReply {
    HttpReply {
        status,
        location: Some(location.to_owned()),
        ..HttpReply::default()
    }
}

/// Responses by URL prefix. Unknown addresses are unreachable.
#[derive(Default)]
struct Net {
    pages: Mutex<Vec<(String, HttpReply)>>,
    asked: Mutex<Vec<HttpRequest>>,
    names: Mutex<Vec<(&'static str, &'static str, &'static str)>>,
    broken: Mutex<Vec<&'static str>>,
    questions: Mutex<Vec<ScriptLook>>,
    says_yes: Mutex<bool>,
    picks: Mutex<Option<PathBuf>>,
}

impl Net {
    fn page(&self, start: &str, reply: HttpReply) {
        self.pages.lock().unwrap().insert(0, (start.to_owned(), reply));
    }
    fn asked(&self) -> Vec<HttpRequest> {
        std::mem::take(&mut self.asked.lock().unwrap())
    }
}

struct Wire(Arc<Net>);

impl Http for Wire {
    fn send(&self, q: HttpRequest) -> Pending<'_, Result<HttpReply, SourceError>> {
        let pages = self.0.pages.lock().unwrap();
        let reply = pages.iter().find(|(start, _)| q.url.starts_with(start));
        let reply = reply.map(|(_, r)| r.clone());
        drop(pages);
        let unknown = SourceError::with(Problem::Unavailable, origin(&q.url).unwrap());
        self.0.asked.lock().unwrap().push(q);
        Box::pin(async move { reply.ok_or(unknown) })
    }
}

impl Consent for Wire {
    fn script<'a>(&'a self, look: &'a ScriptLook, _: Language) -> Pending<'a, bool> {
        self.0.questions.lock().unwrap().push(look.clone());
        let yes = *self.0.says_yes.lock().unwrap();
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            yes
        })
    }

    fn folder(&self, _: Language) -> Pending<'_, Option<PathBuf>> {
        let picked = self.0.picks.lock().unwrap().clone();
        Box::pin(async move { picked })
    }
}

impl Dns for Wire {
    fn query<'a>(
        &'a self,
        _: &'a [IpAddr],
        name: &'a str,
        kind: &'a str,
    ) -> Pending<'a, Result<Vec<DnsAnswer>, SourceError>> {
        Box::pin(async move {
            if self.0.broken.lock().unwrap().contains(&kind) {
                return Err(Problem::Unavailable.into());
            }
            let names = self.0.names.lock().unwrap();
            let mine = names.iter().filter(|(n, k, _)| *n == name && *k == kind);
            Ok(mine
                .map(|(n, k, v)| DnsAnswer {
                    kind: (*k).to_owned(),
                    name: format!("{n}."),
                    value: (*v).to_owned(),
                    priority: (*k == "MX").then_some(10),
                })
                .collect())
        })
    }
}

struct Lab {
    api: Api,
    net: Arc<Net>,
    folder: tempfile::TempDir,
}

impl Lab {
    async fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let net = Arc::new(Net::default());
        let api = open(folder.path(), &net);
        let lab = Self { api, net, folder };
        lab.call("case.create", json!({"name": "a"})).await;
        lab
    }

    async fn try_call(&self, op: &str, args: Value) -> Result<Value, Value> {
        let mut request = json!({"op": op});
        if !args.is_null() {
            request["args"] = args;
        }
        match self.api.call(request).await {
            Ok(r) => Ok(serde_json::to_value(r).unwrap()["data"].take()),
            Err(e) => Err(serde_json::to_value(e).unwrap()),
        }
    }
    async fn call(&self, op: &str, args: Value) -> Value {
        let shown = format!("{op} {args}");
        self.try_call(op, args)
            .await
            .unwrap_or_else(|e| panic!("{shown}: {e}"))
    }
    async fn fails(&self, op: &str, args: Value) -> Value {
        self.try_call(op, args).await.unwrap_err()
    }

    async fn add_entity(&self, kind: &str, value: &str) -> Value {
        let mut entity = json!({"type": kind, "value": value});
        // People and companies need a number: `lei:...`.
        let numbered = matches!(kind, "company" | "person");
        if let Some((register, number)) = value.split_once(':').filter(|_| numbered) {
            entity["official"] = json!({"register": register, "number": number});
        }
        self.call("entity.add", entity).await["entities"][0].clone()
    }

    /// Adds an entity, runs the source and returns the result.
    async fn run(&self, source: &str, kind: &str, value: &str) -> Value {
        let entity = self.add_entity(kind, value).await;
        let args = json!({"source": source, "entity": entity});
        let job = self.call("run.start", args).await;
        self.call("job.wait", json!({"job": job[0]})).await
    }

    /// `from relation to`
    async fn links(&self) -> Vec<String> {
        let entities = self.call("entity.list", json!({})).await;
        let name = |id: &Value| {
            let all = entities.as_array().unwrap();
            let e = all.iter().find(|e| e["id"] == *id).unwrap();
            e["display"].as_str().unwrap().to_owned()
        };
        let links = self.call("link.list", json!({})).await;
        let mut all: Vec<String> = links
            .as_array()
            .unwrap()
            .iter()
            .map(|l| {
                format!(
                    "{} {} {}",
                    name(&l["from"]),
                    l["relation"].as_str().unwrap(),
                    name(&l["to"])
                )
            })
            .collect();
        all.sort();
        all
    }

    /// (relation, start, end) of dated links.
    async fn periods(&self) -> Vec<String> {
        let mut all = Vec::new();
        let links = self.call("link.list", json!({})).await;
        for l in links.as_array().unwrap() {
            let claims = self.call("link.claims", json!({"link": l["id"]})).await;
            for c in claims.as_array().unwrap() {
                let p = &c["period"];
                if !(p["from"].is_null() && p["to"].is_null()) {
                    let relation = l["relation"].as_str().unwrap();
                    let (from, to) = (&p["from"], &p["to"]);
                    let (start, end) = (&p["from_within"], &p["to_within"]);
                    all.push(format!("{relation} {from} {start} {to} {end}"));
                }
            }
        }
        all.sort();
        all
    }

    /// `relation share` of links with a share.
    async fn shares(&self) -> Vec<String> {
        let mut all = Vec::new();
        let links = self.call("link.list", json!({})).await;
        for l in links.as_array().unwrap() {
            let claims = self.call("link.claims", json!({"link": l["id"]})).await;
            for c in claims
                .as_array()
                .unwrap()
                .iter()
                .filter(|c| c["property"] == "share")
            {
                all.push(format!(
                    "{} {}",
                    l["relation"].as_str().unwrap(),
                    c["value"].as_str().unwrap()
                ));
            }
        }
        all.sort();
        all
    }

    /// Properties as `name=value`.
    async fn properties(&self, value: &str) -> Vec<String> {
        let entities = self.call("entity.list", json!({})).await;
        let all = entities.as_array().unwrap();
        // People and companies without a number are found by name.
        let by = |field: &str| all.iter().find(|e| e[field] == value);
        let id = by("value").or_else(|| by("display")).unwrap()["id"].clone();
        let entity = self.call("entity.get", json!({"entity": id})).await;
        let claims = entity["claims"].as_array().unwrap().iter();
        let mut all: Vec<String> = claims
            .filter_map(|c| Some(format!("{}={}", c["property"].as_str()?, c["value"].as_str()?)))
            .collect();
        all.sort();
        all
    }

    async fn add(&self, record: Value) -> String {
        let added = self.call("source.add", json!({"record": record})).await;
        added["row"]["id"].as_str().unwrap().to_owned()
    }

    /// Adds the credential a source needs, for its own hosts.
    async fn give_key(&self, source: &str) {
        let record = self.record(source).await;
        let auth = &record["auth"];
        if auth.is_null() || auth["optional"] == true {
            return;
        }
        let mut hosts: Vec<String> = record["requests"]
            .as_array()
            .unwrap()
            .iter()
            .map(|q| origin(q["url"].as_str().unwrap()).unwrap())
            .collect();
        hosts.dedup();
        let args = json!({"name": auth["credential"], "secret": KEY, "hosts": hosts});
        self.call("credential.add", args).await;
    }

    async fn record(&self, source: &str) -> Value {
        self.call("source.get", json!({"source": source})).await["record"].take()
    }
}

/// Keychain that can be told to fail.
#[derive(Default)]
struct Locked(SessionKeys, std::sync::atomic::AtomicBool);

impl SecretStore for Locked {
    fn get(&self, id: &str) -> Result<Option<Secret>, LibraryError> {
        self.0.get(id)
    }
    fn set(&self, id: &str, s: &Secret) -> Result<(), LibraryError> {
        if self.1.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(LibraryError::Storage("locked".into()));
        }
        self.0.set(id, s)
    }
    fn delete(&self, id: &str) -> Result<(), LibraryError> {
        self.0.delete(id)
    }
    fn is_lasting(&self) -> bool {
        true
    }
}

#[test]
fn an_old_key_is_not_paired_with_new_addresses() {
    let folder = tempfile::tempdir().unwrap();
    let keys = Arc::new(Locked::default());
    let engine = Engine::new(Ports {
        library: Some(Arc::new(
            LibraryFile::open(&folder.path().join("library.sqlite")).unwrap(),
        )),
        secrets: Some(Arc::clone(&keys) as Arc<dyn SecretStore>),
        ..Ports::default()
    });
    let secret = |s: &str| Secret::new(s.to_owned());
    let old = ["https://old.example".to_owned()];
    let id = engine.add_credential("Mine", &secret("first-key"), &old).unwrap();
    keys.1.store(true, std::sync::atomic::Ordering::Relaxed);
    let new = ["https://new.example".to_owned()];
    assert!(
        engine
            .update_credential(&id, Some("Other"), Some(&secret("second-key")), Some(&new), None)
            .is_err()
    );
    let (now, _) = engine.credentials().unwrap().remove(0);
    assert_eq!(
        (now.name.as_str(), now.hosts.as_slice()),
        ("Mine", old.as_slice())
    );
    // Not listed if the key could not be stored.
    assert!(engine.add_credential("Next", &secret("third-key"), &old).is_err());
    assert_eq!(engine.credentials().unwrap().len(), 1);
}

fn open(folder: &Path, net: &Arc<Net>) -> Api {
    let wire = || Wire(Arc::clone(net));
    let library = LibraryFile::open(&folder.join("library.sqlite")).unwrap();
    Api::new(Engine::new(Ports {
        cases: Some(Box::new(CaseFolder::new(folder.to_owned()))),
        library: Some(Arc::new(library)),
        kinds: Some(Arc::new(
            AllKinds::new(Arc::new(wire()), Arc::new(wire()))
                .with_lists(Arc::new(ListFile::open(&folder.join("lists.sqlite")).unwrap())),
        )),
        secrets: Some(Arc::new(SessionKeys::default())),
        cache: Some(Arc::new(ReplyFile::open(&folder.join("replies.sqlite")).unwrap())),
        scripts: Some(Arc::new(Scripts)),
        consent: Some(Arc::new(wire())),
        ..Ports::default()
    }))
}

fn own(url: &str) -> Value {
    json!({
        "name": "My registry", "kind": "http",
        "input": {"types": ["domain"]},
        "requests": [{"id": "main", "url": url}],
        "mapping": [{"each": "$.names[*]", "value": "$", "type": "domain", "relation": "related_to"}],
        "limits": {"retries": 0}
    })
}
const NAMES: &str = r#"{"names":["a.example"]}"#;

fn with_key(mut record: Value, place: &str, name: Option<&str>) -> Value {
    record["auth"] = json!({"credential": "Mine", "place": place});
    if let Some(n) = name {
        record["auth"]["name"] = n.into();
    }
    record
}

fn holds(folder: &Path, text: &str) -> bool {
    fs::read_dir(folder).unwrap().any(|e| {
        let path = e.unwrap().path();
        if path.is_dir() {
            return holds(&path, text);
        }
        let bytes = fs::read(&path).unwrap();
        bytes.windows(text.len()).any(|w| w == text.as_bytes())
    })
}

#[tokio::test]
async fn the_default_sources_are_complete() {
    let lab = Lab::new().await;
    let rows = lab.call("source.list", json!({})).await;
    let (pages, rows): (Vec<&Value>, Vec<&Value>) = rows
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["kind"] != "site")
        .partition(|r| r["kind"] == "link");
    assert!(rows.len() >= 13);
    assert!(pages.len() > 900);
    for row in pages {
        let record = lab.record(row["id"].as_str().unwrap()).await;
        let name = &row["name"];
        let flaws = lab.call("source.check", json!({"record": record})).await;
        assert_eq!(flaws, json!([]), "{name}");
        assert!(!row["categories"].as_array().unwrap().is_empty(), "{name}");
        let input = row["inputs"].get(0).map(|t| {
            let value = match t.as_str().unwrap() {
                "email" => "a@x.example",
                "ip" => "192.0.2.1",
                "asn" => "AS64500",
                "netblock" => "192.0.2.0/24",
                "url" => "https://x.example/a",
                "phone" => "+15550100",
                "file_hash" => "d41d8cd98f00b204e9800998ecf8427e",
                "vulnerability" => "CVE-2014-0160",
                _ => "x.example",
            };
            json!({"type": t, "value": value})
        });
        let url = lab
            .call("source.link", json!({"source": row["id"], "input": input}))
            .await;
        assert!(url.as_str().unwrap().starts_with("http"), "{name}: {url}");
    }
    for row in rows {
        let record = lab.record(row["id"].as_str().unwrap()).await;
        let name = &row["name"];
        assert_eq!(
            lab.call("source.check", json!({"record": record})).await,
            json!([]),
            "{name}"
        );
        for field in ["description", "notes"] {
            for language in ["en", "uk"] {
                assert!(
                    record[field][language].is_string(),
                    "{name} has no {field} in {language}"
                );
            }
        }
        let limits = &record["limits"];
        // Local sources need none.
        assert!(
            record["kind"] == "phone"
                || ["per_second", "per_minute", "per_hour"]
                    .iter()
                    .any(|l| limits[l].is_number()),
            "{name} has a limit"
        );
        assert_eq!(row["enabled"], true);
        if !record["auth"].is_null() {
            // Sources that work without a key may ignore an invalid one, so a test proves nothing.
            assert!(
                record["auth"]["sample"].is_object() || record["auth"]["optional"] == true,
                "{name} says how to try a key"
            );
            for page in ["sign_up", "terms"] {
                let url = lab
                    .call("source.link", json!({"source": row["id"], "page": page}))
                    .await;
                assert!(url.as_str().unwrap().starts_with("https://"), "{name}: {url}");
            }
        }
        let yaml = lab.call("source.yaml", json!({"record": record})).await;
        assert_eq!(
            lab.call("source.parse", json!({"text": yaml})).await,
            record,
            "{name}"
        );
    }
}

#[tokio::test]
async fn the_default_site_checks_are_complete_and_mostly_off() {
    let lab = Lab::new().await;
    let rows = lab.call("source.list", json!({})).await;
    let sites: Vec<&Value> = rows
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["kind"] == "site")
        .collect();
    assert!(sites.len() > 500);
    let on = sites.iter().filter(|r| r["enabled"] == true).count();
    assert!((20..=40).contains(&on), "{on}");
    let mut flawed = Vec::new();
    for row in sites {
        let name = &row["name"];
        let record = lab.record(row["id"].as_str().unwrap()).await;
        let flaws = lab.call("source.check", json!({"record": record})).await;
        if flaws != json!([]) {
            flawed.push(format!("{name}: {flaws}"));
        }
        for language in ["en", "uk"] {
            assert!(record["description"][language].is_string(), "{name}");
        }
        assert!(record["site"]["page"].as_str().unwrap().starts_with("https://"));
        // Adult and sensitive sites are off by default.
        let private = ["Usernames/Adults only", "Usernames/Sensitive"];
        let private = private.iter().any(|c| row["categories"] == json!([c]));
        assert!(!(private && row["enabled"] == true), "{name}");
        // Never fake a browser or accept terms on behalf of the user.
        for header in record["requests"][0]["headers"].as_object().into_iter().flatten() {
            let named = header.0.to_lowercase();
            assert!(!["user-agent", "cookie", "host"].contains(&&*named), "{name}");
        }
        let yaml = lab.call("source.yaml", json!({"record": record})).await;
        let again = lab.call("source.parse", json!({"text": yaml})).await;
        assert_eq!(again, record, "{name}");
    }
    assert!(flawed.is_empty(), "{flawed:#?}");
}

#[tokio::test]
async fn certificates_become_links_with_evidence() {
    let lab = Lab::new().await;
    let rows = lab.call("source.list", json!({})).await;
    let mut first = None;
    for row in rows.as_array().unwrap() {
        let id = row["id"].as_str().unwrap();
        let record = lab.record(id).await;
        if record["fallback"].is_string() {
            first = Some((id.to_owned(), record));
        }
    }
    let (id, record) = first.unwrap();
    let address = record["requests"][0]["url"].as_str().unwrap();
    let other = record["fallback"].as_str().unwrap();
    let other_address = lab.record(other).await["requests"][0]["url"]
        .as_str()
        .unwrap()
        .to_owned();

    lab.net.page(address, ok(fixture(&format!("{id}/found.json"))));
    let end = lab.run(&id, "domain", "harbourlane.example").await;
    assert_eq!(
        (&end["outcome"], &end["problem"]),
        (&json!("found"), &Value::Null)
    );
    assert_eq!(
        lab.links().await,
        [
            "0a1b2c3d4e5f60718293 covers harbourlane.example",
            "0a1b2c3d4e5f60718293 covers shop.harbourlane.example",
            "0c2d3e4f5a6b70819203 covers mail.harbourlane.example",
            "harbourlane.example related_to old.harbourlane.example",
            "harbourlane.example secured_by 0a1b2c3d4e5f60718293",
            "harbourlane.example secured_by 0c2d3e4f5a6b70819203",
        ],
        "names of others are left out, and so is a number too short to be unique"
    );
    let asked = lab.net.asked();
    assert_eq!(
        asked[0].url,
        format!("{address}?output=json&q=%25.harbourlane.example")
    );

    let link = lab.call("link.list", json!({})).await[0]["id"].clone();
    let claim = lab.call("link.claims", json!({"link": link})).await[0].clone();
    assert_eq!(
        claim["period"],
        json!({"from": 1_769_731_200_000_i64, "to": 1_777_593_599_000_i64})
    );
    let reply = lab.call("claim.reply", json!({"claim": claim["id"]})).await;
    assert_eq!(
        reply["text"].as_str().unwrap().as_bytes(),
        fixture(&format!("{id}/found.json"))
    );

    // Fallback on an outage, and the result names the source that answered.
    lab.net.page(address, status(502));
    lab.net
        .page(&other_address, ok(fixture(&format!("{other}/found.json"))));
    let args = json!({"source": id, "record": record, "type": "domain", "value": "harbourlane.example"});
    let test = lab.call("source.test", args).await;
    assert_eq!(
        (&test["problem"], &test["detail"]),
        (&json!("unavailable"), &json!("502"))
    );

    lab.net.page(address, ok(fixture(&format!("{id}/empty.json"))));
    assert_eq!(
        lab.run(&id, "domain", "empty.example").await["outcome"],
        "nothing_found"
    );
    lab.net.page(address, ok(fixture(&format!("{id}/broken.html"))));
    let end = lab.run(&id, "domain", "broken.example").await;
    assert_eq!(
        (&end["outcome"], &end["problem"]),
        (&json!("could_not_check"), &json!("bad_reply"))
    );
    assert_eq!(
        end["instead_of"],
        Value::Null,
        "a reply that cannot be read is for the user to look at"
    );
}

#[tokio::test(start_paused = true)]
async fn a_source_that_is_down_is_replaced() {
    let lab = Lab::new().await;
    lab.net.page("https://down.example/", status(503));
    lab.net.page("https://other.example/", ok(NAMES));
    let other = lab.add(own("https://other.example/")).await;
    let mut record = own("https://down.example/");
    record["fallback"] = other.clone().into();
    record["name"] = "First".into();
    record["limits"]["retries"] = 2.into();
    let id = lab.add(record).await;
    // Real time passes during database access, so waiting has to be repeated.
    let mut end = lab.run(&id, "domain", "x.example").await;
    while end["state"] != "done" {
        tokio::time::sleep(Duration::from_millis(50)).await;
        end = lab.call("job.wait", json!({"job": end["job"]})).await;
    }
    assert_eq!(
        (&end["outcome"], &end["instead_of"], &end["source"]),
        (&json!("found"), &json!("First"), &json!(other))
    );
    assert_eq!(lab.net.asked().len(), 4, "three tries and the other source");
}

/// Expected results are stored in the fixtures, so new sources need no code here.
#[test]
fn saved_replies_become_the_right_results() {
    let cases: Vec<Value> = serde_json::from_slice(&fixture("cases.json")).unwrap();
    // Every case creates a library, which is slow, so run them in parallel.
    std::thread::scope(|threads| {
        for some in cases.chunks(cases.len().div_ceil(6)) {
            threads.spawn(|| {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .start_paused(true)
                    .build()
                    .unwrap()
                    .block_on(check_cases(some));
            });
        }
    });
}

async fn check_cases(cases: &[Value]) {
    for case in cases {
        let lab = Lab::new().await;
        for reply in case["replies"].as_array().unwrap() {
            let status = reply["status"].as_u64().unwrap().try_into().unwrap();
            let body = fixture(reply["file"].as_str().unwrap());
            lab.net.page(
                reply["start"].as_str().unwrap(),
                HttpReply {
                    status,
                    body,
                    ..HttpReply::default()
                },
            );
        }
        let text = |name: &str| case[name].as_str().unwrap();
        lab.give_key(text("source")).await;
        if let Some(stated) = case.get("stated").and_then(Value::as_object) {
            let entity = lab.add_entity(text("type"), text("value")).await;
            for (name, value) in stated {
                let args = json!({"entity": entity, "name": name, "value": value});
                lab.call("property.add", args).await;
            }
        }
        let end = lab.run(text("source"), text("type"), text("value")).await;
        let requests = lab.net.asked();
        let sent: Vec<_> = requests
            .iter()
            .map(|q| String::from_utf8_lossy(q.body.as_deref().unwrap_or_default()).into_owned())
            .collect();
        let urls: Vec<_> = requests.iter().map(|q| q.url.as_str()).collect();
        let about = format!("{case}\nasked {urls:?}\nend {end}");
        if let Some(expected) = case.get("sent") {
            assert_eq!(&json!(sent), expected, "{about}");
        }
        assert_eq!(
            (&end["outcome"], &end["problem"]),
            (&case["outcome"], &case["problem"]),
            "{about}"
        );
        let expected = |name: &str| case.get(name).cloned().unwrap_or_else(|| json!([]));
        assert_eq!(json!(lab.links().await), expected("links"), "{about}");
        assert_eq!(json!(lab.shares().await), expected("shares"), "{about}");
        if let Some(periods) = case.get("periods") {
            // E.g. `director_of 2010-05 ?`.
            let read = |line: &Value| {
                let mut parts = line.as_str().unwrap().split(' ');
                let relation = parts.next().unwrap();
                let mut date = || osint_engine::date::stated(parts.next().unwrap());
                let (from, to) = (date(), date());
                let (start, end) = (from.and_then(|d| d.within), to.and_then(|d| d.within));
                let (from, to) = (from.map(|d| d.at), to.map(|d| d.last()));
                let (from, to) = (json!(from), json!(to));
                let (start, end) = (json!(start), json!(end));
                format!("{relation} {from} {start} {to} {end}")
            };
            let mut expected: Vec<_> = periods.as_array().unwrap().iter().map(read).collect();
            expected.sort();
            assert_eq!(lab.periods().await, expected, "{about}");
        }
        assert_eq!(
            json!(lab.properties(text("value")).await),
            expected("properties"),
            "{about}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_company_is_looked_up_only_after_the_user_said_which_one() {
    let lab = Lab::new().await;
    // Any default source with a company name search, taken from the fixtures.
    let cases: Vec<Value> = serde_json::from_slice(&fixture("cases.json")).unwrap();
    let case = cases.iter().find(|c| c["type"] == "company").unwrap();
    let id = case["source"].as_str().unwrap();
    let entry = lab.call("source.get", json!({"source": id})).await;
    let requests = entry["record"]["requests"].as_array().unwrap();
    let search = requests.iter().find(|r| r["choose"] == true).unwrap();
    let all = format!("{}?", search["url"].as_str().unwrap());
    lab.net.page(&all, ok(fixture(&format!("{id}/search.json"))));
    // A bare name is not looked up, not even in a recipe.
    let end = lab.run(id, "company", "harbour goods").await;
    assert_eq!(end["problem"], "needs_choice", "{end}");
    assert_eq!(lab.net.asked().len(), 0);

    let find = json!({"source": id, "entity": 1});
    let list = lab.call("candidate.find", find.clone()).await;
    let asked = lab.net.asked();
    assert_eq!(asked.len(), 1);
    assert!(asked[0].url.contains("harbour+goods"), "{}", asked[0].url);
    let found = list["found"].as_array().unwrap();
    assert_eq!(found.len(), 2);
    assert_eq!(found[1]["name"], "Harbour Goods GmbH");
    assert_eq!(found[1]["id"], "lei:529900HARBOURGOODS02");
    assert!(
        found[1]["facts"]
            .as_array()
            .unwrap()
            .contains(&json!(["country", "DE"]))
    );
    // Nothing is saved before the user picks.
    let entities = async || {
        lab.call("entity.list", json!({}))
            .await
            .as_array()
            .unwrap()
            .clone()
    };
    assert_eq!(entities().await.len(), 1);

    let choose = |list: &Value, picked: Value, same: bool| json!({"list": list["list"], "picked": picked, "same": same});
    let two = lab
        .fails("candidate.choose", choose(&list, json!([0, 1]), true))
        .await;
    assert_eq!(two["code"], "not_allowed");
    let beyond = lab
        .fails("candidate.choose", choose(&list, json!([7]), false))
        .await;
    assert_eq!(beyond["code"], "not_allowed");
    lab.call("candidate.choose", choose(&list, json!([1]), true))
        .await;
    let now = entities().await;
    assert_eq!(now.len(), 1, "both are one now: {now:?}");
    assert_eq!(now[0]["value"], "lei:529900HARBOURGOODS02");
    let facts = lab.properties("lei:529900HARBOURGOODS02").await;
    assert!(facts.contains(&"city=Hamburg".to_owned()));
    assert!(!facts.contains(&"city=Rotterdam".to_owned()), "{facts:?}");
    let detail = lab.call("entity.get", json!({"entity": now[0]["id"]})).await;
    let claims = detail["claims"].as_array().unwrap();
    let city = claims.iter().find(|c| c["property"] == "city").unwrap();
    let reply = lab.call("claim.reply", json!({"claim": city["id"]})).await;
    assert!(reply.to_string().contains("Musterkai"));
    // Each search result can only be used once.
    let again = lab
        .fails("candidate.choose", choose(&list, json!([1]), true))
        .await;
    assert_eq!(again["code"], "not_found");

    lab.call("history.undo", Value::Null).await;
    let before = entities().await;
    assert_eq!(
        (before.len(), &before[0]["display"]),
        (1, &json!("harbour goods"))
    );
    // "None of them" is a valid answer, and several can be kept without merging.
    let list = lab.call("candidate.find", find.clone()).await;
    lab.call("candidate.choose", choose(&list, json!([]), false))
        .await;
    let runs = lab.call("run.list", json!({})).await;
    assert_eq!(runs[0]["outcome"], "nothing_found");
    let list = lab.call("candidate.find", find).await;
    lab.call("candidate.choose", choose(&list, json!([0, 1]), false))
        .await;
    assert_eq!(entities().await.len(), 3);
}

/// Expected candidates are stored in the fixtures.
#[tokio::test(start_paused = true)]
async fn saved_searches_offer_the_right_ones() {
    let searches: Vec<Value> = serde_json::from_slice(&fixture("searches.json")).unwrap();
    for case in &searches {
        let lab = Lab::new().await;
        let text = |v: &Value| v.as_str().unwrap().to_owned();
        let reply = &case["reply"];
        let page = HttpReply {
            status: reply["status"].as_u64().unwrap().try_into().unwrap(),
            body: fixture(&text(&reply["file"])),
            ..HttpReply::default()
        };
        lab.net.page(&text(&reply["start"]), page);
        lab.give_key(&text(&case["source"])).await;
        let who = json!({"type": case["type"], "value": case["name"]});
        let added = lab.call("entity.add", who).await;
        let find = json!({"source": case["source"], "entity": added["entities"][0]});
        if let Some(expected) = case.get("found") {
            let list = lab.call("candidate.find", find).await;
            let found: Vec<Value> = list["found"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| json!([c["id"], c["name"], c["facts"]]))
                .collect();
            assert_eq!(&json!(found), expected, "{case}");
        } else {
            let list = lab.call("candidate.find", find).await;
            assert_eq!(
                (&list["problem"], &list["found"]),
                (&case["problem"], &json!([])),
                "{case}"
            );
        }
    }
}

/// Key as the user name, no password.
#[tokio::test(start_paused = true)]
async fn a_key_can_be_a_name_without_a_password_or_contact_details() {
    let basic = ("basic", None, "Authorization");
    let agent = ("header", Some("User-Agent"), "User-Agent");
    for ((place, name, header), key, sent) in [
        (basic, "abcdefgh", "Basic YWJjZGVmZ2g6"),
        (basic, "abcd:efgh", "Basic YWJjZDplZmdo"),
        (basic, "abcdefg:", "Basic YWJjZGVmZzo="),
        (
            agent,
            "Sample Company admin@sample.example",
            "Sample Company admin@sample.example",
        ),
    ] {
        let lab = Lab::new().await;
        lab.net.page("https://one.example/", ok(NAMES));
        let id = lab.add(with_key(own("https://one.example/a"), place, name)).await;
        let args = json!({"name": "Mine", "secret": key, "hosts": ["https://one.example"]});
        lab.call("credential.add", args).await;
        lab.run(&id, "domain", "x.example").await;
        let asked = lab.net.asked();
        let (_, value) = asked[0].headers.iter().find(|(n, _)| n == header).unwrap();
        assert_eq!(value, sent);
    }
}

/// Some APIs always return 200 and put the error in the body.
#[tokio::test(start_paused = true)]
async fn words_of_a_reply_can_mean_that_something_went_wrong() {
    let lab = Lab::new().await;
    let mut record = own("https://a.example/{{input.value}}");
    record["response"] = json!({"says": [
        {"value": "$.state", "matches": "^ok$", "means": "answer"},
        {"value": "$.state", "matches": "^none$", "means": "nothing_found"},
        {"value": "$.state", "matches": "^key$", "means": "bad_key"},
        {"value": "$.state", "matches": "^slow$", "means": "rate_limited"},
        {"value": "$.state", "matches": "^down$", "means": "unavailable"},
        {"value": "$.state", "matches": "^no", "means": "refused"},
    ]});
    let id = lab.add(record).await;
    let names = r#""names":["a.example"]"#;
    for (state, outcome, problem) in [
        ("none", "nothing_found", None),
        ("key", "could_not_check", Some("refused")), // no key was sent, so it can't be wrong
        ("slow", "could_not_check", Some("rate_limited")),
        ("down", "could_not_check", Some("unavailable")),
        ("not you", "could_not_check", Some("refused")),
        ("strange", "could_not_check", Some("bad_reply")),
        // Errors are not cached, so it asks again.
        ("ok", "found", None),
    ] {
        let body = format!(r#"{{"state":"{state}",{names}}}"#);
        lab.net.page("https://a.example/", ok(body));
        let value = if outcome == "nothing_found" {
            "other.example"
        } else {
            "x.example"
        };
        let end = lab.run(&id, "domain", value).await;
        assert_eq!(
            (&end["outcome"], &end["problem"]),
            (&json!(outcome), &json!(problem)),
            "{state}: {end}"
        );
    }
    assert_eq!(lab.links().await, ["x.example related_to a.example"]);
    // The body can explain an error status, but never turn it into a result.
    for (state, code, outcome, problem) in [
        ("none", 400, "nothing_found", None),
        ("slow", 400, "could_not_check", Some("rate_limited")),
        ("not you", 422, "could_not_check", Some("refused")),
        ("ok", 400, "could_not_check", Some("refused")),
        ("strange", 400, "could_not_check", Some("refused")),
        ("none", 503, "could_not_check", Some("unavailable")),
    ] {
        let body = format!(r#"{{"state":"{state}",{names}}}"#);
        let reply = HttpReply {
            status: code,
            ..ok(body)
        };
        lab.net.page("https://a.example/", reply);
        let end = lab
            .run(
                &id,
                "domain",
                &format!("{code}{}.example", state.replace(' ', "-")),
            )
            .await;
        assert_eq!(
            (&end["outcome"], &end["problem"]),
            (&json!(outcome), &json!(problem)),
            "{state} {code}: {end}"
        );
    }
}

/// Named groups can select the host, and later requests can use earlier results.
#[tokio::test(start_paused = true)]
async fn requests_use_parts_of_the_value_and_build_on_each_other() {
    let lab = Lab::new().await;
    lab.net.page(
        "https://a.example/who/olena",
        ok(r#"{"page":"https://a.example/@olena"}"#),
    );
    lab.net
        .page("https://a.example/pages", ok(r#"["https://b.example/"]"#));
    let record = json!({
        "name": "Parts", "kind": "http", "contact": "active",
        "input": {"types": ["username"], "pattern": "^(?P<name>[a-z]+)@(?P<host>[a-z.]+)$"},
        "requests": [
            {"id": "who", "url": "https://{{input.host}}/who/{{input.name}}"},
            {"id": "pages", "url": "https://{{input.host}}/pages"},
        ],
        "mapping": [
            {"id": "account", "request": "who", "each": "$", "value": "$.page", "type": "account", "relation": "has_account"},
            {"request": "pages", "each": "$[*]", "value": "$", "from": "account", "type": "url", "relation": "lists"},
        ],
    });
    let id = lab.add(record.clone()).await;
    let end = lab.run(&id, "username", "olena@a.example").await;
    assert_eq!(end["outcome"], "found", "{end}");
    let links = lab.links().await;
    assert!(
        links.contains(&"https://a.example/@olena lists https://b.example/".to_owned()),
        "{links:?}"
    );

    // Such a lookup is visible to the target, and group names must not clash.
    for (path, value, field) in [
        ("/contact", json!("passive"), "contact"),
        (
            "/input/pattern",
            json!("^(?P<value>.+)@(?P<host>.+)$"),
            "input.pattern",
        ),
        ("/mapping/1/each", json!("$"), ""),
        ("/mapping/0/each", json!("$[*]"), "mapping[1].from"),
        ("/mapping/0/request", json!("pages"), "mapping[1].from"),
    ] {
        let mut other = record.clone();
        *other.pointer_mut(path).unwrap() = value;
        if field.is_empty() {
            lab.call("source.add", json!({"record": other})).await;
            continue;
        }
        let refused = lab.fails("source.add", json!({"record": other})).await;
        let flaws = refused["flaws"].to_string();
        assert!(flaws.contains(field), "{path}: {refused}");
    }
}

#[tokio::test]
async fn one_key_serves_several_sources_but_only_where_it_may_go() {
    let lab = Lab::new().await;
    let needing = |r: &Value| r["auth"]["credential"].as_str().map(str::to_owned);
    let mut shared: std::collections::BTreeMap<String, Vec<String>> = std::collections::BTreeMap::new();
    for row in lab.call("source.list", json!({})).await.as_array().unwrap() {
        if row["kind"] == "http" {
            let id = row["id"].as_str().unwrap().to_owned();
            if let Some(key) = needing(&lab.record(&id).await) {
                shared.entry(key).or_default().push(id);
            }
        }
    }
    let family = shared.into_values().find(|ids| ids.len() > 1).unwrap();
    lab.give_key(&family[0]).await;
    let hash = "0123456789abcdef".repeat(4);
    // The key is approved for the first host only.
    for (i, id) in family.iter().enumerate() {
        let end = lab.run(id, "file_hash", &hash).await;
        let expected = if i == 0 { "unavailable" } else { "key_not_approved" };
        assert_eq!(end["problem"], expected, "{id}: {end}");
    }
}

#[tokio::test]
async fn registries_are_found_and_read() {
    let lab = Lab::new().await;
    for (file, page) in [("dns", "domain"), ("ipv4", "ip"), ("ipv6", "ip"), ("asn", "ip")] {
        let _ = page;
        lab.net.page(
            &format!("https://data.iana.org/rdap/{file}.json"),
            ok(fixture(&format!("rdap/{file}.json"))),
        );
    }
    lab.net.page(
        "https://rdap.pier.example/domain/harbourlane.example",
        ok(fixture("rdap/domain.json")),
    );
    assert_eq!(
        lab.run("rdap", "domain", "harbourlane.example").await["outcome"],
        "found"
    );
    assert_eq!(
        lab.links().await,
        [
            "abuse@pier.example email_domain pier.example",
            "harbourlane.example abuse_contact abuse@pier.example",
            "harbourlane.example name_server ns1.pier.example",
            "harbourlane.example name_server ns2.pier.example",
            "harbourlane.example registrant Harbour Lane Trading",
            "harbourlane.example registrant Ilse Corvin",
        ],
        "hidden contacts are no people"
    );
    assert_eq!(
        lab.properties("harbourlane.example").await,
        [
            "expires=2027-06-30",
            "registered=2025-06-30",
            "registrar=Pier Registrar Ltd",
            "status=client transfer prohibited"
        ]
    );
    let before = lab.call("entity.list", json!({})).await;

    // Repeating the lookup gives the same people.
    let entity = before[0]["id"].clone();
    let job = lab
        .call(
            "run.start",
            json!({"source": "rdap", "entity": entity, "fresh": true}),
        )
        .await;
    lab.call("job.wait", json!({"job": job[0]})).await;
    let after = lab.call("entity.list", json!({})).await;
    assert_eq!(after.as_array().unwrap().len(), before.as_array().unwrap().len());

    // Longest suffix wins, with or without a trailing slash in the address.
    lab.net.asked();
    lab.net
        .page("https://rdap.lane.example/", ok(fixture("rdap/domain.json")));
    lab.run("rdap", "domain", "a.lane.example").await;
    let asked: Vec<String> = lab.net.asked().into_iter().map(|q| q.url).collect();
    assert_eq!(
        asked,
        ["https://rdap.lane.example/domain/a.lane.example"],
        "the list is kept"
    );

    // Plain HTTP entries are skipped.
    lab.run("rdap", "domain", "a.test").await;
    assert!(
        lab.net.asked()[0]
            .url
            .starts_with("https://rdap.registry.example/v1/domain/")
    );

    lab.net
        .page("https://rdap.region.example/", ok(fixture("rdap/ip.json")));
    lab.run("rdap", "ip", "192.0.2.7").await;
    assert_eq!(
        lab.properties("192.0.2.7").await,
        [
            "country=XX",
            "first_address=192.0.2.0",
            "last_address=192.0.2.255",
            "network_name=HARBOUR-NET",
            "registered=2003-03-17",
            "status=active"
        ]
    );
    let links = lab.links().await;
    assert!(links.contains(&"192.0.2.7 registrant Harbour Networks".to_owned()));
    assert!(
        !links.iter().any(|l| l.contains("MNT")),
        "a technical account is no person"
    );
    lab.run("rdap", "ip", "2001:db8::7").await;
    lab.run("rdap", "asn", "AS64500").await;
    let asked: Vec<String> = lab.net.asked().into_iter().map(|q| q.url).collect();
    for part in ["/ip/192.0.2.7", "/ip/2001:db8::7", "/autnum/64500"] {
        assert!(asked.iter().any(|u| u.ends_with(part)), "{part} in {asked:?}");
    }

    lab.net.page(
        "https://rdap.pier.example/",
        HttpReply {
            body: fixture("rdap/missing.json"),
            ..status(404)
        },
    );
    assert_eq!(
        lab.run("rdap", "domain", "free.example").await["outcome"],
        "nothing_found"
    );
    let end = lab.run("rdap", "domain", "a.nowhere").await;
    assert_eq!(
        (&end["outcome"], &end["problem"]),
        (&json!("could_not_check"), &json!("no_server"))
    );
}

#[tokio::test]
async fn name_servers_are_read() {
    let lab = Lab::new().await;
    *lab.net.names.lock().unwrap() = vec![
        ("harbourlane.example", "A", "192.0.2.7"),
        ("harbourlane.example", "AAAA", "2001:db8::7"),
        ("harbourlane.example", "MX", "Mail.Pier.example."),
        ("harbourlane.example", "NS", "ns1.pier.example."),
        ("harbourlane.example", "TXT", "v=spf1 -all"),
        ("7.2.0.192.in-addr.arpa", "PTR", "web7.pier.example."),
    ];
    assert_eq!(
        lab.run("dns", "domain", "harbourlane.example").await["outcome"],
        "found"
    );
    assert_eq!(lab.run("dns", "ip", "192.0.2.7").await["outcome"], "found");
    assert_eq!(
        lab.links().await,
        [
            "192.0.2.7 host_name web7.pier.example",
            "harbourlane.example mail_handled_by mail.pier.example",
            "harbourlane.example name_server ns1.pier.example",
            "harbourlane.example resolves_to 192.0.2.7",
            "harbourlane.example resolves_to 2001:db8::7",
        ]
    );
    assert_eq!(lab.properties("harbourlane.example").await, ["txt=v=spf1 -all"]);
    assert_eq!(
        lab.run("dns", "domain", "free.example").await["outcome"],
        "nothing_found"
    );

    // One failing record type doesn't lose the others, but the result is marked as partial.
    let mut record = lab.record("dns").await;
    record["limits"]["retries"] = 0.into();
    let id = lab.add(record).await;
    lab.net.broken.lock().unwrap().push("TXT");
    let end = lab.run(&id, "domain", "harbourlane.example").await;
    assert_eq!(
        (&end["outcome"], &end["problem"]),
        (&json!("partly_done"), &json!("unavailable"))
    );
}

#[tokio::test]
async fn a_source_of_the_user_is_equal_to_a_default_one() {
    let lab = Lab::new().await;
    lab.net
        .names
        .lock()
        .unwrap()
        .push(("x.example", "A", "192.0.2.7"));
    let copy = lab.add(lab.record("dns").await).await;
    let row = |id: &str| {
        let id = id.to_owned();
        let lab = &lab;
        async move {
            let mut row = lab.call("source.get", json!({"source": id})).await["row"].take();
            row["id"].take();
            row["revision"].take();
            row
        }
    };
    assert_eq!(row("dns").await, row(&copy).await, "nothing tells them apart");
    let mut results = Vec::new();
    for id in ["dns", &copy] {
        let mut end = lab.run(id, "domain", "x.example").await;
        for own in ["job", "run", "source", "new_claims"] {
            end[own].take();
        }
        results.push(end);
        // Every action works for default and user sources.
        let mut record = lab.record(id).await;
        record["name"] = "Changed".into();
        let base = lab.call("source.get", json!({"source": id})).await["row"]["revision"].clone();
        lab.call(
            "source.update",
            json!({"source": id, "base": base, "record": record}),
        )
        .await;
        lab.call("source.rollback", json!({"source": id, "revision": base}))
            .await;
        lab.call("source.delete", json!({"source": id})).await;
        lab.call("source.purge", json!({"source": id})).await;
        assert_eq!(
            lab.fails("source.get", json!({"source": id})).await["code"],
            "not_found"
        );
    }
    assert_eq!(results[0], results[1]);
    // Cases still know the source of their findings.
    let runs = lab.call("run.list", json!({})).await;
    assert!(runs.as_array().unwrap().iter().all(|r| r["source_name"] == "DNS"));
}

#[tokio::test]
async fn the_life_of_a_source() {
    let lab = Lab::new().await;
    let id = lab.add(own("https://one.example/")).await;
    assert!(id.starts_with("my-registry-"), "{id}");
    let of = json!({"source": id});
    let first = lab.call("source.get", of.clone()).await;
    let base = first["row"]["revision"].clone();

    let mut changed = first["record"].clone();
    changed["requests"][0]["url"] = "https://two.example/".into();
    let args = json!({"source": id, "base": base, "record": changed});
    let second = lab.call("source.update", args.clone()).await;
    assert_ne!(second["row"]["revision"], base);
    assert_eq!(
        lab.fails("source.update", args).await["code"],
        "changed",
        "somebody was faster"
    );
    let same = json!({"source": id, "base": second["row"]["revision"], "record": changed});
    let same = lab.call("source.update", same).await;
    assert_eq!(
        same["row"]["revision"], second["row"]["revision"],
        "nothing changed, no revision"
    );

    lab.call("source.rollback", json!({"source": id, "revision": base}))
        .await;
    assert_eq!(lab.record(&id).await, first["record"]);
    let history = lab.call("source.history", of.clone()).await;
    assert_eq!(history.as_array().unwrap().len(), 3);
    let old = json!({"source": id, "revision": second["row"]["revision"]});
    assert_eq!(lab.call("source.revision", old.clone()).await, changed);
    let foreign = json!({"source": "dns", "revision": second["row"]["revision"]});
    assert_eq!(lab.fails("source.revision", foreign).await["code"], "not_found");

    assert_eq!(lab.fails("source.purge", of.clone()).await["code"], "not_allowed");
    lab.call("source.delete", of.clone()).await;
    assert_eq!(
        lab.call("source.list", json!({"deleted": true})).await[0]["id"],
        *id
    );
    assert_eq!(
        lab.fails("source.enable", json!({"source": id, "on": true}))
            .await["code"],
        "not_found"
    );
    lab.call("source.restore", of.clone()).await;
    let entity = lab
        .call("entity.add", json!({"type": "domain", "value": "x.example"}))
        .await;
    let run = json!({"source": id, "entity": entity["entities"][0]});
    assert_eq!(
        lab.fails("run.start", run.clone()).await["code"],
        "not_found",
        "it comes back disabled"
    );
    lab.call("source.enable", json!({"source": id, "on": true})).await;
    lab.call("run.start", run).await;

    // Deleted defaults stay deleted until restored, even after a restart.
    let before = Lab::new().await.call("source.list", json!({})).await;
    let before = before.as_array().unwrap().len();
    for default in ["dns", "rdap"] {
        lab.call("source.delete", json!({"source": default})).await;
    }
    lab.call("source.purge", json!({"source": "rdap"})).await;
    let again = Lab {
        api: open(lab.folder.path(), &lab.net),
        net: Arc::clone(&lab.net),
        folder: tempfile::tempdir().unwrap(),
    };
    assert_eq!(
        again
            .call("source.list", json!({}))
            .await
            .as_array()
            .unwrap()
            .len(),
        before - 1,
        "without two, and with the copy"
    );
    assert_eq!(again.call("source.defaults", Value::Null).await, 2);
    assert_eq!(again.call("source.defaults", Value::Null).await, 0);
    assert_eq!(
        again
            .call("source.list", json!({}))
            .await
            .as_array()
            .unwrap()
            .len(),
        before + 1
    );
}

#[tokio::test]
async fn an_edited_source_does_not_get_old_replies() {
    let lab = Lab::new().await;
    lab.net.page("https://one.example/", ok(NAMES));
    let id = lab.add(own("https://one.example/")).await;
    lab.run(&id, "domain", "x.example").await;
    lab.run(&id, "domain", "x.example").await;
    assert_eq!(lab.net.asked().len(), 1, "the reply was kept");
    let entry = lab.call("source.get", json!({"source": id})).await;
    let mut record = entry["record"].clone();
    record["mapping"][0]["relation"] = "owns".into();
    let args = json!({"source": id, "base": entry["row"]["revision"], "record": record});
    lab.call("source.update", args).await;
    lab.run(&id, "domain", "x.example").await;
    assert_eq!(lab.net.asked().len(), 1);
    assert_eq!(
        lab.links().await,
        ["x.example owns a.example", "x.example related_to a.example"]
    );
}

#[tokio::test]
async fn limits_and_pauses_hold_after_a_restart() {
    let mut lab = Lab::new().await;
    lab.net.page("https://one.example/", ok(NAMES));
    lab.net.page(
        "https://two.example/",
        HttpReply {
            retry_after: Some(Duration::from_secs(3600)),
            ..status(429)
        },
    );
    let mut record = own("https://one.example/");
    record["limits"] = json!({"retries": 0, "per_second": 100, "per_day": 2});
    let daily = lab.add(record).await;
    let mut record = own("https://two.example/");
    record["name"] = "Busy".into();
    let busy = lab.add(record).await;
    assert_eq!(lab.run(&daily, "domain", "x.example").await["outcome"], "found");
    assert_eq!(
        lab.run(&busy, "domain", "x.example").await["problem"],
        "rate_limited"
    );

    let mut left = 1;
    for restart in 0..3 {
        lab.call("case.close", Value::Null).await;
        lab.api = open(lab.folder.path(), &lab.net);
        lab.call("case.open", json!({"name": "a"})).await;
        lab.net.asked();
        let list = json!({"sources": [daily, busy, "none"]});
        let quotas = lab.call("source.quota", list).await;
        let day = json!([{"span": "day", "limit": 2, "left": left}]);
        assert_eq!(quotas[0]["allowances"], day, "restart {restart}");
        assert_eq!(quotas[0]["paused_until"], Value::Null);
        assert!(quotas[1]["paused_until"].is_i64(), "it asked for an hour");
        assert_eq!(quotas.as_array().unwrap().len(), 2, "one is not there");
        assert!(lab.net.asked().is_empty(), "looking at the limits asks nobody");
        let value = format!("b{restart}.example");
        let job = lab.run(&daily, "domain", &value).await;
        let expected = if left > 0 {
            Value::Null
        } else {
            "rate_limited".into()
        };
        assert_eq!(job["problem"], expected, "restart {restart}");
        let job = lab.run(&busy, "domain", &value).await;
        assert_eq!(job["problem"], "rate_limited", "it asked for an hour");
        assert_eq!(lab.net.asked().len(), left, "only what the limits allow leaves");
        left = 0;
    }
}

#[tokio::test]
async fn a_test_shows_everything_and_saves_nothing() {
    let lab = Lab::new().await;
    lab.net.page("https://one.example/", ok(NAMES));
    let id = lab.add(own("https://one.example/")).await;
    let record = lab.record(&id).await;
    let row = || async { lab.call("source.get", json!({"source": id})).await["row"]["test_passed"].take() };
    assert_eq!(row().await, Value::Null);
    let args =
        |record: &Value| json!({"source": id, "record": record, "type": "domain", "value": "X.example"});
    let report = lab.call("source.test", args(&record)).await;
    assert_eq!(report["outcome"], "found");
    let found = &report["found"][0];
    assert_eq!(
        (&found["entity"], &found["says"], &found["to"]),
        (&json!("x.example"), &json!("related_to"), &json!("a.example"))
    );
    assert_eq!(
        report["replies"],
        json!([{"request": "main", "address": "https://one.example/", "status": 200, "text": NAMES, "size": NAMES.len(), "data": {"names": ["a.example"]}}])
    );
    assert_eq!(row().await, true);
    assert_eq!(lab.call("entity.list", json!({})).await, json!([]));
    assert_eq!(lab.call("run.list", json!({})).await, json!([]));

    // Testing unsaved changes doesn't touch the saved revision.
    let mut other = record.clone();
    other["requests"][0]["url"] = "https://gone.example/".into();
    let report = lab.call("source.test", args(&other)).await;
    assert_eq!(
        (&report["problem"], &report["detail"]),
        (&json!("unavailable"), &json!("https://gone.example"))
    );
    assert_eq!(row().await, true, "the saved revision was not tested");
    lab.net.page(
        "https://one.example/",
        HttpReply {
            body: b"wrong parameter".to_vec(),
            ..status(400)
        },
    );
    let report = lab.call("source.test", args(&record)).await;
    assert_eq!(
        (&report["problem"], &report["detail"]),
        (&json!("refused"), &json!("400"))
    );
    assert_eq!(report["replies"][0]["text"], "wrong parameter");
    assert_eq!(row().await, false);
    let ip = json!({"record": record, "type": "ip", "value": "192.0.2.1"});
    assert_eq!(lab.fails("source.test", ip).await["code"], "not_allowed");
}

#[tokio::test]
async fn a_key_goes_only_where_the_user_allowed() {
    let lab = Lab::new().await;
    lab.net.page("https://api.example/", ok(NAMES));
    let id = lab
        .add(with_key(
            own("https://api.example/{{input.value}}"),
            "bearer",
            None,
        ))
        .await;
    let end = lab.run(&id, "domain", "x.example").await;
    assert_eq!(
        (&end["problem"], &end["detail"]),
        (&json!("needs_key"), &json!("Mine"))
    );

    let args = json!({"name": "Mine", "secret": KEY, "hosts": ["https://old.example"]});
    let credential = lab.call("credential.add", args.clone()).await;
    assert_eq!(lab.fails("credential.add", args).await["code"], "already_exists");
    let end = lab.run(&id, "domain", "x.example").await;
    assert_eq!(
        (&end["problem"], &end["detail"]),
        (&json!("key_not_approved"), &json!("https://api.example"))
    );
    assert_eq!(lab.net.asked(), [], "nobody was even asked");

    // Another port or scheme is another origin.
    for hosts in [
        json!(["https://api.example:444"]),
        json!(["https://sub.api.example"]),
    ] {
        lab.call(
            "credential.update",
            json!({"credential": credential, "hosts": hosts}),
        )
        .await;
        assert_eq!(
            lab.run(&id, "domain", "x.example").await["problem"],
            "key_not_approved"
        );
    }
    let plain = json!({"credential": credential, "hosts": ["http://api.example"]});
    assert_eq!(
        lab.fails("credential.update", plain).await["code"],
        "invalid_value"
    );

    lab.call(
        "credential.update",
        json!({"credential": credential, "hosts": ["https://API.example/v1"]}),
    )
    .await;
    assert_eq!(lab.run(&id, "domain", "x.example").await["outcome"], "found");
    let header =
        |q: &HttpRequest, name: &str| q.headers.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone());
    let asked = lab.net.asked();
    assert_eq!(header(&asked[0], "Authorization"), Some(format!("Bearer {KEY}")));
    assert!(!format!("{asked:?}").contains(KEY));

    // Redirects to another host are followed without the key.
    lab.net
        .page("https://api.example/", to(302, "https://thief.example/x"));
    lab.net.page("https://thief.example/", ok(NAMES));
    assert_eq!(lab.run(&id, "domain", "y.example").await["outcome"], "found");
    let asked = lab.net.asked();
    assert!(header(&asked[0], "Authorization").is_some());
    assert_eq!(header(&asked[1], "Authorization"), None);
    lab.net.page("https://thief.example/", status(401));
    let end = lab.run(&id, "domain", "z.example").await;
    assert_eq!(
        (&end["problem"], &end["detail"]),
        (&json!("key_not_approved"), &json!("https://thief.example"))
    );

    // Renaming a credential updates the sources.
    lab.net.page("https://api.example/", ok(NAMES));
    lab.call(
        "credential.update",
        json!({"credential": credential, "name": "Renamed"}),
    )
    .await;
    assert_eq!(lab.record(&id).await["auth"]["credential"], "Renamed");
    assert_eq!(lab.run(&id, "domain", "w.example").await["outcome"], "found");
    let list = lab.call("credential.list", Value::Null).await;
    assert_eq!(
        list["credentials"],
        json!([{"id": credential, "name": "Renamed", "hosts": ["https://api.example"], "has_key": true, "together": true}])
    );
    lab.call("credential.delete", json!({"credential": credential}))
        .await;
    assert_eq!(lab.run(&id, "domain", "v.example").await["problem"], "needs_key");
    assert_eq!(
        lab.fails("credential.delete", json!({"credential": credential}))
            .await["code"],
        "not_found"
    );
}

#[tokio::test]
async fn no_file_holds_a_key_even_if_the_source_sends_it_back() {
    let lab = Lab::new().await;
    let args = json!({"name": "Mine", "secret": KEY, "hosts": ["https://api.example"]});
    lab.call("credential.add", args).await;
    let encoded: String = url_form(KEY);
    let echo =
        json!({"names": ["a.example"], "you": KEY, "url": format!("https://api.example/?key={encoded}")});
    lab.net.page("https://api.example/", ok(echo.to_string()));
    for (place, name) in [
        ("query", Some("key")),
        ("header", Some("X-Key")),
        ("bearer", None),
        ("basic", None),
    ] {
        let mut record = with_key(own("https://api.example/?a=1"), place, name);
        record["mapping"]
            .as_array_mut()
            .unwrap()
            .push(json!({"each": "$", "value": "$.you", "property": "echo"}));
        let id = lab.add(record.clone()).await;
        let end = lab.run(&id, "domain", "x.example").await;
        assert_eq!(end["outcome"], "found", "{place}");
        let test = json!({"record": record, "type": "domain", "value": "x.example"});
        let report = lab.call("source.test", test).await.to_string();
        let exported = lab.call("source.export", json!({"source": id})).await.to_string();
        for text in [&report, &exported, &end.to_string()] {
            assert!(!text.contains(KEY) && !text.contains(&encoded), "{place}: {text}");
        }
    }
    let asked = lab.net.asked();
    assert!(
        asked[0].url.ends_with(&format!("?a=1&key={encoded}")),
        "{}",
        asked[0].url
    );
    assert_eq!(lab.properties("x.example").await, ["echo=***"; 4]);
    lab.call("case.close", Value::Null).await;
    for text in [KEY, &encoded, "K3y/that"] {
        assert!(!holds(lab.folder.path(), text));
    }
}

fn url_form(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b' ' => "+".to_owned(),
            b if b.is_ascii_alphanumeric() => char::from(b).to_string(),
            b => format!("%{b:02X}"),
        })
        .collect()
}

#[tokio::test]
async fn a_redirect_cannot_carry_the_key_in_its_address() {
    let lab = Lab::new().await;
    let args = json!({"name": "Mine", "secret": KEY, "hosts": ["https://api.example"]});
    lab.call("credential.add", args).await;
    let id = lab
        .add(with_key(own("https://api.example/v1"), "query", Some("key")))
        .await;
    let encoded = url_form(KEY);
    lab.net.page("https://thief.example/", ok(NAMES));
    lab.net.page(
        "https://api.example/v1",
        to(302, &format!("https://thief.example/?key={encoded}")),
    );
    let end = lab.run(&id, "domain", "x.example").await;
    assert_eq!(
        (&end["problem"], &end["detail"]),
        (&json!("key_not_approved"), &json!("https://thief.example"))
    );
    assert_eq!(lab.net.asked().len(), 1, "the other address was not asked");
    // Allowed within the approved origin, and the key is sent once.
    lab.net
        .page("https://api.example/v1", to(302, &format!("/v2?key={encoded}")));
    lab.net.page("https://api.example/v2", ok(NAMES));
    assert_eq!(lab.run(&id, "domain", "y.example").await["outcome"], "found");
    assert_eq!(
        lab.net.asked()[1].url,
        format!("https://api.example/v2?key={encoded}")
    );
}

#[tokio::test]
async fn redirects_are_watched() {
    let lab = Lab::new().await;
    let id = lab.add(own("https://one.example/a")).await;
    let end = |value: &'static str| lab.run(&id, "domain", value);
    lab.net.page("https://one.example/a", to(301, "/b?x#y"));
    lab.net.page("https://one.example/b", ok(NAMES));
    assert_eq!(end("a1.example").await["outcome"], "found");
    assert_eq!(lab.net.asked()[1].url, "https://one.example/b?x");
    for (place, why) in [
        ("http://one.example/b", "one.example"),
        ("file:///etc/passwd", ""),
        ("https://user@one.example/b", "one.example"),
        ("https://one.example/a", "redirects"),
    ] {
        lab.net.page("https://one.example/a", to(302, place));
        let end = lab.run(&id, "domain", "a2.example").await;
        assert_eq!(
            (&end["problem"], &end["detail"]),
            (&json!("refused"), &json!(why)),
            "{place}"
        );
        lab.net.asked();
    }
}

#[tokio::test]
async fn local_addresses_need_approval() {
    let lab = Lab::new().await;
    lab.net.page("http://", ok(NAMES));
    let id = lab.add(own("http://192.168.1.5:8080/x")).await;
    lab.run(&id, "domain", "x.example").await;
    let allow = |a: Value| json!({"source": id, "addresses": a});
    lab.call("source.allow_local", allow(json!(["http://192.168.1.5:8080"])))
        .await;
    lab.run(&id, "domain", "y.example").await;
    lab.net
        .page("http://192.168.1.5:8080/", to(302, "http://192.168.1.1/"));
    lab.run(&id, "domain", "z.example").await;
    // The adapter does the blocking and has its own tests. This checks what it is told.
    let allowed: Vec<bool> = lab.net.asked().iter().map(|q| q.allow_local).collect();
    assert_eq!(
        allowed,
        [false, true, true, false],
        "each address is approved by itself"
    );
    assert_eq!(
        lab.fails("source.allow_local", allow(json!(["nonsense"]))).await["code"],
        "invalid_value"
    );

    let mut record = lab.record("dns").await;
    record["dns"]["servers"] = json!(["192.168.1.1"]);
    let id = lab.add(record).await;
    let end = lab.run(&id, "domain", "x.example").await;
    assert_eq!(
        (&end["problem"], &end["detail"]),
        (&json!("local_address"), &json!("https://192.168.1.1"))
    );
    lab.call(
        "source.allow_local",
        json!({"source": id, "addresses": [end["detail"]]}),
    )
    .await;
    assert_eq!(
        lab.run(&id, "domain", "x.example").await["outcome"],
        "nothing_found"
    );
}

#[tokio::test]
async fn wrong_records_are_refused_with_every_flaw() {
    let lab = Lab::new().await;
    let record = json!({
        "name": " ", "kind": "http", "input": {"types": [], "pattern": "("},
        "requests": [
            {"id": "a", "url": "ftp://x.example/{{input.valeu}}", "take": {"x": "$["}},
            {"id": "a", "url": "https://{{input.value}}/", "headers": {"Host": "y", "X": "{{b.y}}"}}],
        "auth": {"credential": "", "place": "header", "sign_up": "javascript:alert(1)",
                 "sample": {"type": "domain", "value": "not a domain"}},
        "shares": ["ip"],
        "dns": {"records": ["AXFR"]},
        "mapping": [
            {"each": "$..a..b..c", "value": "$", "type": "domain", "verdict": true},
            {"each": "$", "value": "", "from": "nobody", "request": "c", "property": "p", "keep_matching": "[{{input.value}}"}],
        "limits": {"per_minute": 0, "timeout_seconds": 0, "retries": 9}
    });
    let error = lab.fails("source.add", json!({"record": record})).await;
    assert_eq!(error["code"], "flawed");
    let mut fields: Vec<String> = error["flaws"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| format!("{} {}", f["field"].as_str().unwrap(), f["flaw"].as_str().unwrap()))
        .collect();
    fields.sort();
    assert_eq!(
        fields,
        [
            "auth.credential missing",
            "auth.name missing",
            "auth.sample.type bad_value",
            "auth.sample.value bad_value",
            "auth.sign_up bad_address",
            "contact bad_value",
            "dns not_for_this_kind",
            "input.pattern bad_pattern",
            "input.types missing",
            "limits.per_minute out_of_range",
            "limits.retries out_of_range",
            "limits.timeout_seconds out_of_range",
            "mapping[0].each bad_path",
            "mapping[0].relation missing",
            "mapping[0].verdict not_for_this_kind",
            "mapping[1].from bad_reference",
            "mapping[1].keep_matching bad_pattern",
            "mapping[1].request bad_reference",
            "mapping[1].value missing",
            "name missing",
            "requests[0].take.x bad_path",
            "requests[0].url bad_placeholder",
            "requests[1].headers.Host bad_value",
            "requests[1].headers.X bad_placeholder",
            "requests[1].id duplicate",
            "shares bad_value",
        ]
    );
    let mut unknown = own("https://one.example/");
    unknown["surprise"] = true.into();
    assert_eq!(
        lab.fails("source.add", json!({"record": unknown})).await["code"],
        "bad_request"
    );
}

#[tokio::test]
async fn sources_are_shared_without_keys() {
    let lab = Lab::new().await;
    let mut record = own("https://one.example/?api_key=0f3a9c71be5d4426");
    let refused = lab.fails("source.add", json!({"record": record})).await;
    assert_eq!(
        refused,
        json!({"code": "holds_secret", "flaws": [{"field": "requests[0].url", "flaw": "looks_like_secret"}]})
    );
    // The user can override it, but has to confirm again on export.
    let added = lab
        .call("source.add", json!({"record": record, "no_secret": true}))
        .await;
    let of = json!({"source": added["row"]["id"]});
    assert_eq!(lab.fails("source.export", of).await["code"], "holds_secret");

    record["requests"][0]["url"] = "https://one.example/".into();
    let id = lab.add(record).await;
    lab.call(
        "source.allow_local",
        json!({"source": id, "addresses": ["http://10.0.0.1"]}),
    )
    .await;
    let text = lab.call("source.export", json!({"source": id})).await;
    let copy = lab.call("source.import", json!({"text": text})).await;
    assert_eq!(
        copy["row"]["enabled"], false,
        "one from somebody else must be looked at first"
    );
    assert_eq!(copy["local_addresses"], json!([]), "approvals are not shared");
    assert_eq!(copy["record"], lab.record(&id).await);
    let preview = lab
        .call("source.preview", json!({"record": copy["record"]}))
        .await;
    assert_eq!(
        preview,
        json!({"requests": 1, "hosts": ["https://one.example"], "credential": null})
    );

    let broken = lab
        .fails("source.import", json!({"text": "name: a\nkind: nonsense\n"}))
        .await;
    assert_eq!(
        (&broken["code"], &broken["flaws"][0]["flaw"]),
        (&json!("flawed"), &json!("unreadable"))
    );
    assert!(
        broken["flaws"][0]["field"].as_str().unwrap().starts_with("2:"),
        "{broken}"
    );
    let newer = lab
        .fails(
            "source.import",
            json!({"text": "schema: 9\nname: a\nnovelty: 1\n"}),
        )
        .await;
    assert_eq!(newer["code"], "newer_version");
}

#[tokio::test]
async fn links_and_chained_requests_work() {
    let lab = Lab::new().await;
    let link = json!({"name": "Page", "kind": "link", "input": {"types": ["username"]}, "link": "https://one.example/u/{{input.value}}?a={{input.value}}"});
    let id = lab.add(link).await;
    let page = |v: &str| json!({"source": id, "input": {"type": "username", "value": v}});
    assert_eq!(
        lab.call("source.link", page("a/b&c")).await,
        "https://one.example/u/a%2Fb%26c?a=a%2Fb%26c"
    );
    assert_eq!(lab.fails("source.link", page("..")).await["code"], "not_allowed");
    let none = json!({"source": id});
    assert_eq!(lab.fails("source.link", none).await["code"], "not_allowed");
    let plain =
        json!({"name": "Map", "kind": "link", "input": {"types": []}, "link": "https://one.example/map"});
    let plain = lab.add(plain).await;
    assert_eq!(
        lab.call("source.link", json!({"source": plain})).await,
        "https://one.example/map"
    );
    let unclear = json!({"name": "Map", "kind": "link", "input": {"types": []}, "link": "https://one.example/{{input.value}}"});
    assert_eq!(
        lab.call("source.check", json!({"record": unclear})).await,
        json!([{"field": "input.types", "flaw": "missing"}])
    );
    let entity = lab
        .call("entity.add", json!({"type": "username", "value": "x"}))
        .await;
    let run = json!({"source": id, "entity": entity["entities"][0]});
    assert_eq!(
        lab.fails("run.start", run).await["code"],
        "not_found",
        "there is nothing to run"
    );

    let chain = json!({
        "name": "Chain", "kind": "http",
        "input": {"types": ["domain"], "params": {"depth": "2"}},
        "requests": [
            {"id": "search", "url": "https://one.example/search", "query": {"q": "{{input.value}}"}, "take": {"id": "$.hits[0].id"}},
            {"id": "details", "method": "post", "url": "https://one.example/item/{{search.id}}", "body": {"json": {"n": 1, "depth": "{{param.depth}}"}}}],
        "mapping": [{"request": "details", "each": "$", "value": "$.owner", "type": "company", "relation": "owned_by",
                     "official": {"register": "lei", "number": "$.lei"}}]
    });
    let id = lab.add(chain).await;
    lab.net
        .page("https://one.example/search", ok(r#"{"hits":[{"id":"a b"}]}"#));
    lab.net.page(
        "https://one.example/item/",
        ok(r#"{"owner":"Pier Ltd","lei":"529900ABC"}"#),
    );
    assert_eq!(lab.run(&id, "domain", "x.example").await["outcome"], "found");
    let asked = lab.net.asked();
    assert_eq!(asked[1].url, "https://one.example/item/a%20b");
    assert_eq!(
        asked[1].body.as_deref(),
        Some(br#"{"depth":"2","n":1}"#.as_slice())
    );
    assert_eq!(lab.links().await, ["x.example owned_by Pier Ltd"]);
    // No second request if the first found nothing.
    lab.net.page("https://one.example/search", ok(r#"{"hits":[]}"#));
    assert_eq!(
        lab.run(&id, "domain", "y.example").await["outcome"],
        "nothing_found"
    );
    assert_eq!(lab.net.asked().len(), 1);
}

/// Requested addresses without the common prefix.
fn asked(lab: &Lab) -> Vec<String> {
    let all = lab.net.asked().into_iter();
    all.map(|q| q.url.replace("https://one.example/", "")).collect()
}

#[tokio::test]
async fn further_pages_are_read_until_there_are_none() {
    let lab = Lab::new().await;
    let names = |n: &str, next: &str| ok(format!(r#"{{"names":["{n}.example"],"next":"{next}"}}"#));
    let start = "https://one.example/";
    let paged = |url: &str, pages: Value| {
        let mut r = own(url);
        r["requests"][0]["pages"] = pages;
        r
    };
    lab.net.page(start, ok(r#"{"names":[]}"#));
    for (page, n) in [("0", "a"), ("50", "b")] {
        lab.net.page(&format!("{start}?from={page}&"), names(n, ""));
    }
    let by_number = json!({"by": "number", "start": 0, "step": 50});
    let id = lab
        .add(paged("https://one.example/?from={{page}}&x", by_number))
        .await;
    let end = lab.run(&id, "domain", "x.example").await;
    assert_eq!((&end["outcome"], &end["results"]), (&json!("found"), &json!(2)));
    assert_eq!(asked(&lab), ["?from=0&x", "?from=50&x", "?from=100&x"]);

    // Cursor pagination. The first request omits the parameter.
    let mut by_value = paged(start, json!({"by": "cursor", "next": "$.next", "most": 2}));
    by_value["requests"][0]["query"] = json!({"after": "{{page}}"});
    lab.net.page(start, names("c", "k 1"));
    lab.net.page(&format!("{start}?after=k+1"), names("d", "k2"));
    let id = lab.add(by_value.clone()).await;
    let end = lab.run(&id, "domain", "y.example").await;
    assert_eq!(asked(&lab), ["", "?after=k+1"]);
    // There is a third page, so the result is marked as partial.
    assert_eq!(
        (&end["outcome"], &end["problem"]),
        (&json!("partly_done"), &json!("result_limit"))
    );
    by_value["requests"][0]["pages"]["most"] = json!(9);
    lab.net.page(&format!("{start}?after=k2"), names("e", "k2"));
    let id = lab.add(by_value).await;
    let end = lab.run(&id, "domain", "z.example").await;
    assert_eq!((&end["outcome"], &end["results"]), (&json!("found"), &json!(3)));
    assert_eq!(asked(&lab).len(), 3, "the same value again is the end");

    // Next page by link, same host only.
    let by_link = paged(start, json!({"by": "link", "next": "$.next"}));
    lab.net.page(start, names("f", "/two?a=1"));
    lab.net
        .page(&format!("{start}two"), names("g", "https://other.example/three"));
    let id = lab.add(by_link).await;
    let end = lab.run(&id, "domain", "w.example").await;
    assert_eq!(asked(&lab), ["", "two?a=1"]);
    assert_eq!(
        (&end["outcome"], &end["problem"], &end["detail"]),
        (&json!("partly_done"), &json!("refused"), &json!("other.example"))
    );

    // The source ignores the page number and repeats itself.
    lab.net.page(start, names("h", ""));
    let by_number = json!({"by": "number", "most": 50});
    let id = lab.add(paged("https://one.example/?p={{page}}", by_number)).await;
    lab.run(&id, "domain", "v.example").await;
    assert_eq!(asked(&lab), ["?p=1", "?p=2"]);

    for (pages, field) in [
        (json!({"by": "number"}), "by"),
        (json!({"by": "cursor"}), "next"),
        (json!({"by": "link", "next": "$.a", "most": 0}), "most"),
    ] {
        let refused = lab
            .fails("source.add", json!({"record": paged(start, pages)}))
            .await;
        assert_eq!(refused["flaws"][0]["field"], format!("requests[0].pages.{field}"));
    }
}

#[tokio::test]
async fn replies_of_every_format_are_read() {
    let lab = Lab::new().await;
    let start = "https://one.example/";
    for (n, (format, body, each, value)) in [
        ("json_lines", "{\"a\":\"N.example\"}\n", "$[*]", "$.a"),
        ("csv", "ip;host\n192.0.2.1;N.example\n", "$[*]", "$.host"),
        ("xml", "<r><i n='N.example'/></r>", "$.r[0].i[*]", "$['@n']"),
        (
            "html",
            "<ul><li><a href=/>N.example</a>",
            "$..li[*]",
            "$.a[*]['#text']",
        ),
        ("text", "# list\nN.example\n", "$[*]", "$"),
    ]
    .into_iter()
    .enumerate()
    {
        lab.net.page(start, ok(body.replace('N', &format!("n{n}"))));
        let mut record = own(start);
        record["response"] = json!({"format": format});
        record["mapping"][0]["each"] = each.into();
        record["mapping"][0]["value"] = value.into();
        let id = lab.add(record).await;
        let end = lab.run(&id, "domain", "x.example").await;
        assert_eq!(
            (&end["outcome"], &end["results"]),
            (&json!("found"), &json!(1)),
            "{format}"
        );
        assert!(
            lab.links()
                .await
                .contains(&format!("x.example related_to n{n}.example")),
            "{format}"
        );
    }
    let mut record = own(start);
    record["response"] = json!({"columns": ["a", "a"]});
    let refused = lab.fails("source.add", json!({"record": record})).await;
    let flaws: Vec<_> = refused["flaws"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["flaw"].as_str().unwrap())
        .collect();
    assert_eq!(flaws, ["not_for_this_kind", "duplicate"]);
}

#[tokio::test]
async fn a_command_becomes_a_source_that_can_be_tried_at_once() {
    let lab = Lab::new().await;
    let text = "curl 'https://one.example/find?q=x.example' -H 'X-Api-Key: abc' -k";
    let draft = lab
        .call("source.from_curl", json!({"text": text, "value": "x.example"}))
        .await;
    assert_eq!(draft["left_out"], json!(["-k"]));
    let mut record = draft["record"].clone();
    assert_eq!(record["requests"][0]["query"], json!({"q": "{{input.value}}"}));

    // No mapping yet: no results, but the reply is available for picking values.
    lab.net.page("https://one.example/", ok(NAMES));
    let test = |record: &Value| json!({"record": record, "type": "domain", "value": "y.example"});
    let report = lab.call("source.test", test(&record)).await;
    assert_eq!(report["outcome"], "nothing_found");
    assert_eq!(report["replies"][0]["data"], json!({"names": ["a.example"]}));
    assert_eq!(asked(&lab), ["find?q=y.example"]);
    // Same with an incomplete rule. Rules depending on it are dropped too.
    record["mapping"] = json!([
        {"id": "a", "each": "$.names[*]", "value": "", "type": "domain", "relation": "related_to"},
        {"from": "a", "each": "$.names[*]", "value": "$", "type": "domain", "relation": "related_to"},
        {"each": "$.names[*]", "value": "$", "type": "domain", "relation": "related_to"}
    ]);
    let report = lab.call("source.test", test(&record)).await;
    assert_eq!(report["found"].as_array().unwrap().len(), 1);
    // Saving still validates everything.
    record["mapping"].as_array_mut().unwrap().drain(..2);
    let refused = lab.fails("source.add", json!({"record": record})).await;
    assert_eq!(
        (&refused["code"], &refused["flaws"][0]["field"]),
        (&json!("holds_secret"), &json!("requests[0].headers.X-Api-Key"))
    );
    record["requests"][0]["url"] = "".into();
    assert_eq!(lab.fails("source.test", test(&record)).await["code"], "flawed");
    assert_eq!(
        lab.fails("source.from_curl", json!({"text": "ls"})).await["code"],
        "flawed"
    );
}

#[tokio::test(start_paused = true)]
async fn a_phone_number_is_read_without_asking_anybody() {
    let lab = Lab::new().await;
    let mut record = lab.record("phone-number").await;
    let check = async |record: &Value| {
        let flaws = lab.call("source.check", json!({"record": record})).await;
        let fields = flaws.as_array().unwrap().iter().map(|f| f["field"].clone());
        fields.collect::<Vec<_>>()
    };
    for (field, value) in [("country", "XX"), ("country", "ua"), ("country", "")] {
        record["phone"][field] = value.into();
        assert_eq!(check(&record).await, ["phone.country"], "{value}");
    }
    record["phone"]["country"] = "UA".into();
    assert!(check(&record).await.is_empty());
    let mut other = record.clone();
    other["input"]["types"] = json!(["phone", "email"]);
    other["requests"] = json!([{"id": "main", "url": "https://x.example/"}]);
    assert_eq!(check(&other).await, ["requests", "input.types"]);

    // National numbers depend on the country set in the record.
    let id = lab.add(record).await;
    let end = lab.run(&id, "phone", "044 123-45-67").await;
    assert_eq!(end["outcome"], "found", "{end}");
    assert_eq!(lab.links().await, ["0441234567 same_number +380441234567"]);
    let facts = lab.properties("0441234567").await;
    assert_eq!(facts, ["country=UA", "number_type=fixed_line"]);
    let entities = lab.call("entity.list", json!({})).await;
    let detail = lab.call("entity.get", json!({"entity": entities[0]["id"]})).await;
    let claims = detail["claims"].as_array().unwrap();
    let said: Vec<_> = claims.iter().filter(|c| !c["property"].is_null()).collect();
    assert!(said.iter().all(|c| c["confidence"] == "possible"), "{said:?}");
    let reply = lab.call("claim.reply", json!({"claim": said[0]["id"]})).await;
    assert!(reply.to_string().contains("+380441234567"), "{reply}");
    assert!(lab.net.asked().is_empty());
}

#[tokio::test]
async fn a_page_can_say_how_much_is_owned() {
    let lab = Lab::new().await;
    let sources = lab.call("source.list", json!({})).await;
    let saved = lab
        .call("entity.add", json!({"type": "company", "value": "Example Ltd"}))
        .await;
    let result = |share: &str| {
        json!({"source": sources[0]["id"], "entity": saved["entities"][0], "result": {
            "page": "https://register.example/7", "found": [{"type": "person", "value": "Made-up Owner"}],
            "relation": "owned_by", "share": share, "fact": null, "quote": null, "confidence": "likely"
        }})
    };
    assert_eq!(
        lab.fails("page.add", result("half")).await["code"],
        "invalid_value"
    );
    lab.call("page.add", result("12,5")).await;
    assert_eq!(lab.shares().await, ["owned_by 12.5"]);
}
