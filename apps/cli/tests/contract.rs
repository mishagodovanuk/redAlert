//! Contract tests and tests with two processes, using the real binary.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed test should stop")]

use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

struct Program {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
}

impl Program {
    fn start(cases: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_osint-cli"))
            .env("OSINT_KEYS", "session") // don't touch the real keychain
            .arg("--cases")
            .arg(cases)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        Self {
            input: child.stdin.take(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
        }
    }

    fn call(&mut self, request: &Value) -> Result<Value, Value> {
        writeln!(self.input.as_mut().unwrap(), "{request}").unwrap();
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        let answer: Value = serde_json::from_str(&line).unwrap();
        if answer.get("op").is_some() {
            Ok(answer)
        } else {
            Err(answer)
        }
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        drop(self.input.take()); // EOF on stdin ends the process
        let _ = self.child.wait();
    }
}

#[test]
fn the_command_line_passes_the_contract() {
    let folder = tempfile::tempdir().unwrap();
    let mut program = Program::start(folder.path());
    osint_api::contract::check(|request| program.call(&request));
}

#[test]
fn a_second_program_can_only_read_until_the_first_one_stops() {
    let folder = tempfile::tempdir().unwrap();
    let add = json!({"op": "entity.add", "args": {"type": "domain", "value": "example.com"}});
    let open = json!({"op": "case.open", "args": {"name": "Shared"}});

    let mut first = Program::start(folder.path());
    first
        .call(&json!({"op": "case.create", "args": {"name": "Shared"}}))
        .unwrap();
    first.call(&add).unwrap();

    let mut second = Program::start(folder.path());
    let info = second.call(&open).unwrap();
    assert_eq!(info["data"]["read_only"], true);
    assert_eq!(info["data"]["entities"], 1);
    assert_eq!(second.call(&add).unwrap_err()["code"], "read_only");

    // Killed, not closed: saved data must survive, and the lock must be released.
    first.child.kill().unwrap();
    drop(first);
    second.call(&json!({"op": "case.close"})).unwrap();
    let info = second.call(&open).unwrap();
    assert_eq!(info["data"]["read_only"], false);
    assert_eq!(info["data"]["entities"], 1);
}

#[test]
fn operations_can_be_given_as_arguments() {
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_osint-cli"))
            .env_remove("OSINT_CASES")
            .args(args)
            .output()
            .unwrap();
        (out.status.success(), String::from_utf8(out.stdout).unwrap())
    };
    let (ok, text) = run(&[r#"{"op":"app.info"}"#, r#"{"op":"app.info"}"#]);
    assert!(ok);
    assert_eq!(text.lines().count(), 2);
    let (ok, text) = run(&[r#"{"op":"case.list"}"#, "nonsense"]);
    assert!(!ok);
    assert_eq!(
        text,
        "{\"code\":\"no_case_folder\"}\n{\"code\":\"bad_request\"}\n"
    );
}

#[test]
fn the_example_in_the_readme_works() {
    let folder = tempfile::tempdir().unwrap();
    let mut program = Program::start(folder.path());
    let answers: Vec<Value> = include_str!("../first-case.jsonl")
        .lines()
        .map(|line| program.call(&serde_json::from_str(line).unwrap()).unwrap())
        .collect();
    let data = |i: usize| &answers[i]["data"];
    assert_eq!(data(5)[0]["value"], "example.com", "found by its note");
    assert_eq!(data(8), &json!([]), "deleting the domain hides its link");
    assert_eq!(data(10), data(6), "undo brings it back");
}
