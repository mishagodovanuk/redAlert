//! Pack updates, from signature to library.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed test should stop")]

use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use osint_api::Api;
use osint_engine::{Engine, Http, HttpReply, HttpRequest, Pending, Ports, Problem, SourceError, SystemClock};
use osint_kinds::AllKinds;
use osint_library::{LibraryFile, Origin};
use osint_platform::{SessionKeys, Web};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
};

const ADDRESS: &str = "https://updates.example/newest.pack";

fn key(byte: u8) -> Ed25519KeyPair {
    Ed25519KeyPair::from_seed_unchecked(&[byte; 32]).unwrap()
}
fn public(byte: u8) -> [u8; 32] {
    key(byte).public_key().as_ref().try_into().unwrap()
}
fn sign(byte: u8, body: &str) -> String {
    let signature = key(byte).sign(format!("osint default sources 1\n{body}").as_bytes());
    format!("{}\n{body}", STANDARD.encode(signature))
}
fn pack(number: u32, sources: &Value) -> String {
    sign(
        7,
        &json!({"number": number, "made": "2027-01-01", "sources": sources}).to_string(),
    )
}

#[derive(Default)]
struct Net {
    pages: Mutex<Vec<(String, HttpReply)>>,
    asked: Mutex<Vec<HttpRequest>>,
}
struct Wire(Arc<Net>);
impl Http for Wire {
    fn send(&self, q: HttpRequest) -> Pending<'_, Result<HttpReply, SourceError>> {
        let pages = self.0.pages.lock().unwrap();
        let reply = pages.iter().find(|(url, _)| *url == q.url).map(|p| p.1.clone());
        drop(pages);
        self.0.asked.lock().unwrap().push(q);
        Box::pin(async move { reply.ok_or_else(|| Problem::Unavailable.into()) })
    }
}

struct Lab {
    api: Api,
    net: Arc<Net>,
    folder: tempfile::TempDir,
}

fn open(folder: &Path, net: &Arc<Net>, trusted: u8) -> Api {
    let origin = Origin::of_this_app()
        .unwrap()
        .trusting(Some(ADDRESS), &[public(trusted)]);
    let library = LibraryFile::with(&folder.join("library.sqlite"), Arc::new(SystemClock), origin).unwrap();
    let web = Arc::new(Web::new().unwrap());
    Api::new(Engine::new(Ports {
        library: Some(Arc::new(library)),
        kinds: Some(Arc::new(AllKinds::new(web.clone(), web))),
        secrets: Some(Arc::new(SessionKeys::default())),
        http: Some(Arc::new(Wire(Arc::clone(net)))),
        ..Ports::default()
    }))
}

impl Lab {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let net = Arc::new(Net::default());
        let api = open(folder.path(), &net, 7);
        Self { api, net, folder }
    }
    async fn ask(&self, op: &str, args: Value) -> Result<Value, String> {
        match self.api.call(json!({"op": op, "args": args})).await {
            Ok(r) => Ok(serde_json::to_value(r).unwrap()["data"].take()),
            Err(e) => Err(serde_json::to_value(e).unwrap()["code"]
                .as_str()
                .unwrap()
                .to_owned()),
        }
    }
    async fn call(&self, op: &str, args: Value) -> Value {
        self.ask(op, args).await.unwrap_or_else(|e| panic!("{op}: {e}"))
    }
    async fn record(&self, id: &str) -> (Value, Value) {
        let mut e = self.call("source.get", json!({"source": id})).await;
        (e["record"].take(), e["row"]["revision"].take())
    }
    /// YAML of a default source with a change.
    async fn changed(&self, id: &str, change: impl FnOnce(&mut Value)) -> String {
        let (mut record, _) = self.record(id).await;
        change(&mut record);
        let yaml = self.call("source.yaml", json!({"record": record})).await;
        yaml.as_str().unwrap().to_owned()
    }
    async fn edit(&self, id: &str, change: impl FnOnce(&mut Value)) {
        let (mut record, base) = self.record(id).await;
        change(&mut record);
        let args = json!({"source": id, "base": base, "record": record});
        self.call("source.update", args).await;
    }
    async fn others(&self) -> [String; 2] {
        let all = self.call("source.list", json!({})).await;
        let mut ids = all.as_array().unwrap().iter().filter(|s| s["kind"] == "http");
        let mut next = || loop {
            let id = ids.next().unwrap()["id"].as_str().unwrap();
            if id != "rdap" {
                return id.to_owned();
            }
        };
        [next(), next()]
    }
    async fn read(&self, file: &str) -> Result<Value, String> {
        self.ask("update.check", json!({"file": file})).await
    }
}

