//! Captures: integrity, visibility and export.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed test should stop")]

use base64::{Engine as _, prelude::BASE64_STANDARD};
use osint_engine::{
    Case, CaseData, CaseError, CaseFiles, ChangeKind, ExportOptions, NewCapture, PageRead, PictureFormat,
    RunStart, SystemClock, run_history,
};
use osint_model::{
    CaptureWay, Confidence as C, Entity, EntityId, EntityType as T, Finding, Found, Outcome, Property,
};
use osint_store::{CaseFolder, SqliteCase};
use proptest::prelude::*;
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use std::sync::Arc;

const PAGE: &str = "https://pages.example/report?id=7";

/// Only the PNG header is parsed here.
fn picture(mark: u8) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x04\0\0\0\x03".to_vec();
    out.push(mark);
    out
}
fn new(title: &str, text: Option<&str>, picture: Option<&[u8]>) -> NewCapture {
    NewCapture {
        page: PAGE.to_owned(),
        title: title.to_owned(),
        picture: picture.map(|p| BASE64_STANDARD.encode(p)),
        text: text.map(str::to_owned),
    }
}
fn domain(text: &str) -> Entity {
    Entity::new(T::DOMAIN, text).unwrap()
}
fn start_with(c: &dyn Case) -> EntityId {
    let is = Finding::new(Found::Entity(domain("start.example")), C::Confirmed);
    c.add(&[is]).unwrap().entities[0]
}
fn case() -> (SqliteCase, EntityId) {
    let c = SqliteCase::in_memory(Arc::new(SystemClock)).unwrap();
    let id = start_with(&c);
    (c, id)
}
fn options(captures: bool) -> ExportOptions {
    ExportOptions {
        notes: true,
        replies: true,
        captures,
    }
}
fn begin(input: EntityId) -> RunStart {
    RunStart {
        asked_with: None,
        source: "s".to_owned(),
        source_name: "S".to_owned(),
        revision: 1,
        origin: None,
        input,
    }
}

#[test]
fn a_capture_comes_back_as_it_was_and_can_be_undone() {
    let (c, id) = case();
    let kept = new("Harbour report", Some("Line one\nLine two"), Some(&picture(1)))
        .check(CaptureWay::Hand)
        .unwrap();
    let capture = c.add_capture(id, &kept).unwrap();
    let all = c.capture(capture).unwrap();
    assert!(all.unchanged);
    assert_eq!(all.text.as_deref(), Some("Line one\nLine two"));
    let shown = all.picture.unwrap();
    assert_eq!(
        (shown.format, shown.width, shown.height),
        (PictureFormat::Png, 4, 3)
    );
    assert_eq!(BASE64_STANDARD.decode(shown.data).unwrap(), picture(1));
    // The hash can be reproduced with any SHA-256 tool.
    let hash = |bytes: &[u8]| {
        Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    };
    assert_eq!(all.row.hash, hash(all.proof.as_bytes()));
    assert!(all.proof.contains(&hash(&picture(1))) && all.proof.contains(PAGE));

    let shown = || c.entity(id).unwrap().captures;
    assert_eq!(shown(), std::slice::from_ref(&all.row));
    assert_eq!(
        c.search("harbour", 10).unwrap().len(),
        1,
        "its title finds the entity"
    );
    assert_eq!(c.undo().unwrap(), Some(ChangeKind::Capture));
    assert!(shown().is_empty());
    assert!(c.search("harbour", 10).unwrap().is_empty());
    c.redo().unwrap();
    assert_eq!(shown(), [all.row]);
    c.delete_capture(capture).unwrap();
    assert!(matches!(c.capture(capture), Err(CaseError::NotFound)));
    c.undo().unwrap();
    assert!(c.capture(capture).unwrap().unchanged);
    // Ids of deleted entities don't leak.
    c.delete_entities(&[id]).unwrap();
    assert!(matches!(c.capture(capture), Err(CaseError::NotFound)));
}

