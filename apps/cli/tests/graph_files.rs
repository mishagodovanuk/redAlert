//! Maltego import through the real binary.

#![allow(clippy::unwrap_used, reason = "a failed test should stop")]

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{collections::BTreeSet, io::Write, path::Path, process::Stdio};

fn ask(cases: &Path, requests: &[Value]) -> Vec<Value> {
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_osint-cli"))
        .env("OSINT_KEYS", "session") // don't touch the real keychain
        .arg("--cases")
        .arg(cases)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut to = child.stdin.take().unwrap();
    let lines: String = requests.iter().map(|r| format!("{r}\n")).collect();
    let writer = std::thread::spawn(move || to.write_all(lines.as_bytes()).unwrap());
    let out = child.wait_with_output().unwrap();
    writer.join().unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    text.lines()
        .map(|l| {
            let answer: Value = serde_json::from_str(l).unwrap();
            answer.get("data").cloned().unwrap_or(answer)
        })
        .collect()
}

#[expect(clippy::needless_pass_by_value, reason = "the calls read better")]
fn op(op: &str, args: Value) -> Value {
    json!({ "op": op, "args": args })
}

fn read(name: &str) -> Value {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/graphs")
        .join(name);
    op(
        "graph_file.read",
        json!({ "name": format!("C:\\drawn\\{name}"), "data": STANDARD.encode(std::fs::read(file).unwrap()) }),
    )
}