const PAGE: &str = "schema: 1\nname: A page\nkind: link\ninput: {types: []}\nlink: https://new.example/\n";

#[tokio::test]
async fn only_a_pack_of_the_project_counts() {
    let lab = Lab::new();
    let good = pack(2, &json!({"a-page": PAGE}));
    let bad = "bad_signature".to_owned();
    for file in [
        good.replace("new.example", "bad.example"),
        good.replace("\"number\":2", "\"number\":3"),
        sign(8, good.split_once('\n').unwrap().1),
        good.split_once('\n').unwrap().1.to_owned(),
        format!("\n{good}"),
        String::new(),
    ] {
        assert_eq!(lab.read(&file).await, Err(bad.clone()));
    }
    // Signature without the domain prefix.
    let body = good.split_once('\n').unwrap().1;
    let other = STANDARD.encode(key(7).sign(body.as_bytes()));
    assert_eq!(lab.read(&format!("{other}\n{body}")).await, Err(bad));
    assert_eq!(lab.call("update.check", json!({})).await["number"], 1);

    let offers = lab.read(&good).await.unwrap()["offers"].take();
    assert_eq!(offers.as_array().unwrap().len(), 1);
    assert_eq!(
        (&offers[0]["id"], &offers[0]["kind"]),
        (&json!("a-page"), &json!("new"))
    );
    // Downgrades are refused, also after a restart. The same version is fine.
    let old = pack(1, &json!({}));
    assert_eq!(lab.read(&old).await, Err("old_pack".to_owned()));
    let again = Lab {
        api: open(lab.folder.path(), &lab.net, 7),
        net: Arc::clone(&lab.net),
        folder: tempfile::tempdir().unwrap(),
    };
    assert_eq!(again.read(&old).await, Err("old_pack".to_owned()));
    assert!(again.read(&good).await.is_ok());
    // A stored pack is only valid as long as its key is trusted.
    let other_key = Lab {
        api: open(lab.folder.path(), &lab.net, 9),
        net: Arc::clone(&lab.net),
        folder: tempfile::tempdir().unwrap(),
    };
    assert_eq!(other_key.call("update.check", json!({})).await["number"], 1);
}

#[tokio::test]
async fn what_the_tool_signs_is_read() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/updates/signed-by-the-tool.pack");
    let found = Lab::new().read(&fs::read_to_string(file).unwrap()).await.unwrap();
    assert_eq!(found["offers"][0]["name"], "Сторінка");
}

