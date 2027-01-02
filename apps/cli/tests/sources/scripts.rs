//! Script sources with real processes. Only the approval dialog is fake.

use super::*;

/// The test script as a record, in a folder with a file that can be modified.
fn script(folder: &Path, how: &str) -> Value {
    let tests = std::env::current_exe().unwrap();
    let name = format!("examples/script-for-tests{}", std::env::consts::EXE_SUFFIX);
    let mut all = tests.ancestors().map(|a| a.join(&name));
    let program = all
        .find(|p| p.exists())
        .unwrap_or_else(|| panic!("run `cargo build -p osint-cli --examples` first"));
    fs::create_dir_all(folder).unwrap();
    fs::write(folder.join("main.txt"), "one").unwrap();
    json!({
        "name": "My script", "kind": "script",
        "input": {"types": ["domain"], "params": {"depth": "2"}},
        "script": {"program": program, "arguments": [how], "folder": folder},
        "limits": {"retries": 0, "timeout_seconds": 60}
    })
}

impl Lab {
    async fn look(&self, id: &str) -> Value {
        self.call("script.look", json!({"source": id})).await
    }

    async fn allow(&self, id: &str, yes: bool) -> Value {
        *self.net.says_yes.lock().unwrap() = yes;
        let look = self.look(id).await;
        let args = json!({"source": id, "mark": look["mark"], "language": "uk"});
        self.call("script.allow", args).await
    }
}

fn refused(end: &Value) -> bool {
    end["outcome"] == "could_not_check" && end["problem"] == "script_not_allowed"
}

#[tokio::test]
async fn a_script_runs_only_as_the_user_allowed_it() {
    let lab = Lab::new().await;
    let folder = lab.folder.path().join("mine");
    let id = lab.add(script(&folder, "")).await;
    let run = async || lab.run(&id, "domain", "example.com").await;
    let look = lab.look(&id).await;
    assert_eq!(
        (&look["files"], &look["file_count"]),
        (&json!(["main.txt"]), &json!(1))
    );
    assert_eq!(
        (&look["allowed"], &look["changed"]),
        (&json!(false), &json!(false))
    );
    assert!(refused(&run().await));

    // Neither "no" nor a wrong fingerprint counts as approval.
    assert_eq!(lab.allow(&id, false).await["allowed"], false);
    assert!(refused(&run().await));
    let args = json!({"source": id, "mark": "other", "language": "en"});
    assert_eq!(lab.fails("script.allow", args).await["code"], "changed");
    assert_eq!(lab.net.questions.lock().unwrap().len(), 1);

    // Only one question at a time.
    let args = json!({"source": id, "mark": look["mark"], "language": "en"});
    let (first, second) = tokio::join!(
        lab.try_call("script.allow", args.clone()),
        lab.try_call("script.allow", args)
    );
    assert_eq!(first.unwrap()["allowed"], false);
    assert_eq!(second.unwrap_err()["code"], "not_allowed");
    assert_eq!(lab.net.questions.lock().unwrap().len(), 2);

    assert_eq!(lab.allow(&id, true).await["allowed"], true);
    let end = run().await;
    assert_eq!(end["outcome"], "found", "{end}");
    assert_eq!(lab.links().await, ["example.com subdomain www.example.com"]);

    // Renaming the source keeps the approval. Changing a file, the command or the key revokes it.
    let mut record = lab.record(&id).await;
    record["name"] = "Renamed".into();
    let row = lab.call("source.get", json!({"source": id})).await["row"].take();
    let args = json!({"source": id, "base": row["revision"], "record": record});
    let saved = lab.call("source.update", args).await;
    assert_eq!(lab.look(&id).await["allowed"], true, "{saved}");
    fs::write(folder.join("main.txt"), "two").unwrap();
    let look = lab.look(&id).await;
    assert_eq!(
        (&look["allowed"], &look["changed"]),
        (&json!(false), &json!(true))
    );
    assert!(refused(&run().await), "not even what it said before the change");
    fs::write(folder.join("main.txt"), "one").unwrap();
    assert_eq!(run().await["outcome"], "found");
    fs::write(folder.join("new.txt"), "").unwrap();
    assert!(refused(&run().await));
    fs::remove_file(folder.join("new.txt")).unwrap();
    let row = lab.call("source.get", json!({"source": id})).await["row"].take();
    for (field, value) in [
        (
            "script",
            json!({"program": record["script"]["program"], "arguments": ["", "x"], "folder": folder}),
        ),
        ("auth", json!({"credential": "Mine", "optional": true})),
    ] {
        let mut other = record.clone();
        other[field] = value;
        let test = json!({"source": id, "record": other, "type": "domain", "value": "example.com"});
        let report = lab.call("source.test", test).await;
        assert_eq!(report["problem"], "script_not_allowed", "{field}: {report}");
    }

    assert_eq!(row["revision"], saved["row"]["revision"]);
    assert_eq!(
        lab.call("script.forbid", json!({"source": id})).await["allowed"],
        false
    );
    assert!(refused(&run().await));
}

