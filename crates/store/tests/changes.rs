//! Comparing lookups. Incomplete lookups must never cause "gone".

#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed test should stop")]

use osint_engine::{
    About, Case, CaseError, Clock, PageRead, RunChanges, RunStart, compare_runs, run_history,
};
use osint_model::{
    Confidence as C, Entity, EntityId, EntityType as T, Finding, Found, Outcome as O, Period, Problem,
    Property, RunId,
};
use osint_store::SqliteCase;
use proptest::prelude::*;
use std::sync::{
    Arc,
    atomic::{AtomicI64, Ordering},
};

/// Advances one second per call.
struct Ticking(AtomicI64);
impl Clock for Ticking {
    fn now(&self) -> i64 {
        self.0.fetch_add(1000, Ordering::Relaxed)
    }
}

fn domain(text: &str) -> Entity {
    Entity::new(T::DOMAIN, text).unwrap()
}
fn link(to: &str, relation: &str) -> Finding {
    Finding::new(
        Found::Link {
            from: domain("start.example"),
            to: domain(to),
            relation: relation.to_owned(),
            share: None,
        },
        C::Likely,
    )
}
fn has(of: &str, name: &str, value: &str) -> Finding {
    let property = Property::new(name, value).unwrap();
    Finding::new(Found::Property(domain(of), property), C::Likely)
}

fn case() -> (SqliteCase, EntityId) {
    let c = SqliteCase::in_memory(Arc::new(Ticking(AtomicI64::new(1_800_000_000_000)))).unwrap();
    let is = Finding::new(Found::Entity(domain("start.example")), C::Confirmed);
    let id = c.add(&[is]).unwrap().entities[0];
    (c, id)
}
fn begin(source: &str, revision: i64, input: EntityId) -> RunStart {
    RunStart {
        asked_with: None,
        source: source.to_owned(),
        source_name: source.to_owned(),
        revision,
        origin: None,
        input,
    }
}
fn look(c: &dyn Case, start: &RunStart, at: i64, found: &[Finding], end: O) -> RunId {
    let run = c.start_run(start).unwrap();
    if !found.is_empty() {
        c.save(run, found, None, at).unwrap();
    }
    let problem = matches!(end, O::PartlyDone | O::CouldNotCheck).then_some(Problem::Unavailable);
    c.finish_run(run, end, problem).unwrap();
    run
}
fn names(c: &dyn Case, of: &[osint_engine::Named]) -> Vec<String> {
    let ids: Vec<_> = of.iter().map(|n| n.entity).collect();
    let mut all: Vec<_> = c.rows(&ids).unwrap().into_iter().map(|e| e.display).collect();
    all.sort();
    all
}
/// (subject, before, after)
fn changed(r: &RunChanges) -> Vec<(String, Vec<String>, Vec<String>)> {
    let values = |v: &[osint_engine::Said]| v.iter().map(|s| s.value.clone().unwrap_or_default()).collect();
    r.changed
        .iter()
        .map(|d| {
            let what = match (&d.about, &d.property) {
                (_, Some(p)) => p.clone(),
                (About::Link { relation, .. }, None) => relation.clone(),
                (About::Entity(_), None) => panic!("that an entity exists is said elsewhere"),
            };
            (what, values(&d.before), values(&d.after))
        })
        .collect()
}

#[test]
fn what_is_new_gone_and_different_is_told_once() {
    let (c, id) = case();
    let s = begin("a", 1, id);
    let old = [
        link("stays.example", "subdomain"),
        link("goes.example", "mail_server"),
        has("goes.example", "status", "old"),
        has("start.example", "registrar", "One"),
        has("start.example", "status", "locked"),
        has("start.example", "status", "active"),
    ];
    let new = [
        link("stays.example", "subdomain"),
        link("stays.example", "name_server"),
        link("comes.example", "mail_server"),
        has("comes.example", "status", "new"),
        has("start.example", "registrar", "Two"),
        has("start.example", "status", "active"),
    ];
    let (a, b) = (look(&c, &s, 1, &old, O::Found), look(&c, &s, 2, &new, O::Found));
    let r = compare_runs(&c, a, b).unwrap();
    assert!(r.compared && r.new_is_sure && r.gone_is_sure && !r.same_reply && !r.edited);
    assert_eq!(names(&c, &r.new), ["comes.example"]);
    assert_eq!(names(&c, &r.gone), ["goes.example"]);
    assert_eq!(r.gone[0].relation.as_deref(), Some("mail_server"));
    assert_eq!((r.new_count, r.gone_count, r.same), (1, 1, 1));
    // Properties of the new and gone entities are part of them, and unchanged values are omitted.
    let (one, two, locked) = (vec!["One".into()], vec!["Two".into()], vec!["locked".into()]);
    let mut all = changed(&r);
    all.sort();
    assert_eq!(
        all,
        [
            ("name_server".to_owned(), vec![], vec![String::new()]),
            ("registrar".to_owned(), one, two),
            ("status".to_owned(), locked, vec![]),
        ]
    );
}

