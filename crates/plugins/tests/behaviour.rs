//! Misbehaving scripts must not block the app or leave processes behind.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a failed test should stop"
)]

use osint_engine::{ScriptEnd, ScriptHost, ScriptJob, Secret};
use osint_model::Problem;
use osint_plugins::Scripts;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

const KEY: &str = "a-key-for-tests";

/// Cargo builds examples into a folder next to the tests.
fn act() -> PathBuf {
    let tests = std::env::current_exe().unwrap();
    let name = format!("examples/act{}", std::env::consts::EXE_SUFFIX);
    let mut all = tests.ancestors().map(|a| a.join(&name));
    all.find(|p| p.exists())
        .expect("the example is built with the tests")
}

fn job(arguments: &[&str], patience: u64) -> ScriptJob {
    ScriptJob {
        program: act(),
        arguments: arguments.iter().map(|s| (*s).to_owned()).collect(),
        folder: std::env::temp_dir(),
        hello: r#"{"type":"hello","protocol":1}"#.to_owned(),
        run: Secret::new(format!(r#"{{"type":"run","key":"{KEY}"}}"#)),
        patience: Duration::from_millis(patience),
        most: 1 << 20,
    }
}

async fn run(arguments: &[&str], patience: u64) -> (ScriptEnd, String, Duration) {
    let start = Instant::now();
    let end = Scripts.run(job(arguments, patience)).await;
    let said = String::from_utf8(end.said.clone()).unwrap();
    (end, said, start.elapsed())
}

fn why(end: &ScriptEnd) -> (Problem, &str) {
    let p = end.problem.as_ref().unwrap();
    (p.problem, p.detail.as_deref().unwrap_or(""))
}

const LONG: u64 = 30_000;

#[tokio::test]
async fn a_good_script_is_heard_to_the_end() {
    let (end, said, _) = run(&["echo"], LONG).await;
    assert_eq!(end.problem, None);
    assert!(
        said.contains("hello") && said.contains(KEY) && said.ends_with("{\"type\":\"done\"}\n"),
        "{said}"
    );
    assert!(
        end.errors.contains(KEY),
        "the caller blacks it out: {}",
        end.errors
    );
}

#[tokio::test]
async fn it_learns_little_about_the_computer() {
    let (end, said, _) = run(&["environment"], LONG).await;
    assert_eq!(end.problem, None);
    // Cargo sets plenty of variables for this test.
    assert!(std::env::vars().any(|(k, _)| k.starts_with("CARGO_")));
    assert!(!said.contains("CARGO_") && said.contains("PATH"), "{said}");
}

#[tokio::test]
async fn a_crash_keeps_what_was_said_before() {
    let (end, said, _) = run(&["crash"], LONG).await;
    assert_eq!(why(&end), (Problem::ScriptFailed, "7: ValueError: boom"));
    assert!(said.contains("www.example.com"));
    let (end, said, _) = run(&["crash-at-once"], LONG).await;
    assert_eq!(why(&end), (Problem::ScriptFailed, "3: something: is missing"));
    assert_eq!(said, "");
    let (end, said, _) = run(&["no-done"], LONG).await;
    assert_eq!(
        why(&end),
        (Problem::ScriptFailed, "0"),
        "it may have been cut short"
    );
    assert!(said.contains("www.example.com"));
    let mut missing = job(&[], LONG);
    missing.program = "no-such-program".into();
    assert_eq!(why(&Scripts.run(missing).await).0, Problem::ScriptFailed);
}

#[tokio::test]
async fn what_is_no_message_stops_it() {
    let (end, said, took) = run(&["bad-line"], LONG).await;
    assert_eq!(why(&end), (Problem::BadReply, "3"));
    assert!(
        said.contains("www.example.com") && !said.contains("print"),
        "{said}"
    );
    assert!(took < Duration::from_secs(10), "{took:?}");
}

#[tokio::test]
async fn a_flood_is_cut_off() {
    let (end, said, took) = run(&["flood"], LONG).await;
    assert_eq!(why(&end).0, Problem::ReplyTooLarge);
    assert!(said.len() < (1 << 20) + (128 << 10) && said.ends_with("}\n"));
    assert!(took < Duration::from_secs(20), "{took:?}");
}

#[tokio::test]
async fn who_does_not_end_is_stopped() {
    for how in ["hang", "deaf"] {
        let (end, said, took) = run(&[how], 1000).await;
        assert_eq!(why(&end).0, Problem::TimedOut);
        assert_eq!(said.contains("www.example.com"), how == "hang");
        assert!(took < Duration::from_secs(8), "{how}: {took:?}");
    }
}

#[tokio::test]
async fn it_is_told_when_its_time_is_over() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("heard");
    let (end, said, _) = run(&["polite", file.to_str().unwrap()], 1000).await;
    assert_eq!(why(&end).0, Problem::TimedOut);
    assert!(said.contains("cancel") && said.contains("done"), "{said}");
}

#[tokio::test]
async fn it_is_told_when_nobody_waits_any_more() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("heard");
    let short = Duration::from_millis(1500);
    let job = job(&["polite", file.to_str().unwrap()], LONG);
    assert!(tokio::time::timeout(short, Scripts.run(job)).await.is_err());
    tokio::time::sleep(short).await;
    assert_eq!(std::fs::read_to_string(file).unwrap(), r#"{"type":"cancel"}"#);
}

#[tokio::test]
async fn nothing_that_it_started_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str| dir.path().join(name);
    let (hung, done, left) = (file("hung"), file("done"), file("left"));
    // Control: without the app the child does write its file.
    let free = file("free");
    let mut control = std::process::Command::new(act())
        .arg("write-later")
        .arg(&free)
        .spawn()
        .unwrap();
    let (end, _, _) = run(&["child", hung.to_str().unwrap()], 500).await;
    assert_eq!(why(&end).0, Problem::TimedOut);
    let (end, _, took) = run(&["child-and-done", done.to_str().unwrap()], LONG).await;
    assert_eq!(end.problem, None);
    assert!(took < Duration::from_secs(5), "{took:?}");
    let job = job(&["child", left.to_str().unwrap()], LONG);
    let soon = Duration::from_millis(500);
    assert!(tokio::time::timeout(soon, Scripts.run(job)).await.is_err());
    // It would write after 3.5 s.
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(control.wait().unwrap().success() && free.exists());
    assert_eq!([hung.exists(), done.exists(), left.exists()], [false; 3]);
}
