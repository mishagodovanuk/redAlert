//! Case files: claims, conflicts, merges, undo.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed test should stop")]

use osint_engine::{
    Case, CaseData, CaseError, ChangeKind, Clock, ExportOptions, LabelBy, PageRead, Position, RunStart,
};
use osint_model::{
    Confidence as C, Entity, EntityDetails, EntityId, EntityType as T, Finding, Found, GraphId,
    NOT_USED_BY_MANY, Outcome, Period, Property, RunId, USED_BY_MANY, with_derived,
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

fn case() -> SqliteCase {
    SqliteCase::in_memory(Arc::new(Ticking(AtomicI64::new(1_800_000_000_000)))).unwrap()
}
fn e(kind: T, text: &str) -> Entity {
    Entity::new(kind, text).unwrap()
}
fn domain(text: &str) -> Entity {
    e(T::DOMAIN, text)
}
fn is(entity: Entity) -> Finding {
    Finding::new(Found::Entity(entity), C::Confirmed)
}
fn has(entity: Entity, name: &str, value: &str) -> Finding {
    Finding::new(
        Found::Property(entity, Property::new(name, value).unwrap()),
        C::Likely,
    )
}
fn link(from: Entity, to: Entity, relation: &str) -> Finding {
    Finding::new(
        Found::Link {
            from,
            to,
            relation: relation.to_owned(),
            share: None,
        },
        C::Likely,
    )
}
fn add(c: &dyn Case, entity: Entity) -> EntityId {
    c.add(&[is(entity)]).unwrap().entities[0]
}
fn start(source: &str, origin: Option<&str>, input: EntityId) -> RunStart {
    RunStart {
        asked_with: None,
        source: source.to_owned(),
        source_name: source.to_uppercase(),
        revision: 1,
        origin: origin.map(str::to_owned),
        input,
    }
}
fn run(c: &dyn Case, source: &str, origin: Option<&str>, input: EntityId, findings: &[Finding]) -> RunId {
    let run = c.start_run(&start(source, origin, input)).unwrap();
    c.save(run, findings, Some(b"{\"raw\":true}"), 7).unwrap();
    c.finish_run(run, Outcome::Found, None).unwrap();
    run
}
fn names(c: &dyn Case) -> Vec<String> {
    c.entities(None, 1000)
        .unwrap()
        .into_iter()
        .map(|e| e.display)
        .collect()
}

/// Visible state as text. Lookups are excluded, since they stay after undo.
fn view(c: &dyn Case) -> String {
    let entities = c.entities(None, 1000).unwrap();
    let details: Vec<_> = entities
        .iter()
        .map(|e| EntityDetails {
            looks: Vec::new(),
            ..c.entity(e.id).unwrap()
        })
        .collect();
    let words = ["example", "note", "tag", "one"].map(|w| c.search(w, 1000).unwrap());
    let info = c.info().unwrap();
    assert_eq!(info.entities as usize, entities.len());
    let links = c.links(None, 1000).unwrap();
    assert_eq!(info.links as usize, links.len());
    let claims: Vec<_> = links.iter().map(|l| c.link_claims(l.id).unwrap()).collect();
    format!(
        "{details:?}\n{links:?}\n{claims:?}\n{:?}\n{words:?}",
        c.graphs()
            .unwrap()
            .into_iter()
            .map(|g| (c.positions(g.id).unwrap(), g))
            .collect::<Vec<_>>()
    )
}

#[test]
fn what_was_read_on_a_page_is_a_lookup_of_its_own() {
    let c = case();
    let id = add(&c, domain("example.com"));
    let gone = add(&c, domain("found.example"));
    c.delete_entities(&[gone]).unwrap();
    let read = PageRead {
        page: "https://directory.example/?q=example.com".to_owned(),
        findings: vec![link(domain("example.com"), domain("found.example"), "related_to")],
        quote: Some("found.example belongs to it".to_owned()),
        capture: None,
    };
    let before = view(&c);
    let saved = c.add_page(&start("p", Some("Directory"), id), &read).unwrap();
    assert_eq!((saved.new_claims, saved.hidden), (3, 0));
    assert_eq!(
        names(&c),
        ["example.com", "found.example"],
        "what the user names comes back"
    );

    let claims = c.link_claims(saved.links[0]).unwrap();
    assert_eq!(claims.len(), 1);
    assert_eq!(claims[0].page.as_ref(), Some(&read.page));
    assert_eq!(claims[0].source.as_deref(), Some("P"));
    assert_eq!(c.reply(claims[0].id).unwrap(), b"found.example belongs to it");
    let look = c.runs(None, 1, None).unwrap().pop().unwrap();
    assert_eq!(
        (look.outcome, look.page.as_ref()),
        (Some(Outcome::Found), Some(&read.page))
    );
    assert_eq!(c.undo().unwrap(), Some(ChangeKind::Run));
    assert_eq!(view(&c), before);
    c.redo().unwrap();
    assert_eq!(names(&c).len(), 2);

    let nothing = PageRead {
        findings: Vec::new(),
        quote: None,
        ..read
    };
    c.add_page(&start("q", None, id), &nothing).unwrap();
    let looks = || {
        c.entity(id)
            .unwrap()
            .looks
            .into_iter()
            .map(|r| r.outcome)
            .collect::<Vec<_>>()
    };
    assert_eq!(looks(), [Some(Outcome::NothingFound), Some(Outcome::Found)]);
    c.undo().unwrap();
    assert_eq!(looks(), [Some(Outcome::Found)], "a mistake can be taken back");
    let unknown = start("p", None, EntityId(99));
    assert!(matches!(c.add_page(&unknown, &nothing), Err(CaseError::NotFound)));
}

#[test]
fn a_verdict_is_marked_and_the_last_look_of_each_source_is_known() {
    let c = case();
    let id = add(&c, domain("example.com"));
    let score = |value| Finding {
        verdict: true,
        ..has(domain("example.com"), "score", value)
    };
    let first = run(&c, "a", None, id, &[score("1")]);
    run(
        &c,
        "b",
        None,
        id,
        &[has(domain("example.com"), "registrar", "One")],
    );
    let empty = c.start_run(&start("b", None, id)).unwrap();
    c.finish_run(empty, Outcome::NothingFound, None).unwrap();
    c.start_run(&start("c", None, id)).unwrap(); // still at it

    let d = c.entity(id).unwrap();
    let verdicts: Vec<_> = d.claims.iter().filter(|c| c.verdict).collect();
    assert_eq!(verdicts.len(), 1);
    assert_eq!(verdicts[0].value.as_deref(), Some("1"));
    let looks: Vec<_> = d.looks.iter().map(|r| (r.id, r.outcome)).collect();
    assert_eq!(
        looks,
        [
            (empty, Some(Outcome::NothingFound)),
            (first, Some(Outcome::Found))
        ]
    );

    // Withdrawn runs don't count as lookups.
    c.undo().unwrap();
    let kept = c.entity(id).unwrap();
    assert!(kept.looks.iter().any(|r| r.id == first));
    assert!(kept.claims.iter().any(|c| c.property.is_none() && !c.verdict));
}

#[test]
fn sources_that_disagree_stay_side_by_side() {
    let c = case();
    let id = add(&c, domain("example.com"));
    run(
        &c,
        "a",
        None,
        id,
        &[has(domain("example.com"), "registrar", "One")],
    );
    run(
        &c,
        "b",
        None,
        id,
        &[has(domain("example.com"), "registrar", "Two")],
    );
    c.add_property(
        id,
        &Property::new("registrar", "Three").unwrap(),
        C::Confirmed,
        Period::default(),
    )
    .unwrap();
    let claims = c.entity(id).unwrap().claims;
    let values: Vec<_> = claims.iter().filter_map(|c| c.value.as_deref()).collect();
    assert_eq!(
        values,
        ["Three", "One", "Two"],
        "the best supported comes first, none is hidden"
    );
    let one = claims.iter().find(|c| c.value.as_deref() == Some("One")).unwrap();
    assert_eq!(one.source.as_deref(), Some("A"));
}

#[test]
fn what_many_use_is_marked_and_the_user_has_the_last_word() {
    let c = case();
    let ip = || e(T::IP, "192.0.2.7");
    let id = add(&c, ip());
    let says = |value| Property::new(USED_BY_MANY, value).unwrap();
    let state = |value| c.add_property(id, &says(value), C::Confirmed, Period::default());
    let shared = || c.entity(id).unwrap().entity.shared;
    assert!(!shared());

    let first = run(&c, "a", None, id, &[has(ip(), USED_BY_MANY, "CDN")]);
    run(&c, "b", None, id, &[has(ip(), USED_BY_MANY, "No")]);
    assert!(shared(), "one source is enough");
    assert!(c.entities(None, 10).unwrap()[0].shared, "lists say so too");
    state(NOT_USED_BY_MANY).unwrap();
    assert!(!shared());
    state("Shared hosting").unwrap();
    assert!(shared(), "the later statement counts");
    c.undo().unwrap();
    assert!(!shared());
    c.undo().unwrap();
    assert!(shared());
    c.withdraw_run(first).unwrap();
    assert!(!shared(), "what was withdrawn marks nothing");

    let other = add(&c, e(T::IP, "192.0.2.8"));
    c.add_property(other, &says("CDN"), C::Likely, Period::default())
        .unwrap();
    c.merge(id, other, "same machine").unwrap();
    assert!(shared());
}

#[test]
fn readers_of_the_same_records_count_as_one_origin() {
    let c = case();
    let id = add(&c, domain("example.com"));
    let found = [link(
        domain("example.com"),
        domain("www.example.com"),
        "certificate",
    )];
    run(&c, "a", Some("Certificate logs"), id, &found);
    run(&c, "b", Some("Certificate logs"), id, &found);
    let support = c.links(None, 10).unwrap()[0].support;
    assert_eq!(
        (support.sources, support.origins, support.confidence),
        (2, 1, C::Likely)
    );
    run(&c, "c", None, id, &found);
    assert_eq!(c.links(None, 10).unwrap()[0].support.origins, 2);
}

#[test]
fn one_link_can_have_two_periods() {
    let c = case();
    let id = add(&c, domain("example.com"));
    let during = |from, to| Finding {
        period: Period {
            from: Some(from),
            to,
            ..Period::default()
        },
        ..link(domain("example.com"), e(T::IP, "192.0.2.1"), "resolves_to")
    };
    run(
        &c,
        "a",
        None,
        id,
        &[during(1, Some(2)), during(5, None), during(5, None)],
    );
    let links = c.links(None, 10).unwrap();
    assert_eq!(links.len(), 1);
    let periods: Vec<_> = c
        .link_claims(links[0].id)
        .unwrap()
        .iter()
        .map(|c| (c.period.from, c.period.to))
        .collect();
    assert_eq!(periods, [(Some(1), Some(2)), (Some(5), None)]);
    let wrong = Finding {
        period: Period {
            from: Some(9),
            to: Some(1),
            ..Period::default()
        },
        ..is(domain("bad.example"))
    };
    assert!(matches!(c.add(&[wrong]), Err(CaseError::NotAllowed)));
    assert!(
        !names(&c).contains(&"bad.example".to_owned()),
        "a failed action leaves nothing behind"
    );
}

#[test]
fn withdrawing_a_run_keeps_what_others_support() {
    let c = case();
    let id = add(&c, domain("example.com"));
    let (www, api, mail) = (
        domain("www.example.com"),
        domain("api.example.com"),
        domain("mail.example.com"),
    );
    let first = run(&c, "a", None, id, &[is(www.clone()), is(api), is(mail)]);
    run(&c, "b", None, id, &[is(www)]);
    let api_id = c.search("api", 5).unwrap()[0].id;
    c.add_note(api_id, "my note").unwrap();
    let before = view(&c);
    c.withdraw_run(first).unwrap();
    assert_eq!(
        names(&c),
        ["example.com", "www.example.com", "api.example.com"],
        "mail had nothing else"
    );
    assert_eq!(
        c.entity(api_id).unwrap().entity.support.sources,
        0,
        "a note is no evidence"
    );
    assert_eq!(c.undo().unwrap(), Some(ChangeKind::WithdrawRun));
    assert_eq!(view(&c), before);
}

#[test]
fn a_finished_run_is_one_undo_step() {
    let c = case();
    let id = add(&c, domain("example.com"));
    let before = view(&c);
    let found = with_derived(vec![
        is(e(T::URL, "https://www.example.com/")),
        is(domain("*.example.com")),
    ]);
    run(&c, "a", None, id, &found);
    let after = view(&c);
    assert_eq!(names(&c).len(), 3);
    assert_eq!(c.undo().unwrap(), Some(ChangeKind::Run));
    assert_eq!(view(&c), before);
    assert_eq!(c.redo().unwrap(), Some(ChangeKind::Run));
    assert_eq!(view(&c), after);
    assert_eq!(c.redo().unwrap(), None);
}

#[test]
fn a_deleted_entity_stays_away_until_the_user_wants_it() {
    let c = case();
    let id = add(&c, domain("example.com"));
    let found = [link(
        domain("example.com"),
        domain("www.example.com"),
        "certificate",
    )];
    run(&c, "a", None, id, &found);
    let www = c.search("www", 5).unwrap()[0].id;
    c.delete_entities(&[www]).unwrap();
    assert!(c.links(None, 10).unwrap().is_empty(), "its links go with it");
    let again = c.start_run(&start("b", None, id)).unwrap();
    let saved = c.save(again, &found, None, 7).unwrap();
    assert_eq!(saved.hidden, 1, "the user is told that something stays hidden");
    assert_eq!(names(&c), ["example.com"]);
    add(&c, domain("www.example.com"));
    assert_eq!(names(&c), ["example.com", "www.example.com"]);
}

#[test]
fn several_entities_are_deleted_and_brought_back_together() {
    let c = case();
    let ids = ["a.example", "b.example", "c.example"].map(|d| add(&c, domain(d)));
    c.merge(ids[0], ids[1], "same").unwrap();
    // Two ids of the same merge group are fine.
    c.delete_entities(&ids).unwrap();
    assert!(names(&c).is_empty());
    assert_eq!(c.undo().unwrap(), Some(ChangeKind::Delete));
    assert_eq!(names(&c), ["a.example", "c.example"]);
    assert!(c.delete_entities(&[ids[2], EntityId(99)]).is_err());
    assert_eq!(names(&c).len(), 2, "all or nothing");
}

#[test]
fn a_merge_shows_one_entity_and_can_be_taken_back() {
    let c = case();
    let a = add(&c, domain("one.example"));
    let b = add(&c, domain("two.example"));
    let d = add(&c, domain("three.example"));
    c.add_link(b, d, "redirects_to", None, C::Likely, Period::default())
        .unwrap();
    c.add_link(a, b, "same_owner", None, C::Possible, Period::default())
        .unwrap();
    c.set_tag(&[b], "tag", true).unwrap();
    let before = view(&c);
    let merge = c.merge(a, b, "same content").unwrap();
    assert_eq!(names(&c), ["one.example", "three.example"]);
    let shown = c.entity(b).unwrap();
    assert_eq!((shown.entity.id, shown.merges.len()), (a, 1));
    assert_eq!(shown.tags, ["tag"]);
    assert_eq!(
        shown.links.len(),
        1,
        "the link between the two is no link any more"
    );
    assert_eq!((shown.links[0].from, shown.links[0].to), (a, d));
    assert_eq!(
        c.search("two", 5).unwrap()[0].id,
        a,
        "the old name still finds it"
    );
    c.set_tag(&[a], "tag", false).unwrap();
    assert!(c.entity(a).unwrap().tags.is_empty());
    c.undo().unwrap();
    // Chained merge: 3 <- 1 <- 2.
    c.merge(d, a, "").unwrap();
    assert_eq!(c.entity(b).unwrap().entity.id, d);
    assert!(
        matches!(c.merge(b, a, ""), Err(CaseError::NotAllowed)),
        "they are the same already"
    );
    c.undo().unwrap();
    c.unmerge(merge).unwrap();
    assert_eq!(view(&c), before);
}

#[test]
fn only_like_can_be_merged_and_only_own_claims_deleted() {
    let c = case();
    let id = add(&c, domain("example.com"));
    let ip = add(&c, e(T::IP, "192.0.2.1"));
    assert!(matches!(c.merge(id, ip, ""), Err(CaseError::NotAllowed)));
    run(
        &c,
        "a",
        None,
        id,
        &[has(domain("example.com"), "registrar", "One")],
    );
    let theirs = c
        .entity(id)
        .unwrap()
        .claims
        .iter()
        .find(|c| c.run.is_some())
        .unwrap()
        .id;
    assert!(matches!(c.delete_claim(theirs), Err(CaseError::NotAllowed)));
    assert!(matches!(c.entity(EntityId(99)), Err(CaseError::NotFound)));
    assert!(matches!(c.add_note(EntityId(99), "x"), Err(CaseError::NotFound)));
}

#[test]
fn the_raw_reply_can_be_read_back() {
    let c = case();
    let id = add(&c, domain("example.com"));
    let many: Vec<_> = (0..50)
        .map(|i| is(domain(&format!("h{i}.example.com"))))
        .collect();
    run(&c, "a", None, id, &many);
    let claim = c.entity(c.search("h7", 5).unwrap()[0].id).unwrap().claims[0].clone();
    assert!(claim.has_reply);
    assert_eq!(claim.fetched_at, 7, "when it was fetched, not when it was saved");
    assert_eq!(c.reply(claim.id).unwrap(), b"{\"raw\":true}");
}

#[test]
fn search_understands_ukrainian_and_takes_operators_as_text() {
    let c = case();
    add(&c, e(T::ADDRESS, "вул. Солом\u{2BC}янська, Київ"));
    add(&c, domain("приклад.укр"));
    let hits = |q: &str| c.search(q, 10).unwrap().len();
    assert_eq!(hits("СОЛОМ'ЯНСЬКА"), 1);
    assert_eq!(hits("київ солом\u{2019}ян"), 1, "all words, in any order");
    assert_eq!(hits("Киі\u{308}в"), 1, "a letter in two parts is the same letter");
    assert_eq!(hits("ПРИКЛАД"), 1);
    assert_eq!(hits("xn--j1amh"), 1);
    assert_eq!(hits("\" OR київ NOT *"), 0);
    assert_eq!(hits("  "), 0);
}

const fn at(entity: EntityId, x: f64) -> Position {
    Position {
        entity,
        x,
        y: 0.0,
        pinned: false,
    }
}

#[test]
fn a_graph_holds_only_what_was_put_into_it() {
    let c = case();
    let (a, b, d) = (
        add(&c, domain("a.example")),
        add(&c, domain("b.example")),
        add(&c, domain("d.example")),
    );
    let g = c.add_graph(" Mail  servers ", &[at(a, 1.0), at(b, 2.0)]).unwrap();
    let inside = || {
        let list = c.positions(g).unwrap();
        list.iter().map(|p| (p.entity, p.x)).collect::<Vec<_>>()
    };
    assert_eq!(c.graphs().unwrap()[1].name, "Mail servers");
    assert_eq!(c.positions(GraphId::MAIN).unwrap(), []);

    // The visible entity takes the place of a merged one.
    let merge = c.merge(d, b, "same").unwrap();
    assert_eq!(inside(), [(a, 1.0), (d, 2.0)]);
    c.take_out(g, &[d]).unwrap();
    c.unmerge(merge).unwrap();
    assert_eq!(inside(), [(a, 1.0)]);
    assert_eq!(names(&c).len(), 3, "nothing left the case");

    assert!(matches!(
        c.take_out(GraphId::MAIN, &[a]),
        Err(CaseError::NotAllowed)
    ));
    assert!(matches!(
        c.delete_graph(GraphId::MAIN),
        Err(CaseError::NotAllowed)
    ));
    assert!(matches!(
        c.rename_graph(GraphId::MAIN, "x"),
        Err(CaseError::NotAllowed)
    ));
    for wrong in [
        c.settle(GraphId(9), &[at(a, 1.0)]),
        c.place(GraphId(9), &[]),
        c.delete_graph(GraphId(9)),
    ] {
        assert!(matches!(wrong, Err(CaseError::NotFound)));
    }
}

#[test]
fn undo_copes_with_places_the_app_chose_since() {
    let c = case();
    let (a, b) = (add(&c, domain("a.example")), add(&c, domain("b.example")));
    let g = c.add_graph("Mail", &[at(a, 1.0)]).unwrap();
    c.settle(g, &[at(b, 5.0)]).unwrap();
    c.place(g, &[at(b, 6.0)]).unwrap();
    assert_eq!(c.undo().unwrap(), Some(ChangeKind::Move));
    assert_eq!(c.undo().unwrap(), Some(ChangeKind::Graph));
    assert_eq!(c.graphs().unwrap().len(), 1);
    assert_eq!(c.redo().unwrap(), Some(ChangeKind::Graph));
    assert_eq!(c.redo().unwrap(), Some(ChangeKind::Move));
    let list = c.positions(g).unwrap();
    assert_eq!(list, [at(a, 1.0), at(b, 6.0)]);

    // Delete, restore, modify and delete again.
    c.delete_graph(g).unwrap();
    c.undo().unwrap();
    let d = add_quietly(&c);
    c.settle(g, &[at(d, 7.0)]).unwrap();
    assert_eq!(c.redo().unwrap(), Some(ChangeKind::Graph));
    assert_eq!(c.graphs().unwrap().len(), 1);
}

/// Active run: its entities exist without a user action.
fn add_quietly(c: &dyn Case) -> EntityId {
    let input = c.entities(None, 1).unwrap()[0].id;
    let run = c.start_run(&start("a", None, input)).unwrap();
    c.save(run, &[is(domain("d.example"))], None, 7).unwrap().entities[0]
}

#[test]
fn rows_count_notes_and_tags_of_all_that_was_merged() {
    let c = case();
    let (a, b) = (add(&c, domain("a.example")), add(&c, domain("b.example")));
    c.add_note(a, "one").unwrap();
    c.add_note(b, "two").unwrap();
    c.set_tag(&[a], "seen", true).unwrap();
    c.set_tag(&[b], "seen", true).unwrap();
    let marks = || {
        let list = c.entities(None, 9).unwrap();
        list.iter().map(|e| (e.notes, e.tags)).collect::<Vec<_>>()
    };
    assert_eq!(marks(), [(1, 1), (1, 1)]);
    c.merge(a, b, "same").unwrap();
    assert_eq!(marks(), [(2, 1)]);
    assert_eq!(c.search("a.example", 5).unwrap()[0].notes, 2);
}

#[test]
fn labels_agree_with_what_the_rows_count() {
    let c = case();
    let a = add(&c, domain("a.example"));
    let first = run(
        &c,
        "s",
        None,
        a,
        &[is(domain("a.example")), is(domain("b.example"))],
    );
    let b = c.entities(None, 9).unwrap()[1].id;
    c.set_tag(&[b], "late", true).unwrap();
    c.set_tag(&[a, b], "seen", true).unwrap();
    let read = |by| {
        let list = c.labels(by).unwrap();
        for e in c.entities(None, 9).unwrap() {
            let n = list.iter().filter(|l| l.members.contains(&e.id)).count();
            let wanted = if by == LabelBy::Tag {
                e.tags
            } else {
                e.support.sources
            };
            assert_eq!(n, wanted as usize);
        }
        list.into_iter().map(|l| (l.name, l.members)).collect::<Vec<_>>()
    };
    let named = |n: &str, m: &[EntityId]| (Some(n.to_owned()), m.to_vec());
    assert_eq!(read(LabelBy::Tag), [named("late", &[b]), named("seen", &[a, b])]);
    assert_eq!(read(LabelBy::Source), [(None, vec![a]), named("S", &[a, b])]);

    // The latest source name is used, also for merged entities.
    let mut again = start("s", None, a);
    again.source_name = "New name".to_owned();
    c.start_run(&again).unwrap();
    let merged = c.merge(a, b, "same").unwrap();
    assert_eq!(read(LabelBy::Tag), [named("late", &[a]), named("seen", &[a])]);
    assert_eq!(read(LabelBy::Source), [(None, vec![a]), named("New name", &[a])]);
    c.unmerge(merged).unwrap();

    c.withdraw_run(first).unwrap();
    assert_eq!(read(LabelBy::Source), [(None, vec![a])]);
    c.delete_entities(&[a, b]).unwrap();
    assert_eq!((read(LabelBy::Tag), read(LabelBy::Source)), (vec![], vec![]));
}

#[test]
fn a_run_knows_its_entities() {
    let c = case();
    let a = add(&c, domain("a.example"));
    let found = [
        link(domain("a.example"), domain("b.example"), "knows"),
        is(domain("d.example")),
    ];
    let r = run(&c, "a", None, a, &found);
    let all: Vec<_> = c.entities(None, 9).unwrap().iter().map(|e| e.id).collect();
    assert_eq!(all.len(), 3);
    assert_eq!(c.run_entities(r).unwrap(), all);
    let other = run(&c, "b", None, a, &[is(domain("d.example"))]);
    assert_eq!(c.run_entities(other).unwrap(), all[2..]);
    assert!(matches!(c.run_entities(RunId(9)), Err(CaseError::NotFound)));
}

#[test]
fn a_place_chosen_by_the_app_is_no_user_action() {
    let c = case();
    let (a, b) = (add(&c, domain("a.example")), add(&c, domain("b.example")));
    let xs = || {
        c.positions(GraphId::MAIN)
            .unwrap()
            .iter()
            .map(|p| (p.entity, p.x))
            .collect::<Vec<_>>()
    };
    c.place(GraphId::MAIN, &[at(a, 1.0)]).unwrap();
    c.undo().unwrap();
    c.settle(GraphId::MAIN, &[at(a, 2.0), at(b, 3.0), at(EntityId(99), 4.0)])
        .unwrap();
    assert_eq!(xs(), [(a, 2.0), (b, 3.0)]);
    c.settle(GraphId::MAIN, &[at(b, 5.0)]).unwrap();
    assert_eq!(xs(), [(a, 2.0), (b, 5.0)]);
    assert_eq!(c.redo().unwrap(), Some(ChangeKind::Move), "redo survives it");
    assert_eq!(xs(), [(a, 1.0), (b, 5.0)]);
    c.place(
        GraphId::MAIN,
        &[Position {
            pinned: true,
            ..at(b, 6.0)
        }],
    )
    .unwrap();
    c.settle(GraphId::MAIN, &[at(b, 7.0)]).unwrap();
    assert_eq!(xs(), [(a, 1.0), (b, 6.0)], "a pinned one stays");
    c.undo().unwrap();
    assert_eq!(xs(), [(a, 1.0), (b, 5.0)]);
    c.undo().unwrap();
    assert_eq!(
        c.undo().unwrap(),
        Some(ChangeKind::Add),
        "it is not in the list of changes"
    );
}

#[derive(Debug, Clone)]
enum Do {
    Add(usize),
    Link(usize, usize),
    Property(usize, u8),
    Delete(usize),
    DeleteLink(usize),
    DeleteClaim(usize),
    Merge(usize, usize),
    Unmerge,
    Note(usize),
    DeleteNote(usize),
    Tag(usize, bool),
    Place(usize, f64),
    Run(usize, Vec<(usize, usize)>),
    Page(usize, usize),
    Withdraw(i64),
    AddGraph(usize),
    RenameGraph(i64, u8),
    DeleteGraph(i64),
    PlaceIn(i64, usize, f64),
    TakeOut(i64, usize),
}

fn actions() -> impl Strategy<Value = Do> {
    let n = 0..6usize;
    prop_oneof![
        4 => n.clone().prop_map(Do::Add),
        2 => (n.clone(), n.clone()).prop_map(|(a, b)| Do::Link(a, b)),
        2 => (n.clone(), 0..3u8).prop_map(|(a, v)| Do::Property(a, v)),
        2 => n.clone().prop_map(Do::Delete),
        1 => n.clone().prop_map(Do::DeleteLink),
        1 => n.clone().prop_map(Do::DeleteClaim),
        2 => (n.clone(), n.clone()).prop_map(|(a, b)| Do::Merge(a, b)),
        1 => Just(Do::Unmerge),
        1 => n.clone().prop_map(Do::Note),
        1 => n.clone().prop_map(Do::DeleteNote),
        2 => (n.clone(), any::<bool>()).prop_map(|(a, on)| Do::Tag(a, on)),
        2 => (n.clone(), -1e6..1e6f64).prop_map(|(a, x)| Do::Place(a, x)),
        3 => (n.clone(), prop::collection::vec((n.clone(), n.clone()), 0..5)).prop_map(|(a, l)| Do::Run(a, l)),
        2 => (n.clone(), n).prop_map(|(a, b)| Do::Page(a, b)),
        1 => (1..5i64).prop_map(Do::Withdraw),
        1 => (0..6usize).prop_map(Do::AddGraph),
        1 => (1..4i64, 0..3u8).prop_map(|(g, n)| Do::RenameGraph(g, n)),
        1 => (1..4i64).prop_map(Do::DeleteGraph),
        2 => (2..4i64, 0..6usize, -1e6..1e6f64).prop_map(|(g, a, x)| Do::PlaceIn(g, a, x)),
        1 => (1..4i64, 0..6usize).prop_map(|(g, a)| Do::TakeOut(g, a)),
    ]
}

/// Tries an action. Refused ones must not change anything. Returns whether it was applied.
fn perform(c: &dyn Case, action: &Do) -> bool {
    let host = |i: usize| domain(&format!("h{i}.example"));
    let seen = c.entities(None, 100).unwrap();
    let id = |i: usize| seen.get(i).map_or(EntityId(999), |e| e.id);
    let details = |i: usize| c.entity(id(i)).ok();
    let skipped = Err(CaseError::NotFound);
    let period = Period::default();
    let done = match action {
        Do::Add(i) => c.add(&[is(host(*i))]).map(drop),
        Do::Link(a, b) => c
            .add_link(id(*a), id(*b), "knows", None, C::Likely, period)
            .map(drop),
        Do::Property(a, v) => c.add_property(
            id(*a),
            &Property::new("registrar", &format!("one {v}")).unwrap(),
            C::Likely,
            period,
        ),
        Do::Delete(a) => c.delete_entities(&[id(*a)]),
        Do::DeleteLink(i) => c
            .links(None, 100)
            .unwrap()
            .get(*i)
            .map_or(skipped, |l| c.delete_link(l.id)),
        Do::DeleteClaim(a) => details(*a)
            .and_then(|mut d| d.claims.pop())
            .map_or(skipped, |claim| c.delete_claim(claim.id)),
        Do::Merge(a, b) => c.merge(id(*a), id(*b), "why").map(drop),
        Do::Unmerge => {
            let merge = seen.iter().find_map(|e| c.entity(e.id).unwrap().merges.pop());
            merge.map_or(skipped, |m| c.unmerge(m.id))
        }
        Do::Note(a) => c.add_note(id(*a), "A note").map(drop),
        Do::DeleteNote(a) => details(*a)
            .and_then(|mut d| d.notes.pop())
            .map_or(skipped, |n| c.delete_note(n.id)),
        Do::Tag(a, on) => c.set_tag(&[id(*a)], "tag", *on),
        Do::Place(a, x) => c.place(
            GraphId::MAIN,
            &[Position {
                entity: id(*a),
                x: *x,
                y: x / 3.0,
                pinned: *x > 0.0,
            }],
        ),
        Do::Run(input, _) if seen.len() <= *input => skipped,
        Do::Run(input, links) => {
            let found: Vec<_> = links
                .iter()
                .map(|(a, b)| link(host(*a), host(*b), "knows"))
                .collect();
            run(c, "a", None, id(*input), &found);
            Ok(())
        }
        Do::Page(input, to) => {
            let page = PageRead {
                page: "https://a.example/".to_owned(),
                findings: vec![link(host(*input), host(*to), "knows")],
                quote: Some("As written".to_owned()),
                capture: None,
            };
            c.add_page(&start("p", None, id(*input)), &page).map(drop)
        }
        Do::Withdraw(r) => c.withdraw_run(RunId(*r)),
        Do::AddGraph(a) => c.add_graph("New", &[at(id(*a), 1.0)]).map(drop),
        Do::RenameGraph(g, n) => c.rename_graph(GraphId(*g), &format!("Graph {n}")),
        Do::DeleteGraph(g) => c.delete_graph(GraphId(*g)),
        Do::PlaceIn(g, a, x) => c.place(GraphId(*g), &[at(id(*a), *x)]),
        Do::TakeOut(g, a) => c.take_out(GraphId(*g), &[id(*a)]),
    };
    done.is_ok()
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn undo_and_redo_restore_every_state_exactly(list in prop::collection::vec(actions(), 1..25)) {
        let c = case();
        let mut states = vec![view(&c)];
        for action in &list {
            let done = perform(&c, action);
            let now = view(&c);
            prop_assert!(done || Some(&now) == states.last(), "refused, but something changed: {:?}", action);
            states.push(now);
        }
        // Steps may have no visible effect, so consecutive duplicates are removed.
        states.dedup();
        let mut back = vec![view(&c)];
        while c.undo().unwrap().is_some() {
            back.push(view(&c));
        }
        let steps = back.len();
        back.dedup();
        back.reverse();
        prop_assert!(back == states, "undo took another way back");
        let mut forth = vec![view(&c)];
        while c.redo().unwrap().is_some() {
            forth.push(view(&c));
        }
        prop_assert_eq!(forth.len(), steps);
        forth.dedup();
        prop_assert!(forth == states, "redo took another way forward");
    }

    #[test]
    fn whatever_was_done_the_case_goes_out_and_comes_in(list in prop::collection::vec(actions(), 1..25)) {
        let c = case();
        for action in &list {
            perform(&c, action);
        }
        let all = ExportOptions { notes: true, replies: true, captures: true };
        let text = c.export(all).unwrap().write().unwrap();
        let data = CaseData::read(&text).unwrap();
        let clock = Arc::new(Ticking(AtomicI64::new(1_900_000_000_000)));
        let new = SqliteCase::from_data(clock, &data).unwrap();
        prop_assert_eq!(new.export(all).unwrap().write().unwrap(), text);
        let rows = |c: &dyn Case| {
            let all = c.entities(None, 1000).unwrap().into_iter();
            all.map(|e| (e.value, e.support, e.notes, e.tags, e.shared)).collect::<Vec<_>>()
        };
        prop_assert_eq!(rows(&new), rows(&c));
        let links = |c: &dyn Case| {
            let all = c.links(None, 1000).unwrap().into_iter();
            all.map(|l| (l.relation, l.support)).collect::<Vec<_>>()
        };
        prop_assert_eq!(links(&new), links(&c));
        prop_assert_eq!(new.runs(None, 1000, None).unwrap().len(), data.runs.len());
    }

    #[test]
    fn no_search_text_can_break_the_query(q in any::<String>()) {
        thread_local!(static CASE: SqliteCase = case());
        let answer = CASE.with(|c| c.search(&q, 5).is_ok());
        prop_assert!(answer);
    }
}