#[test]
fn what_an_incomplete_lookup_did_not_see_is_not_gone() {
    let (c, id) = case();
    let s = begin("a", 1, id);
    let full = [link("one.example", "subdomain"), link("two.example", "subdomain")];
    let a = look(&c, &s, 1, &full, O::Found);
    let part = look(&c, &s, 2, &full[..1], O::PartlyDone);
    let down = look(&c, &s, 3, &[], O::CouldNotCheck);
    let none = look(&c, &s, 4, &[], O::NothingFound);

    let r = compare_runs(&c, a, part).unwrap();
    assert!(r.compared && r.new_is_sure && !r.gone_is_sure);
    assert_eq!(names(&c, &r.gone), ["two.example"]);
    let r = compare_runs(&c, part, none).unwrap();
    assert!(r.compared && !r.new_is_sure && r.gone_is_sure);
    // Failed lookups are not compared.
    for (x, y) in [(a, down), (down, none)] {
        let r = compare_runs(&c, x, y).unwrap();
        assert!(!r.compared && !r.same_reply);
        assert_eq!((r.new_count, r.gone_count, r.changed_count), (0, 0, 0));
    }
    // "Nothing found" is a valid answer.
    let r = compare_runs(&c, a, none).unwrap();
    assert!(r.compared && r.gone_is_sure);
    assert_eq!(r.gone_count, 2);
}

#[test]
fn a_kept_reply_and_an_edited_source_are_named() {
    let (c, id) = case();
    let one = [link("one.example", "subdomain")];
    let a = look(&c, &begin("a", 1, id), 7, &one, O::Found);
    let b = look(&c, &begin("a", 1, id), 7, &one, O::Found);
    let edited = look(&c, &begin("a", 2, id), 9, &one, O::Found);
    let r = compare_runs(&c, a, b).unwrap();
    assert!(r.same_reply && !r.edited);
    let r = compare_runs(&c, b, edited).unwrap();
    assert!(!r.same_reply && r.edited);
    assert_eq!((r.new_count, r.gone_count, r.changed_count, r.same), (0, 0, 0, 1));
}

#[test]
fn the_end_of_a_link_is_a_change() {
    let (c, id) = case();
    let s = begin("a", 1, id);
    let ends = |to| Finding {
        period: Period {
            from: Some(5),
            to,
            ..Period::default()
        },
        ..link("firm.example", "director_of")
    };
    let a = look(&c, &s, 1, &[ends(None)], O::Found);
    let b = look(&c, &s, 2, &[ends(Some(9))], O::Found);
    let r = compare_runs(&c, a, b).unwrap();
    assert_eq!((r.new_count, r.gone_count, r.changed_count), (0, 0, 1));
    assert_eq!(
        (r.changed[0].before[0].period.to, r.changed[0].after[0].period.to),
        (None, Some(9))
    );
}

#[test]
fn only_lookups_of_the_same_kind_are_compared() {
    let (c, id) = case();
    let found = [link("one.example", "subdomain")];
    let a = look(&c, &begin("a", 1, id), 1, &found, O::Found);
    let other_source = look(&c, &begin("b", 1, id), 2, &found, O::Found);
    let one = c.entities(None, 9).unwrap()[1].id;
    let other_input = look(&c, &begin("a", 1, one), 3, &[], O::NothingFound);
    // Manual input is not an answer of the source.
    let read = PageRead {
        page: "https://pages.example/".to_owned(),
        findings: Vec::new(),
        quote: None,
        capture: None,
    };
    c.add_page(&begin("a", 1, id), &read).unwrap();
    let by_hand = c.runs(None, 1, None).unwrap()[0].id;
    let withdrawn = look(&c, &begin("a", 1, id), 4, &found, O::Found);
    c.withdraw_run(withdrawn).unwrap();
    let open = c.start_run(&begin("a", 1, id)).unwrap();
    for b in [other_source, other_input, by_hand, withdrawn, open, a] {
        let r = compare_runs(&c, a, b);
        assert!(matches!(r, Err(CaseError::NotAllowed)), "{b:?} {r:?}");
    }
    assert!(matches!(compare_runs(&c, a, RunId(99)), Err(CaseError::NotFound)));
    let ids: Vec<_> = run_history(&c, id).unwrap().iter().map(|r| r.id).collect();
    assert_eq!(ids, [other_source, a]);
}

