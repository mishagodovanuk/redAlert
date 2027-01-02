//! Downloaded lists.

use super::*;
use rusqlite::Connection;
use std::sync::LazyLock;

/// A default list source and its download address, taken from the fixtures.
static LIST: LazyLock<(String, String)> = LazyLock::new(|| {
    let cases: Vec<Value> = serde_json::from_slice(&fixture("cases.json")).unwrap();
    let case = cases
        .iter()
        .find(|c| c["replies"][0]["file"] == "lists/us.xml")
        .unwrap();
    let text = |v: &Value| v.as_str().unwrap().to_owned();
    (text(&case["source"]), text(&case["replies"][0]["start"]))
});
const LISTED: &str = "Oleksiy Volodymyrovych PRYKLADENKO";
const NAME: &str = "Олексій Прикладенко";

async fn with_list() -> Lab {
    let lab = Lab::new().await;
    lab.net.page(&LIST.1, ok(fixture("lists/us.xml")));
    lab
}

async fn state(lab: &Lab) -> Value {
    lab.call("list.state", json!({"sources": [LIST.0]})).await[0].take()
}

/// Ages the saved list, so the next lookup updates it.
fn let_it_grow_old(lab: &Lab) {
    // The engine uses the system clock, so change the list instead.
    list_file(lab)
        .execute("UPDATE lists SET fetched = fetched - 9 * 24 * 3600000", [])
        .unwrap();
    // The download is cached for an hour as well.
    let replies = Connection::open(lab.folder.path().join("replies.sqlite")).unwrap();
    replies.execute("DELETE FROM replies", []).unwrap();
}

fn list_file(lab: &Lab) -> Connection {
    Connection::open(lab.folder.path().join("lists.sqlite")).unwrap()
}

#[tokio::test]
async fn a_list_is_fetched_once_and_nobody_learns_who_was_looked_up() {
    let lab = with_list().await;
    assert_eq!(state(&lab).await["list"], Value::Null);
    let end = lab.run(&LIST.0, "person", NAME).await;
    assert_eq!(end["outcome"], "found", "{end}");
    let end = lab.run(&LIST.0, "company", "Primertorg").await;
    assert_eq!(end["outcome"], "found", "{end}");
    let asked = lab.net.asked();
    assert_eq!(asked.len(), 1, "one download serves every lookup");
    assert!(
        asked[0].body.is_none() && !asked[0].url.contains('?'),
        "{asked:?}"
    );
    let now = state(&lab).await;
    assert_eq!(
        (&now["list"]["entries"], &now["list"]["dated"]),
        (&json!(2), &json!("12/18/2026"))
    );
    // The input must not appear in the list store or the cache.
    for file in [
        "lists.sqlite",
        "lists.sqlite-wal",
        "replies.sqlite",
        "replies.sqlite-wal",
    ] {
        let bytes = fs::read(lab.folder.path().join(file)).unwrap_or_default();
        let has = |t: &str| bytes.windows(t.len()).any(|w| w == t.as_bytes());
        assert!(!has(NAME) && !has("Primertorg"), "{file}");
    }
}

async fn only_addresses_from_sources_open(lab: &Lab) {
    let all = lab.call("entity.list", json!({})).await;
    let by = |e: &&Value| e["value"] == LISTED || e["display"] == LISTED;
    let id = all.as_array().unwrap().iter().find(by).unwrap()["id"].clone();
    let typed = json!({"entity": id, "name": "website", "value": "https://typed.example/"});
    lab.call("property.add", typed).await;
    let details = lab.call("entity.get", json!({"entity": id})).await;
    let claim = |property: &str| {
        let claims = details["claims"].as_array().unwrap();
        let c = claims.iter().find(|c| c["property"] == property).unwrap();
        json!({"claim": c["id"]})
    };
    let page = lab.call("claim.page", claim("official_entry")).await;
    assert!(page.as_str().unwrap().ends_with("id=990001"), "{page}");
    for refused in ["website", "occupation"] {
        let e = lab.fails("claim.page", claim(refused)).await;
        assert_eq!(e["code"], "not_allowed", "{refused}");
    }
    assert_eq!(
        lab.fails("claim.page", json!({"claim": 99_999})).await["code"],
        "not_found"
    );
}