#[test]
fn whatever_is_altered_in_the_file_shows() {
    let folder = tempfile::tempdir().unwrap();
    let files = CaseFolder::new(folder.path().to_owned());
    let c = files.create("One", None).unwrap();
    let id = start_with(&*c);
    let kept = new("Title", Some("The words"), Some(&picture(1)))
        .check(CaptureWay::Hand)
        .unwrap();
    let capture = c.add_capture(id, &kept).unwrap();
    // Blobs of another capture, valid by themselves.
    let other = new("Other", Some("Other words"), Some(&picture(2)))
        .check(CaptureWay::Hand)
        .unwrap();
    c.add_capture(id, &other).unwrap();
    drop(c);
    let path = folder.path().join("One.osint-case");
    let sound = std::fs::read(&path).unwrap();
    for (sql, picture, text) in [
        ("UPDATE captures SET page = 'https://else.example/'", true, true),
        ("UPDATE captures SET title = 'Else'", true, true),
        ("UPDATE captures SET at = at + 1", true, true),
        ("UPDATE captures SET way = 'browser'", true, true),
        (
            "UPDATE captures SET picture = (SELECT max(picture) FROM captures)",
            true,
            true,
        ),
        (
            "UPDATE captures SET text = (SELECT max(text) FROM captures)",
            true,
            true,
        ),
        ("UPDATE captures SET picture = NULL", false, true),
        ("UPDATE captures SET picture = text", false, true),
        ("UPDATE captures SET hash = upper(hash)", true, true),
        ("UPDATE replies SET size = size + 1", false, false),
        ("UPDATE replies SET body = x'00'", false, false),
        ("UPDATE replies SET hash = randomblob(32)", false, false),
    ] {
        std::fs::write(&path, &sound).unwrap();
        Connection::open(&path).unwrap().execute(sql, []).unwrap();
        let c = files.open("One", None).unwrap();
        let all = c.capture(capture).unwrap();
        assert!(!all.unchanged, "{sql}");
        assert_eq!(
            (all.picture.is_some(), all.text.is_some()),
            (picture, text),
            "{sql}"
        );
    }
    std::fs::write(&path, &sound).unwrap();
    assert!(
        files
            .open("One", None)
            .unwrap()
            .capture(capture)
            .unwrap()
            .unchanged
    );
}

#[test]
fn a_result_can_carry_the_page_it_was_read_on() {
    let (c, id) = case();
    let to = domain("found.example");
    let link = Found::Link {
        from: domain("start.example"),
        to,
        relation: "related_to".to_owned(),
        share: None,
    };
    let read = PageRead {
        page: PAGE.to_owned(),
        findings: vec![Finding::new(link, C::Likely)],
        quote: None,
        capture: Some(new("", None, Some(&picture(1))).check(CaptureWay::Hand).unwrap()),
    };
    let saved = c.add_page(&begin(id), &read).unwrap();
    let on_link = c.link_claims(saved.links[0]).unwrap();
    let capture = c.entity(id).unwrap().captures[0].clone();
    assert_eq!(
        on_link[0].capture,
        Some(capture.id),
        "the link leads to its proof"
    );
    assert_eq!(capture.run, on_link[0].run);
    assert_eq!(c.undo().unwrap(), Some(ChangeKind::Run));
    assert!(
        c.entity(id).unwrap().captures.is_empty(),
        "one step takes all of it back"
    );
    c.redo().unwrap();
    assert_eq!(c.entity(id).unwrap().captures, [capture]);
    // An empty result can have a capture as well.
    let nothing = PageRead {
        findings: Vec::new(),
        ..read
    };
    c.add_page(&begin(id), &nothing).unwrap();
    assert_eq!(c.entity(id).unwrap().captures.len(), 2);
}