#[tokio::test]
async fn updates_leave_alone_what_the_user_did() {
    let lab = Lab::new();
    // Any two other API sources.
    let [moves, stays] = &lab.others().await;
    let news = json!({
        "a-page": PAGE,
        moves: lab.changed(moves, |r| {
            r["name"] = "Moved".into();
            r["requests"][0]["url"] = "https://moved.example/".into();
        }).await,
        "dns": lab.changed("dns", |r| {
            r["website"] = "https://dns.example/".into();
            r["tags"] = json!(["fast"]);
        }).await,
        "rdap": lab.changed("rdap", |r| r["name"] = "RDAP 2".into()).await,
        stays: lab.changed(stays, |_| {}).await,
        "from-the-future": "schema: 99\nname: Later\n",
        "a-script": "schema: 1\nname: S\nkind: script\ninput: {types: [domain]}\nscript: {program: python, arguments: [main.py]}\n",
        "with-a-key": "schema: 1\nname: K\nkind: link\ninput: {types: []}\nlink: https://a.example/?api_key=abc123def456ghi789\n",
    });
    lab.edit("dns", |r| {
        r["name"] = "My DNS".into();
        r["tags"] = json!(["mine"]);
    })
    .await;
    lab.call("source.delete", json!({"source": "rdap"})).await;
    lab.call("source.enable", json!({"source": moves, "on": false}))
        .await;

    let found = lab.read(&pack(2, &news)).await.unwrap();
    assert_eq!(
        found["skipped"],
        json!(["a-script", "from-the-future", "with-a-key"])
    );
    let offer = |id: &str| {
        let all = found["offers"].as_array().unwrap();
        all.iter().find(|o| o["id"] == id).cloned()
    };
    assert_eq!(
        found["offers"].as_array().unwrap().len(),
        3,
        "nothing for the deleted and the same one"
    );
    let moved = offer(moves).unwrap();
    assert_eq!(moved["kind"], "changed");
    assert_eq!(moved["new_hosts"], json!(["https://moved.example"]));
    let dns = offer("dns").unwrap();
    assert_eq!((&dns["kind"], &dns["name"]), (&json!("edited"), &json!("My DNS")));
    let fields: Vec<_> = dns["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| &f["field"])
        .collect();
    assert_eq!(fields, ["tags", "website"], "the name changed only here");

    let take = |all: Value| lab.ask("update.take", json!({"number": 2, "take": all}));
    let (old, _) = lab.record("dns").await;
    let page = json!({"of": "source", "id": "a-page"});
    // One invalid choice rejects all.
    for (bad, why) in [
        (
            json!({"of": "source", "id": "dns", "base": dns["base"]}),
            "not_allowed",
        ),
        (
            json!({"of": "source", "id": "dns", "base": dns["base"], "fields": ["name"]}),
            "not_allowed",
        ),
        (
            json!({"of": "source", "id": "dns", "base": 1, "fields": ["website"]}),
            "changed",
        ),
        (json!({"of": "source", "id": moves}), "changed"),
        (
            json!({"of": "source", "id": "rdap", "base": moved["base"]}),
            "changed",
        ),
        (json!({"of": "source", "id": "with-a-key"}), "not_found"),
        (json!({"of": "source", "id": "a-script"}), "not_found"),
        (page.clone(), "not_allowed"),
    ] {
        assert_eq!(take(json!([page, bad])).await, Err(why.to_owned()), "{bad}");
    }
    assert_eq!(lab.record("dns").await.0, old);
    assert_eq!(
        lab.ask("source.get", json!({"source": "a-page"})).await,
        Err("not_found".to_owned())
    );

    let all = json!([page, {"of": "source", "id": moves, "base": moved["base"]}, {"of": "source", "id": "dns", "base": dns["base"], "fields": ["website"]}]);
    assert_eq!(take(all).await, Ok(json!(3)));
    let (now, _) = lab.record("dns").await;
    assert_eq!((&now["name"], &now["tags"]), (&json!("My DNS"), &json!(["mine"])));
    assert_eq!(now["website"], "https://dns.example/");
    let moved = lab.call("source.get", json!({"source": moves})).await;
    assert_eq!(
        (&moved["record"]["name"], &moved["row"]["enabled"]),
        (&json!("Moved"), &json!(false))
    );

    // Skipped changes are offered again, unless the user makes them by hand.
    let left = lab.call("update.check", json!({})).await["offers"].take();
    assert_eq!(left.as_array().unwrap().len(), 1);
    assert_eq!(left[0]["fields"][0]["field"], "tags");
    lab.edit("dns", |r| r["tags"] = json!(["fast"])).await;
    assert_eq!(lab.call("update.check", json!({})).await["offers"], json!([]));
    // Updates can be rolled back like any edit.
    let history = lab.call("source.history", json!({"source": moves})).await;
    let first = history.as_array().unwrap().last().unwrap()["revision"].clone();
    lab.call("source.rollback", json!({"source": moves, "revision": first}))
        .await;
    assert_ne!(lab.record(moves).await.0["name"], "Moved");
    lab.call("source.purge", json!({"source": "rdap"})).await;
    lab.api.call(json!({"op": "source.defaults"})).await.unwrap();
    assert_eq!(lab.record("rdap").await.0["name"], "RDAP 2");
}

/// Takes one updated, one edited, one deleted and one new entry of a kind.
async fn updates_of(one: &str, list: &str, add: Value, field: &str, values: [Value; 2]) {
    let lab = Lab::new();
    let all = lab.call(&format!("{one}.list"), Value::Null).await;
    let rows: Vec<Value> = all.as_array().unwrap()[..3].to_vec();
    let id = |i: usize| rows[i]["id"].as_str().unwrap().to_owned();
    let yaml = async |change: &dyn Fn(&mut Value), record: &Value| {
        let mut record = record.clone();
        change(&mut record);
        let text = lab.call(&format!("{one}.yaml"), json!({one: record})).await;
        text.as_str().unwrap().to_owned()
    };
    let newer = |r: &mut Value| {
        r[field] = values[0].clone();
        r["description"] = "Newer".into();
    };
    let mut news = serde_json::Map::new();
    for (i, r) in rows.iter().enumerate() {
        news.insert(id(i), yaml(&newer, &r[one]).await.into());
    }
    news.insert("a-new-one".to_owned(), yaml(&|_| (), &add).await.into());
    news.insert("from-the-future".to_owned(), "name: Later\nbranches: 1\n".into());
    news.insert(
        "empty".to_owned(),
        "name: ''\ninput: []\nsteps: []\ntypes: []\n".into(),
    );
    let body = json!({"number": 2, "made": "2027-01-01", "sources": {}, list: news});
    let pack = sign(7, &body.to_string());

    let mut mine = rows[1][one].clone();
    mine[field] = values[1].clone();
    let args = json!({"id": id(1), "base": 1, one: mine});
    lab.call(&format!("{one}.update"), args).await;
    lab.call(&format!("{one}.delete"), json!({"id": id(2)})).await;
    let found = lab.read(&pack).await.unwrap();
    assert_eq!(found["skipped"], json!(["empty", "from-the-future"]));
    let offers = found["offers"].as_array().unwrap();
    assert!(offers.iter().all(|o| o["of"] == one && o["does"].is_null()));
    let offer = |id: &str| offers.iter().find(|o| o["id"] == id).unwrap();
    assert_eq!(offers.len(), 3, "nothing for the deleted one");
    assert_eq!(offer("a-new-one")["kind"], "new");
    assert_eq!(offer(&id(0))["kind"], "changed");
    assert_eq!(offer(&id(1))["kind"], "edited");

    let take = |all: Value| lab.ask("update.take", json!({"number": 2, "take": all}));
    let new = json!({"of": one, "id": "a-new-one"});
    for (bad, why) in [
        (json!({"of": one, "id": id(1), "base": 2}), "not_allowed"),
        (
            json!({"of": one, "id": id(1), "base": 2, "fields": ["name"]}),
            "not_allowed",
        ),
        (json!({"of": one, "id": id(0), "base": 9}), "changed"),
        (json!({"of": one, "id": id(2), "base": 1}), "changed"),
        (json!({"of": one, "id": "empty"}), "not_found"),
        (json!({"of": "source", "id": "a-new-one"}), "not_found"),
        (new.clone(), "not_allowed"),
    ] {
        assert_eq!(take(json!([new, bad])).await, Err(why.to_owned()), "{bad}");
    }
    let now = async |id: &str| {
        let all = lab.call(&format!("{one}.list"), Value::Null).await;
        all.as_array().unwrap().iter().find(|r| r["id"] == id).cloned()
    };
    assert_eq!(now("a-new-one").await, None, "all or nothing");
    let all = json!([new, {"of": one, "id": id(0), "base": 1}, {"of": one, "id": id(1), "base": 2, "fields": ["description"]}]);
    assert_eq!(take(all).await, Ok(json!(3)));
    assert_eq!(now(&id(0)).await.unwrap()[one][field], values[0]);
    let kept = now(&id(1)).await.unwrap();
    assert_eq!(
        (&kept[one][field], &kept[one]["description"]),
        (&values[1], &json!("Newer"))
    );
    assert!(now("a-new-one").await.is_some());
    let history = lab.call(&format!("{one}.history"), json!({"id": id(0)})).await;
    assert_eq!(
        history[1][one], rows[0][one],
        "the version before the update is kept"
    );

    // What was not taken is offered again. Deleted ones come back only on request.
    let left = lab.call("update.check", json!({})).await["offers"].take();
    assert_eq!(left.as_array().unwrap().len(), 1);
    assert_eq!(left[0]["fields"][0]["field"], field);
    for gone in [id(2), "a-new-one".to_owned()] {
        let _ = lab.ask(&format!("{one}.delete"), json!({"id": gone})).await;
        lab.call(&format!("{one}.purge"), json!({"id": gone})).await;
    }
    let left = lab.call("update.check", json!({})).await["offers"].take();
    assert_eq!(left.as_array().unwrap().len(), 1, "still deleted");
    let back = lab.api.call(json!({"op": format!("{one}.defaults")})).await;
    assert_eq!(serde_json::to_value(back.unwrap()).unwrap()["data"], 2);
    assert_eq!(
        now(&id(2)).await.unwrap()[one][field],
        values[0],
        "in its newest form"
    );
}

#[tokio::test]
async fn packs_carry_recipes() {
    let add = json!({"name": "New", "input": ["domain"], "steps": [{"sources": ["dns", "not-here"]}]});
    let step = |id: &str| json!([{"sources": [id], "types": [], "most": 10}]);
    updates_of(
        "recipe",
        "recipes",
        add.clone(),
        "steps",
        [step("dns"), step("rdap")],
    )
    .await;

    let lab = Lab::new();
    let text = lab.call("recipe.yaml", json!({"recipe": add})).await;
    let body = json!({"number": 2, "made": "2027-01-01", "sources": {}, "recipes": {"a": text}});
    let found = lab.read(&sign(7, &body.to_string())).await.unwrap();
    assert_eq!(found["offers"][0]["missing"], json!(["not-here"]));
}

#[tokio::test]
async fn packs_carry_rules() {
    let add = json!({"name": {"en": "New", "uk": "Нове"}, "types": ["domain"], "common": {"types": ["ip"]}, "at_least": 2});
    updates_of("rule", "rules", add, "at_least", [json!(40), json!(50)]).await;
}

#[tokio::test]
async fn some_sources_arrive_switched_off() {
    let lab = Lab::new();
    let body = json!({"number": 2, "made": "2027-01-01", "sources": {"a-page": PAGE, "b-page": PAGE}, "off": ["b-page", "rdap"]});
    let offers = lab.read(&sign(7, &body.to_string())).await.unwrap()["offers"].take();
    let off = |id: &str| offers.as_array().unwrap().iter().find(|o| o["id"] == id).unwrap()["off"].clone();
    assert_eq!((off("a-page"), off("b-page")), (json!(false), json!(true)));
    let take = json!([{"of": "source", "id": "a-page"}, {"of": "source", "id": "b-page"}]);
    lab.call("update.take", json!({"number": 2, "take": take})).await;
    let on = async |id: &str| {
        let rows = lab.call("source.list", json!({})).await;
        let row = rows.as_array().unwrap().iter().find(|r| r["id"] == id);
        row.unwrap()["enabled"].clone()
    };
    assert_eq!(
        (on("a-page").await, on("b-page").await),
        (json!(true), json!(false))
    );
    // Existing sources keep their state.
    assert_eq!(on("rdap").await, true);
    // Restored from the trash like a new one.
    for id in ["a-page", "b-page"] {
        lab.call("source.enable", json!({"source": id, "on": true})).await;
        lab.call("source.delete", json!({"source": id})).await;
    }
    lab.api.call(json!({"op": "source.defaults"})).await.unwrap();
    assert_eq!(
        (on("a-page").await, on("b-page").await),
        (json!(true), json!(false))
    );
}

#[tokio::test]
async fn a_download_follows_only_safe_addresses() {
    let lab = Lab::new();
    let page = |url: &str, status, location: Option<&str>, body: &str| {
        let reply = HttpReply {
            status,
            location: location.map(str::to_owned),
            body: body.into(),
            ..HttpReply::default()
        };
        lab.net.pages.lock().unwrap().insert(0, (url.to_owned(), reply));
    };
    let check = || lab.ask("update.check", json!({"download": true}));
    let failed = Err("download_failed".to_owned());
    assert_eq!(lab.call("update.check", json!({})).await["can_download"], true);
    assert!(
        lab.net.asked.lock().unwrap().is_empty(),
        "nobody is asked without a wish"
    );
    assert_eq!(check().await, failed);
    page(ADDRESS, 404, None, "");
    assert_eq!(check().await, failed);
    page(ADDRESS, 302, Some("http://updates.example/x"), "");
    assert_eq!(check().await, failed);
    page(ADDRESS, 302, Some(ADDRESS), "");
    assert_eq!(check().await, failed);
    page(ADDRESS, 200, None, "<html>");
    assert_eq!(check().await, Err("bad_signature".to_owned()));
    lab.net.asked.lock().unwrap().clear();
    page(ADDRESS, 302, Some("/files/2"), "");
    page(
        "https://updates.example/files/2",
        200,
        None,
        &pack(2, &json!({"a-page": PAGE})),
    );
    assert_eq!(check().await.unwrap()["offers"][0]["id"], "a-page");
    let asked = lab.net.asked.lock().unwrap();
    assert!(
        asked
            .iter()
            .all(|q| !q.allow_local && q.headers.is_empty() && q.body.is_none())
    );
}

#[tokio::test]
async fn a_newer_version_is_only_named() {
    let lab = Lab::new();
    assert_eq!(
        lab.ask("app.newer", Value::Null).await,
        Err("download_failed".to_owned())
    );
    let first = lab.net.asked.lock().unwrap().remove(0);
    assert!(first.url.starts_with("https://") && first.headers.is_empty() && first.body.is_none());

    let answer = |text: String| {
        let reply = HttpReply {
            status: 200,
            body: text.into(),
            ..HttpReply::default()
        };
        *lab.net.pages.lock().unwrap() = vec![(first.url.clone(), reply)];
    };
    let release = |tag: &str, draft: bool| {
        json!({"tag_name": tag, "draft": draft, "prerelease": true, "published_at": "2031-05-06T07:08:09Z",
               "html_url": "https://bad.example/", "assets": []})
    };
    answer(json!([release("v99.0.0-beta.1", false), release("v99.1.0", true)]).to_string());
    let found = lab.call("app.newer", Value::Null).await;
    assert_eq!(found, json!({"version": "99.0.0-beta.1", "day": "2031-05-06"}));
    answer("[]".to_owned());
    assert_eq!(lab.call("app.newer", Value::Null).await, Value::Null);
    answer("<html>".to_owned());
    assert_eq!(
        lab.ask("app.newer", Value::Null).await,
        Err("download_failed".to_owned())
    );
}
