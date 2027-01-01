//! File import through the real binary.

#![allow(clippy::unwrap_used, reason = "a failed test should stop")]

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{io::Write, path::Path, process::Stdio};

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
        .join("../../fixtures/files")
        .join(name);
    op(
        "file.read",
        json!({ "name": name, "data": STANDARD.encode(std::fs::read(file).unwrap()) }),
    )
}

#[test]
fn what_is_picked_of_a_document_can_be_seen_undone_and_done_again() {
    let folder = tempfile::tempdir().unwrap();
    let create = op("case.create", json!({ "name": "Files" }));
    // Ids restart with the process, so the same steps give the same ids.
    let trial = tempfile::tempdir().unwrap();
    let first = ask(trial.path(), &[create.clone(), read("report.docx")]);
    let facts = &first[1];
    let details = facts["details"].as_array().unwrap();
    assert_eq!(facts["name"], "report.docx");
    assert_eq!(facts["notes"], json!([]));
    let place = |detail: &str, value: &str| {
        details
            .iter()
            .position(|d| d["detail"] == detail && d["value"].as_str().unwrap().starts_with(value))
            .unwrap()
    };
    let ada = place("author", "Ada");
    assert_eq!(details[ada]["becomes"], "person");
    assert_eq!(details[ada]["usual"], true);
    assert_eq!(details[place("changed_by", "Admin")]["usual"], false);
    let picked = json!([
        ada,
        place("commented_by", "Ada"),
        place("taken_at", "-10"),
        place("camera", "Example")
    ]);

    let add = op("file.add", json!({ "file": facts["file"], "picked": picked }));
    let info = || op("case.info", json!(null));
    let open = op("case.open", json!({ "name": "Files" }));
    let all = ask(
        folder.path(),
        &[
            create,
            read("report.docx"),
            add.clone(),
            add,
            op("entity.list", json!({})),
            op("link.list", json!({})),
            op("run.list", json!({})),
            op("history.undo", json!(null)),
            info(),
            op("history.redo", json!(null)),
            info(),
        ],
    );
    assert_eq!(all[1]["file"], facts["file"]);
    assert!(all[2]["entities"].is_array(), "{}", all[2]);
    assert_eq!(all[3]["code"], "not_found", "it can be added once");
    let entities = all[4].as_array().unwrap();
    let mut names: Vec<_> = entities.iter().map(|e| e["display"].as_str().unwrap()).collect();
    names.sort_unstable();
    // Author and commenter with the same name are one person.
    assert_eq!(names, ["-10.5, -20", "Ada Example", "image1.jpeg", "report.docx"]);
    let id = |name: &str| entities.iter().find(|e| e["display"] == name).unwrap()["id"].clone();
    let mut links: Vec<_> = all[5]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| {
            (
                l["from"].clone(),
                l["relation"].as_str().unwrap(),
                l["to"].clone(),
            )
        })
        .collect();
    links.sort_by_key(|l| l.1);
    assert_eq!(
        links,
        [
            (id("report.docx"), "author", id("Ada Example")),
            (id("report.docx"), "commented_by", id("Ada Example")),
            (id("report.docx"), "contains", id("image1.jpeg")),
            (id("image1.jpeg"), "taken_at", id("-10.5, -20")),
        ]
    );
    assert_eq!(all[6][0]["source_name"], "report.docx");
    assert_eq!(all[7], "run");
    assert_eq!(all[8]["entities"], 0);
    assert_eq!(all[10]["entities"], 4);

    // The evidence contains only the picked details.
    let details = ask(
        folder.path(),
        &[
            open.clone(),
            op("entity.get", json!({ "entity": id("Ada Example") })),
        ],
    );
    let claims = details[1]["claims"].as_array().unwrap();
    assert!(!claims.is_empty());
    let claim = claims
        .iter()
        .find(|c| c["has_reply"] == true || c["reply"].is_number())
        .unwrap_or(&claims[0]);
    let reply = ask(
        folder.path(),
        &[open, op("claim.reply", json!({ "claim": claim["id"] }))],
    );
    let reply = reply[1].to_string();
    assert!(
        reply.contains("Ada Example") && reply.contains("image1.jpeg"),
        "{reply}"
    );
    assert!(
        !reply.contains("Boris") && !reply.contains("sales") && !reply.contains("Admin"),
        "{reply}"
    );
}

#[test]
fn a_large_file_is_refused_and_a_broken_one_can_still_be_named() {
    let folder = tempfile::tempdir().unwrap();
    let all = ask(
        folder.path(),
        &[
            op("file.read", json!({ "name": "a", "data": "aGVsbG8=" })),
            op("case.create", json!({ "name": "Files" })),
            op(
                "file.read",
                json!({ "name": "a", "data": "A".repeat((50 << 20) / 3 * 4 + 8) }),
            ),
            op("file.read", json!({ "name": "a", "data": "" })),
            op(
                "file.read",
                json!({ "name": "broken.jpg", "data": STANDARD.encode(b"\xff\xd8\xff\xe1\xff") }),
            ),
        ],
    );
    assert_eq!(all[0]["code"], "no_case_open");
    assert_eq!(all[2]["code"], "too_large");
    assert_eq!(all[3]["code"], "invalid_value");
    assert_eq!(all[4]["media"], "image/jpeg");
    assert_eq!(all[4]["details"], json!([]));
}