#[test]
fn it_travels_with_the_case_only_if_asked() {
    let (c, id) = case();
    for n in 1..=2 {
        let kept = new("T", Some("Secret words"), Some(&picture(n)))
            .check(CaptureWay::Browser)
            .unwrap();
        c.add_capture(id, &kept).unwrap();
    }
    let gone = c.entity(id).unwrap().captures[0].id;
    c.delete_capture(gone).unwrap();
    let without = c.export(options(false)).unwrap().write().unwrap();
    assert!(!without.contains("Secret words") && !without.contains(PAGE));

    let text = c.export(options(true)).unwrap().write().unwrap();
    assert!(
        !text.contains(&BASE64_STANDARD.encode(picture(2))),
        "what was deleted stays behind"
    );
    let again = SqliteCase::from_data(Arc::new(SystemClock), &CaseData::read(&text).unwrap()).unwrap();
    let there = again.entity(EntityId(1)).unwrap().captures;
    assert_eq!(there.len(), 1);
    assert_eq!(there[0].way, CaptureWay::Browser);
    assert!(again.capture(there[0].id).unwrap().unchanged);
    assert_eq!(again.export(options(true)).unwrap().write().unwrap(), text);

    // Altered captures are imported, but flagged.
    let altered = text.replace("Secret words", "Secret sword");
    let altered = SqliteCase::from_data(Arc::new(SystemClock), &CaseData::read(&altered).unwrap()).unwrap();
    assert!(!altered.capture(there[0].id).unwrap().unchanged);
    // Invalid references and addresses.
    for (from, to) in [
        (r#""way":"browser""#, r#""way":"else""#),
        (PAGE, "javascript:alert(1)"),
        (r#""captures":[{"entity":1"#, r#""captures":[{"entity":9"#),
        (r#""captures":[{"entity":1"#, r#""captures":[{"run":9,"entity":1"#),
        (r#""hash":""#, r#""hash":"x"#),
    ] {
        assert!(text.contains(from), "{from}");
        let bad = CaseData::read(&text.replacen(from, to, 1))
            .and_then(|d| SqliteCase::from_data(Arc::new(SystemClock), &d));
        assert!(matches!(bad, Err(CaseError::BadExport)), "{from}");
    }
}

/// Regression: a source that answered within the same millisecond was taken for manual input.
#[test]
fn how_fast_a_source_answers_does_not_matter() {
    struct Still;
    impl osint_engine::Clock for Still {
        fn now(&self) -> i64 {
            5
        }
    }
    let c = SqliteCase::in_memory(Arc::new(Still)).unwrap();
    let id = start_with(&c);
    let run = c.start_run(&begin(id)).unwrap();
    let property = Property::new("registrar", "One").unwrap();
    let says = Finding::new(Found::Property(domain("start.example"), property), C::Likely);
    c.save(run, &[says], None, 5).unwrap();
    c.finish_run(run, Outcome::Found, None).unwrap();
    assert_eq!(run_history(&c, id).unwrap().len(), 1);
    let again = SqliteCase::from_data(Arc::new(Still), &c.export(options(true)).unwrap()).unwrap();
    assert_eq!(run_history(&again, EntityId(1)).unwrap().len(), 1);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn any_text_stays_what_it_was(title in ".{0,40}", text in "(?s).{1,200}", mark: u8) {
        let (c, id) = case();
        let kept = new(&title, Some(&text), Some(&picture(mark))).check(CaptureWay::Hand).unwrap();
        let all = c.capture(c.add_capture(id, &kept).unwrap()).unwrap();
        prop_assert!(all.unchanged);
        prop_assert_eq!(&all.text, &kept.text);
        prop_assert_eq!(all.proof.lines().count(), 7, "nothing in it can add a line");
        let again = new(&kept.title, kept.text.as_deref(), None).check(CaptureWay::Hand);
        if let Ok(again) = again {
            prop_assert_eq!(again.text, kept.text);
        }
    }
}