#[tokio::test]
async fn a_match_says_why_and_is_never_more_than_possible() {
    let lab = with_list().await;
    let saved = lab
        .call("entity.add", json!({"type": "person", "value": NAME}))
        .await;
    let entity = &saved["entities"][0];
    for (name, value) in [("born", "1971-03-12"), ("country", "UA")] {
        let args = json!({"entity": entity, "name": name, "value": value});
        lab.call("property.add", args).await;
    }
    let args = json!({"source": LIST.0, "entity": entity});
    let job = lab.call("run.start", args).await;
    let end = lab.call("job.wait", json!({"job": job[0]})).await;
    assert_eq!(end["outcome"], "found", "{end}");
    let facts = lab.properties(LISTED).await;
    for fact in [
        "born=12 Mar 1971",
        "country=UA",
        "occupation=Made-up Minister",
        "other_name=Maksym PRIKLADNY",
        "sanctions_program=EXAMPLE-EO1",
    ] {
        assert!(facts.iter().any(|f| f == fact), "{fact}: {facts:?}");
    }
    let entry = facts.iter().find(|f| f.starts_with("official_entry=https://"));
    assert!(entry.unwrap().ends_with("id=990001"));
    only_addresses_from_sources_open(&lab).await;
    let why = facts.iter().find_map(|f| f.strip_prefix("name_match=")).unwrap();
    let parts: Vec<&str> = why.splitn(3, " | ").collect();
    assert_eq!(parts[1], "other_spelling, part_missing, born_same, country_same");
    assert_eq!(
        parts[2],
        "Олексій Прикладенко = Oleksiy Volodymyrovych PRYKLADENKO"
    );
    let score: u8 = parts[0].parse().unwrap();
    assert!((93..=99).contains(&score), "{score}");
    let links = lab.call("link.list", json!({})).await;
    let claims = lab.call("link.claims", json!({"link": links[0]["id"]})).await;
    assert_eq!(claims[0]["confidence"], "possible");
    // The evidence contains the matched entry, not the whole list.
    let detail = lab.call("entity.list", json!({})).await;
    let listed = detail
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["display"] == LISTED)
        .unwrap();
    let detail = lab.call("entity.get", json!({"entity": listed["id"]})).await;
    let mut claims = detail["claims"].as_array().unwrap().iter();
    let claim = claims.find(|c| c["property"] == "name_match").unwrap();
    let reply = lab.call("claim.reply", json!({"claim": claim["id"]})).await;
    let reply = reply.to_string();
    assert!(reply.contains("990001") && !reply.contains("990002"), "{reply}");
}

#[tokio::test]
async fn other_names_are_searched_and_unknown_letters_are_reported() {
    let lab = with_list().await;
    let add = async |name: &str| {
        let args = json!({"type": "person", "value": name});
        lab.call("entity.add", args).await["entities"][0].clone()
    };
    let search = async |entity: &Value| {
        let args = json!({"source": LIST.0, "entity": entity});
        let job = lab.call("run.start", args).await;
        lab.call("job.wait", json!({"job": job[0]})).await
    };
    let also = async |entity: &Value, name: &str| {
        let args = json!({"entity": entity, "name": "other_name", "value": name});
        lab.call("property.add", args).await;
    };
    let known = add("Zoriana Nevidoma").await;
    assert_eq!(search(&known).await["outcome"], "nothing_found");
    also(&known, NAME).await;
    assert_eq!(search(&known).await["outcome"], "found");
    let facts = lab.properties(LISTED).await;
    let why = facts.iter().find_map(|f| f.strip_prefix("name_match=")).unwrap();
    assert!(
        why.contains("other_name") && why.ends_with(&format!("{NAME} = {LISTED}")),
        "{why}"
    );

    // Silence would look like an all-clear.
    let unread = add("محمد المثالي").await;
    let end = search(&unread).await;
    assert_eq!(
        (&end["outcome"], &end["problem"]),
        (&json!("could_not_check"), &json!("name_not_read")),
        "{end}"
    );
    also(&unread, "Mukhammad al-Mithali").await;
    assert_eq!(search(&unread).await["outcome"], "nothing_found");

    // Names of an entry the user joined count as well.
    let (kept, joined) = (add("Vigadana Osoba").await, add("Oleksii Prykladenko").await);
    lab.call(
        "entity.merge",
        json!({"keep": kept, "other": joined, "reason": "same"}),
    )
    .await;
    assert_eq!(search(&kept).await["outcome"], "found");
}