#[tokio::test]
async fn nobody_else_can_bring_a_permission_along() {
    let lab = Lab::new().await;
    let folder = lab.folder.path().join("mine");
    let id = lab.add(script(&folder, "")).await;
    lab.allow(&id, true).await;
    // Copies need their own approval, and exports contain no folder.
    let copy = lab
        .call("source.duplicate", json!({"source": id, "name": "Copy"}))
        .await;
    let copy = copy["row"]["id"]
        .as_str()
        .or_else(|| copy["id"].as_str())
        .unwrap()
        .to_owned();
    assert_eq!(lab.look(&copy).await["allowed"], false);
    let text = lab.call("source.export", json!({"source": id})).await;
    let text = text.as_str().unwrap();
    assert!(text.contains("script:") && !text.contains("mine"), "{text}");
    // Restoring from the trash requires a new approval.
    lab.call("source.delete", json!({"source": id})).await;
    lab.call("source.restore", json!({"source": id})).await;
    assert_eq!(lab.look(&id).await["allowed"], false);
    let other = lab.add(own("https://one.example/")).await;
    assert_eq!(
        lab.fails("script.look", json!({"source": other})).await["code"],
        "not_allowed"
    );
}

#[tokio::test]
async fn what_a_script_said_before_it_failed_is_kept() {
    let lab = Lab::new().await;
    for (how, problem, detail) in [
        ("crash", "script_failed", "7: ValueError: boom"),
        ("bad-line", "bad_reply", "3"),
        ("flood", "reply_too_large", ""),
    ] {
        let mut record = script(&lab.folder.path().join(how), how);
        record["limits"]["largest_reply_mb"] = 1.into();
        let id = lab.add(record).await;
        lab.allow(&id, true).await;
        let end = lab.run(&id, "domain", &format!("{how}.example")).await;
        assert_eq!(end["outcome"], "partly_done", "{how}: {end}");
        assert_eq!(end["problem"], problem, "{how}: {end}");
        assert_eq!(end["detail"].as_str().unwrap_or_default(), detail, "{how}");
        let links = lab.links().await;
        assert!(
            links.contains(&format!("{how}.example subdomain www.example.com")),
            "{links:?}"
        );
    }
    let mut record = script(&lab.folder.path().join("hang"), "hang");
    record["limits"]["timeout_seconds"] = 5.into();
    let id = lab.add(record).await;
    lab.allow(&id, true).await;
    let end = lab.run(&id, "domain", "hang.example").await;
    assert_eq!(
        (&end["outcome"], &end["problem"]),
        (&json!("partly_done"), &json!("timed_out")),
        "{end}"
    );
}