#[test]
fn a_graph_comes_in_with_its_links_notes_and_places() {
    let folder = tempfile::tempdir().unwrap();
    let create = op("case.create", json!({ "name": "Graphs" }));
    // Ids restart with the process, so the same steps give the same ids.
    let trial = tempfile::tempdir().unwrap();
    let facts = ask(trial.path(), &[create.clone(), read("case.mtgx")])[1].clone();
    assert_eq!(facts["name"], "case.mtgx");
    assert_eq!(facts["trouble"], json!(null));
    assert_eq!(facts["empty"], 1, "the place without a name");
    assert_eq!(facts["lost_links"], 2);
    assert_eq!(facts["notes"], 2);
    assert_eq!(facts["arranged"], true);
    assert_eq!(facts["entities"]["person"], 2);
    assert_eq!(facts["entities"]["phrase"], 1);
    assert_eq!(facts["entities"]["built_with_technology"], 1);
    assert_eq!(
        facts["misfit_rows"],
        json!([
            { "value": "198.51.100.7", "said": "DNSName", "becomes": "ip" },
            { "value": "+1 202 555 0101 ext. 5", "said": "PhoneNumber", "becomes": "phone_text" },
        ])
    );

    let add = op("graph_file.add", json!({ "file": facts["file"], "gap": 90 }));
    let info = || op("case.info", json!(null));
    let all = ask(
        folder.path(),
        &[
            create,
            read("case.mtgx"),
            add.clone(),
            add,
            op("entity.list", json!({})),
            op("link.list", json!({})),
            op("graph.list", json!(null)),
            info(),
            op("history.undo", json!(null)),
            info(),
            op("graph.list", json!(null)),
            op("history.redo", json!(null)),
            info(),
            // Importing the file again adds nothing.
            read("case.graphml"),
        ],
    );
    assert_eq!(all[3]["code"], "not_found", "it can be added once");
    let entities = all[4].as_array().unwrap();
    let shown: BTreeSet<(&str, &str)> = entities
        .iter()
        .map(|e| (e["type"].as_str().unwrap(), e["display"].as_str().unwrap()))
        .collect();
    for one in [
        ("domain", "example.com"),
        ("ip", "192.0.2.10"),
        ("ip", "198.51.100.7"),
        ("netblock", "192.0.2.0/24"),
        ("phrase", "Синій ліхтар"),
        ("account", "https://social.example/ada"),
        ("phone_text", "+1 202 555 0101 ext. 5"),
        ("built_with_technology", "Example CMS"),
        ("file_hash", "case.mtgx"),
    ] {
        assert!(shown.contains(&one), "{one:?} is missing in {shown:?}");
    }
    let people: Vec<_> = entities.iter().filter(|e| e["type"] == "person").collect();
    assert_eq!(people.len(), 2, "whom the author kept apart stays apart");
    let relations: BTreeSet<&str> = all[5]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["relation"].as_str().unwrap())
        .collect();
    for one in ["To IP Address [DNS]", "owns", "said", "related_to"] {
        assert!(relations.contains(one), "{one} is missing in {relations:?}");
    }
    let graphs = all[6].as_array().unwrap();
    assert_eq!(graphs.len(), 2);
    assert_eq!(graphs[1]["name"], "case");
    assert_eq!(all[8], "run");
    assert_eq!(all[9]["entities"], 0);
    assert_eq!(all[10].as_array().unwrap().len(), 1, "undone with the rest");
    assert_eq!(all[12], all[7], "done again, it is the same");

    let id = |display: &str| entities.iter().find(|e| e["display"] == display).unwrap()["id"].clone();
    let more = ask(
        folder.path(),
        &[
            op("case.open", json!({ "name": "Graphs" })),
            op("entity.get", json!({ "entity": id("example.com") })),
            op("entity.get", json!({ "entity": id("case.mtgx") })),
            op("graph.positions", json!({ "graph": graphs[1]["id"] })),
            op("run.list", json!({})),
        ],
    );
    let claims = more[1]["claims"].as_array().unwrap();
    let from_file: Vec<_> = claims.iter().filter(|c| c["maker"] == "source").collect();
    assert!(!from_file.is_empty());
    for c in &from_file {
        assert_eq!(c["imported"], true, "{c}");
        assert_eq!(c["has_reply"], false);
        assert_eq!(c["confidence"], "possible");
        assert_eq!(c["source"], "case.mtgx");
    }
    let said = more[1].to_string();
    assert!(
        said.contains("Example Registrar & Co") && said.contains("Where it began"),
        "{said}"
    );
    assert!(!said.contains("not shown"), "{said}");
    let about = more[2]["claims"].as_array().unwrap();
    assert!(
        about
            .iter()
            .all(|c| c["imported"] == false && c["has_reply"] == true),
        "{about:?}"
    );
    // Nodes were 200 apart in the file.
    let places = more[3].as_array().unwrap();
    let at = |display: &str| {
        let p = places.iter().find(|p| p["entity"] == id(display)).unwrap();
        (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap())
    };
    let (start, next) = (at("example.com"), at("192.0.2.10"));
    assert!((next.0 - start.0 - 90.0).abs() < 1e-6 && (next.1 - start.1).abs() < 1e-6);
    assert!(places.iter().all(|p| p["entity"] != id("case.mtgx")));
    assert_eq!(more[4][0]["source_name"], "case.mtgx");
    // Withdrawing it later works as well, and it is no longer exported.
    let gone = ask(
        folder.path(),
        &[
            op("case.open", json!({ "name": "Graphs" })),
            op(
                "case.export",
                json!({ "notes": true, "replies": true, "captures": true }),
            ),
            op("run.withdraw", json!({ "run": more[4][0]["id"] })),
            info(),
        ],
    );
    let back = ask(
        folder.path(),
        &[
            op("case.import", json!({ "name": "Copy", "text": gone[1] })),
            op("entity.get", json!({ "entity": 1 })),
            op("entity.list", json!({})),
        ],
    );
    assert_eq!(back[2].as_array().unwrap().len(), entities.len(), "{}", back[0]);
    let copy = back[2].as_array().unwrap();
    let start = copy.iter().find(|e| e["display"] == "example.com").unwrap();
    let start = &ask(
        folder.path(),
        &[
            op("case.open", json!({ "name": "Copy" })),
            op("entity.get", json!({ "entity": start["id"] })),
        ],
    )[1];
    assert!(
        start["claims"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["imported"] == true),
        "a copy of the case still says that it was imported"
    );
    assert_eq!((&gone[3]["entities"], &gone[3]["links"]), (&json!(0), &json!(0)));
}

#[test]
fn a_file_that_gives_no_graph_says_why_and_adds_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let all = ask(
        folder.path(),
        &[
            read("case.mtgx"),
            op("case.create", json!({ "name": "Graphs" })),
            read("newer.mtgl"),
            read("locked.mtgx"),
            read("other.graphml"),
            op("graph_file.add", json!({ "file": 3, "gap": null })),
            read("case.mtgx"),
            op("graph_file.add", json!({ "file": 4, "gap": -1 })),
            op("graph_file.add", json!({ "file": 4, "gap": null })),
            op("graph.list", json!(null)),
        ],
    );
    assert_eq!(all[0]["code"], "no_case_open");
    assert_eq!(all[2]["trouble"], "index");
    assert_eq!(all[3]["trouble"], "protected");
    assert_eq!(all[4]["trouble"], "not_maltego");
    assert_eq!(all[4]["file"], 3, "the numbers below depend on it");
    assert_eq!(all[5]["code"], "not_allowed");
    assert_eq!(all[7]["code"], "not_allowed");
    assert!(all[8]["saved"]["entities"].is_array(), "{}", all[8]);
    assert_eq!(all[8]["graphs"], json!([]));
    assert_eq!(all[9].as_array().unwrap().len(), 1);
}