#[tokio::test(start_paused = true)]
async fn a_broken_download_keeps_the_old_list_and_says_so() {
    let lab = with_list().await;
    lab.run(&LIST.0, "person", NAME).await;
    let whole = fixture("lists/us.xml");
    let cut = whole[..whole.len() - 40].to_vec();
    for (page, why) in [
        (ok(cut), "bad_reply"),
        (ok(fixture("lists/maintenance.html")), "bad_reply"),
        (status(503), "unavailable"),
    ] {
        lab.net.page(&LIST.1, page);
        let update = lab.call("list.update", json!({"source": LIST.0})).await;
        assert_eq!(
            (&update["problem"], &update["list"]["entries"]),
            (&json!(why), &json!(2)),
            "{update}"
        );
    }
    // Still fresh.
    let end = lab.run(&LIST.0, "person", "Ada Muster").await;
    assert_eq!(end["outcome"], "nothing_found");

    let_it_grow_old(&lab);
    let end = lab.run(&LIST.0, "person", "Alexey Prikladenko").await;
    assert_eq!(
        (&end["outcome"], &end["problem"]),
        (&json!("partly_done"), &json!("old_list")),
        "{end}"
    );
    assert_eq!(
        end["detail"].as_str().unwrap().len(),
        10,
        "the day of the old list"
    );
    let end = lab.run(&LIST.0, "person", "Ada Muster").await;
    assert_eq!(
        (&end["outcome"], &end["problem"]),
        (&json!("could_not_check"), &json!("old_list")),
        "an old list never clears anybody: {end}"
    );
    lab.net.page(&LIST.1, ok(whole));
    let update = lab.call("list.update", json!({"source": LIST.0})).await;
    assert_eq!(update["problem"], Value::Null);
    let end = lab.run(&LIST.0, "person", "Ada Muster").await;
    assert_eq!(end["outcome"], "nothing_found");
}

#[tokio::test]
async fn trying_out_a_change_leaves_the_saved_list_alone() {
    let lab = with_list().await;
    lab.run(&LIST.0, "person", NAME).await;
    let before = state(&lab).await;
    lab.net.asked();
    let mut record = lab.record(&LIST.0).await;
    record["list"]["names"].as_array_mut().unwrap().truncate(1);
    let test = |value: &str| json!({"source": LIST.0, "record": record, "type": "person", "value": value});
    let report = lab.call("source.test", test("Maksym Prikladny")).await;
    assert_eq!(
        report["outcome"], "nothing_found",
        "without other names: {report}"
    );
    let report = lab.call("source.test", test(NAME)).await;
    assert_eq!(report["outcome"], "found");
    let replies = report["replies"].as_array().unwrap();
    assert_eq!(
        replies.last().unwrap()["data"]["entries"][0]["name"],
        "Oleksiy Volodymyrovych PRYKLADENKO"
    );
    assert_eq!(
        lab.net.asked().len(),
        0,
        "the download of a moment ago is used again"
    );
    assert_eq!(state(&lab).await, before);

    // Purging a source removes its list.
    lab.call("source.delete", json!({"source": LIST.0})).await;
    lab.call("source.purge", json!({"source": LIST.0})).await;
    let left: i64 = list_file(&lab)
        .query_row("SELECT count(*) FROM lists", [], |r| r.get(0))
        .unwrap();
    assert_eq!(left, 0);
}

#[tokio::test]
async fn the_user_can_add_a_list_of_their_own() {
    let lab = Lab::new().await;
    let id = lab
        .add(json!({
            "name": "My blocklist", "kind": "list",
            "input": {"types": ["domain"]},
            "requests": [{"id": "list", "url": "https://mine.example/bad.csv"}],
            "response": {"format": "csv"},
            "list": {"compare": "value", "names": [{"value": "$.host"}]},
            "mapping": [{"each": "$.entries[*]", "value": "$.entry.reason", "property": "marked_as", "verdict": true}],
        }))
        .await;
    lab.net.page(
        "https://mine.example/bad.csv",
        ok("host,reason\nBad.Example.,scam\nbücher.example,spam\n"),
    );
    lab.run(&id, "domain", "bad.example").await;
    assert_eq!(lab.properties("bad.example").await, ["marked_as=scam"]);
    lab.run(&id, "domain", "xn--bcher-kva.example").await;
    assert_eq!(lab.properties("xn--bcher-kva.example").await, ["marked_as=spam"]);
    let end = lab.run(&id, "domain", "good.example").await;
    assert_eq!(end["outcome"], "nothing_found");
    // Without a list there is no result, not "nothing found".
    lab.net.page("https://mine.example/bad.csv", status(404));
    let mut record = lab.record(&id).await;
    record["list"]["names"][0]["means"] = "alias".into();
    let base = lab.call("source.get", json!({"source": id})).await["row"]["revision"].take();
    lab.call(
        "source.update",
        json!({"source": id, "base": base, "record": record}),
    )
    .await;
    Connection::open(lab.folder.path().join("replies.sqlite"))
        .unwrap()
        .execute("DELETE FROM replies", [])
        .unwrap();
    let end = lab.run(&id, "domain", "other.example").await;
    assert_eq!(
        (&end["outcome"], &end["problem"]),
        (&json!("could_not_check"), &json!("refused")),
        "{end}"
    );
}