#[tokio::test]
async fn a_script_gets_the_key_it_was_allowed_and_it_is_kept_nowhere() {
    let lab = Lab::new().await;
    let mut record = script(&lab.folder.path().join("mine"), "echo");
    record["auth"] = json!({"credential": "Mine"});
    let id = lab.add(record.clone()).await;
    lab.allow(&id, true).await;
    assert_eq!(
        lab.net.questions.lock().unwrap()[0].credential.as_deref(),
        Some("Mine")
    );
    let end = lab.run(&id, "domain", "example.com").await;
    assert_eq!(
        (&end["problem"], &end["detail"]),
        (&json!("needs_key"), &json!("Mine"))
    );
    let args = json!({"name": "Mine", "secret": KEY, "hosts": []});
    lab.call("credential.add", args).await;
    assert_eq!(lab.run(&id, "domain", "example.com").await["outcome"], "found");
    let test = json!({"source": id, "record": record, "type": "domain", "value": "example.com"});
    let report = lab.call("source.test", test).await;
    let shown = report.to_string();
    // Received through both stdin messages.
    assert!(
        shown.contains("depth") && shown.contains("***") && shown.contains("\"errors\""),
        "{shown}"
    );
    assert!(!shown.contains("K3y"), "{shown}");
    lab.call("case.close", Value::Null).await;
    assert!(!holds(lab.folder.path(), "K3y"));
}