#[test]
fn merged_and_deleted_things_are_no_changes() {
    let (c, id) = case();
    let s = begin("a", 1, id);
    let a = look(&c, &s, 1, &[link("one.example", "subdomain")], O::Found);
    let two = [
        link("two.example", "subdomain"),
        link("junk.example", "subdomain"),
    ];
    let b = look(&c, &s, 2, &two, O::Found);
    let of = |name: &str| {
        c.entities(None, 9)
            .unwrap()
            .into_iter()
            .find(|e| e.display == name)
            .unwrap()
            .id
    };
    c.delete_entities(&[of("junk.example")]).unwrap();
    c.merge(of("one.example"), of("two.example"), "").unwrap();
    let r = compare_runs(&c, a, b).unwrap();
    assert_eq!((r.new_count, r.gone_count, r.same), (0, 0, 1));
    // Lookups of merged entities belong to the visible one.
    let own = begin("b", 1, of("one.example"));
    look(&c, &own, 3, &[], O::NothingFound);
    assert_eq!(run_history(&c, of("one.example")).unwrap().len(), 1);
}

fn lists() -> impl Strategy<Value = Vec<(u8, u8, u8)>> {
    prop::collection::vec((0..4u8, 0..5u8, 0..3u8), 0..12)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn a_comparison_turns_around_and_leaves_nothing_out(x in lists(), y in lists()) {
        let finding = |&(kind, name, value): &(u8, u8, u8)| match kind {
            0 => link(&format!("n{name}.example"), &format!("relation_{value}")),
            1 => has("start.example", &format!("p{name}"), &value.to_string()),
            _ => has(&format!("n{name}.example"), "status", &value.to_string()),
        };
        let (x, y): (Vec<_>, Vec<_>) = (x.iter().map(finding).collect(), y.iter().map(finding).collect());
        let (c, id) = case();
        let s = begin("a", 1, id);
        let runs = [&x, &y, &x].map(|f| look(&c, &s, 1, f, O::Found));
        let there = compare_runs(&c, runs[0], runs[1]).unwrap();
        let back = compare_runs(&c, runs[1], runs[2]).unwrap();
        let same = compare_runs(&c, runs[0], runs[2]).unwrap();
        prop_assert_eq!((same.new_count, same.gone_count, same.changed_count), (0, 0, 0));
        prop_assert_eq!(&there.new, &back.gone);
        prop_assert_eq!(&there.gone, &back.new);
        prop_assert_eq!(there.same, back.same);
        let turned: Vec<_> = back.changed.iter().map(|d| (&d.about, &d.property, &d.after, &d.before)).collect();
        let straight: Vec<_> = there.changed.iter().map(|d| (&d.about, &d.property, &d.before, &d.after)).collect();
        prop_assert_eq!(straight, turned);
        // Every difference is reported, on its own or as part of an entity.
        let differ = x.iter().any(|f| !y.contains(f)) || y.iter().any(|f| !x.contains(f));
        prop_assert_eq!(differ, there.new_count + there.gone_count + there.changed_count > 0);
    }
}

#[test]
fn an_unfinished_lookup_counts_as_not_checked() {
    let (c, id) = case();
    let cut = c.start_run(&begin("a", 1, id)).unwrap();
    let empty = c.start_run(&begin("b", 1, id)).unwrap();
    c.finish_run(empty, O::NothingFound, None).unwrap();
    let only = |o| -> Vec<RunId> {
        let runs = c.runs(None, 10, Some(o)).unwrap();
        runs.iter().map(|r| r.id).collect()
    };
    assert_eq!(only(O::CouldNotCheck), [cut]);
    assert_eq!(only(O::NothingFound), [empty]);
    assert!(only(O::Found).is_empty());
}