#[tokio::test]
async fn records_of_scripts_are_checked() {
    let lab = Lab::new().await;
    let good = script(&lab.folder.path().join("mine"), "");
    let flaws = async |change: &dyn Fn(&mut Value)| {
        let mut record = good.clone();
        change(&mut record);
        let flaws = lab.call("source.check", json!({"record": record})).await;
        let all = flaws.as_array().unwrap().iter();
        all.map(|f| f["field"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let none: [&str; 0] = [];
    assert_eq!(flaws(&|_| ()).await, none);
    assert_eq!(flaws(&|r| r["script"] = Value::Null).await, ["script"]);
    assert_eq!(
        flaws(&|r| r["script"]["program"] = " ".into()).await,
        ["script.program"]
    );
    assert_eq!(
        flaws(&|r| r["script"]["arguments"] = json!(["{{input.value}}"])).await,
        ["script.arguments[0]"]
    );
    assert_eq!(
        flaws(&|r| r["mapping"] = json!([{"each": "$", "value": "$", "property": "x"}])).await,
        ["mapping"]
    );
    assert_eq!(
        flaws(&|r| r["auth"] = json!({"credential": "Mine", "name": "X"})).await,
        ["auth.name"]
    );
    assert_eq!(
        flaws(&|r| r["limits"]["timeout_seconds"] = 301.into()).await,
        ["limits.timeout_seconds"]
    );
    let mut other = own("https://one.example/");
    other["script"] = good["script"].clone();
    let found = lab.call("source.check", json!({"record": other})).await;
    assert_eq!(found[0]["field"], "script");
}

/// Python executable. Needed for the examples.
fn python() -> &'static str {
    let runs = |name: &&str| {
        let out = std::process::Command::new(name).arg("--version").output();
        out.is_ok_and(|o| o.status.success())
    };
    let found = ["python", "python3"].into_iter().find(runs);
    found.unwrap_or_else(|| panic!("install Python 3.9 or newer to run this test"))
}

/// Imports an example from `scripts/python` as described in the guide and approves it.
async fn shipped(lab: &Lab, name: &str) -> String {
    let from = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../scripts/python")
        .join(name);
    let folder = lab.folder.path().join(name);
    fs::create_dir_all(&folder).unwrap();
    for file in fs::read_dir(from).unwrap().map(Result::unwrap) {
        if file.file_type().unwrap().is_file() {
            fs::copy(file.path(), folder.join(file.file_name())).unwrap();
        }
    }
    let text = fs::read_to_string(folder.join("source.yaml")).unwrap();
    let added = lab.call("source.import", json!({"text": text})).await;
    let row = &added["row"];
    assert_eq!(row["enabled"], false, "{added}");
    let id = row["id"].as_str().unwrap().to_owned();
    let mut record = lab.record(&id).await;
    record["script"]["folder"] = json!(folder);
    record["script"]["program"] = python().into();
    let args = json!({"source": id, "base": row["revision"], "record": record});
    lab.call("source.update", args).await;
    lab.call("source.enable", json!({"source": id, "on": true})).await;
    assert_eq!(lab.allow(&id, true).await["allowed"], true);
    id
}

#[tokio::test]
async fn a_template_becomes_a_source_without_leaving_the_app() {
    let lab = Lab::new().await;
    let start = async |template: &str| {
        let args = json!({"template": template, "language": "uk"});
        lab.call("script.template", args).await
    };
    assert_eq!(start("empty").await["outcome"], "cancelled");

    let folder = lab.folder.path().join("Мої скрипти 1");
    fs::create_dir(&folder).unwrap();
    *lab.net.picks.lock().unwrap() = Some(folder.clone());
    let saved = start("own_table").await;
    assert_eq!(
        (&saved["outcome"], &saved["interpreter_found"]),
        (&json!("saved"), &json!(true)),
        "{saved}"
    );
    assert_eq!(
        saved["files"],
        json!(["main.py", "osint_script.py", "source.yaml", "table.csv"])
    );
    assert_eq!(saved["record"]["script"]["folder"], json!(folder));
    assert!(lab.net.questions.lock().unwrap().is_empty());

    // It's an ordinary record: added by the user, and not approved.
    let id = lab.add(saved["record"].clone()).await;
    assert!(refused(&lab.run(&id, "domain", "harbour.example").await));
    lab.allow(&id, true).await;
    let end = lab.run(&id, "domain", "harbour.example").await;
    assert_eq!(end["outcome"], "found", "{end}");
    fs::write(folder.join("main.py"), "# mine").unwrap();
    assert!(refused(&lab.run(&id, "domain", "harbour.example").await));

    let taken = start("empty").await;
    assert_eq!(taken["outcome"], "taken", "{taken}");
    assert_eq!(
        taken["files"],
        json!(["main.py", "osint_script.py", "source.yaml"])
    );
    assert_eq!(fs::read_to_string(folder.join("main.py")).unwrap(), "# mine");

    *lab.net.picks.lock().unwrap() = Some(folder.join("missing"));
    assert_eq!(start("page_title").await["outcome"], "unwritable");
}

#[tokio::test]
async fn the_python_template_and_examples_work_as_they_are() {
    let lab = Lab::new().await;
    let id = shipped(&lab, "template").await;
    // `.invalid` and similar names never resolve publicly, but not every resolver knows them.
    let end = lab.run(&id, "domain", "test.localhost").await;
    let known = end["outcome"] == "found";
    assert!(known || end["outcome"] == "nothing_found", "{end}");
    let links = lab.links().await;
    let expected = "test.localhost resolves_to 127.0.0.1".to_owned();
    assert_eq!(links.contains(&expected), known, "{links:?}");

    let lab = Lab::new().await;
    let id = shipped(&lab, "own-table").await;
    let end = lab.run(&id, "domain", "harbour.example").await;
    assert_eq!(end["outcome"], "found", "{end}");
    let found = [
        "Harbour Example Ltd owned_by Ada Example",
        "Harbour Example Ltd owned_by Ада Приклад",
        "harbour.example registrant Harbour Example Ltd",
    ];
    assert_eq!(lab.links().await, found);
    assert_eq!(lab.shares().await, ["owned_by 25-50", "owned_by 50-75"]);
    assert_eq!(lab.periods().await.len(), 2);
    // The company is passed back to the script with its number.
    let end = lab.run(&id, "company", "example:00012345").await;
    assert_eq!(end["outcome"], "found", "{end}");
    // Running it must not modify the folder, which would revoke the approval.
    assert_eq!(lab.look(&id).await["allowed"], true);

    let id = shipped(&lab, "page-title").await;
    let end = lab.run(&id, "url", "http://127.0.0.1:9/").await;
    assert_eq!(
        (&end["outcome"], &end["problem"]),
        (&json!("could_not_check"), &json!("refused")),
        "{end}"
    );
}
