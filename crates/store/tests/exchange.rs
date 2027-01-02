//! Export and import: round trip, hidden data, invalid input.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed test should stop")]

use osint_engine::{
    Case, CaseData, CaseDetails, CaseError, CaseFiles, ChangeKind, Clock, Engine, ExportOptions, PageRead,
    PathScope, Ports, Position, RowFlaw, RunStart, Secret, Separator, Table, connections, date, export_graph,
    export_table, preview_table, structure, timeline,
};
use osint_model::{
    AskedWith, Confidence as C, Entity, EntityId, EntityType as T, Finding, Found, GraphId, Identity,
    KnownDate, Outcome, Period, Property, Share, Within, with_derived,
};
use osint_store::{CaseFolder, SqliteCase};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicI64, Ordering},
};

struct Ticking(AtomicI64);
impl Clock for Ticking {
    fn now(&self) -> i64 {
        self.0.fetch_add(1000, Ordering::Relaxed)
    }
}
fn clock() -> Arc<Ticking> {
    Arc::new(Ticking(AtomicI64::new(1_800_000_000_000)))
}

const ALL: ExportOptions = ExportOptions {
    notes: true,
    replies: true,
    captures: true,
};

fn engine(dir: &std::path::Path) -> Engine {
    Engine::new(Ports {
        cases: Some(Box::new(CaseFolder::with_clock(dir.to_owned(), clock()))),
        ..Ports::default()
    })
}

fn domain(name: &str) -> Entity {
    Entity::new(T::DOMAIN, name).unwrap()
}
fn is(e: Entity) -> Finding {
    Finding::new(Found::Entity(e), C::Confirmed)
}
fn has(e: Entity, name: &str, value: &str) -> Finding {
    Finding::new(Found::Property(e, Property::new(name, value).unwrap()), C::Likely)
}
fn add(c: &dyn Case, e: Entity) -> EntityId {
    c.add(&with_derived(vec![is(e)])).unwrap().entities[0]
}
fn run(c: &dyn Case, input: EntityId, found: &[Finding], reply: &[u8]) -> osint_model::RunId {
    let number = AskedWith {
        number: "reg_a:12".into(),
        by: vec!["Source C".into()],
        by_user: true,
        confidence: C::Likely,
    };
    let start = RunStart {
        asked_with: Some(number),
        source: "a".into(),
        source_name: "Source A".into(),
        revision: 3,
        origin: Some("Logs".into()),
        input,
    };
    let run = c.start_run(&start).unwrap();
    c.save(run, found, Some(reply), 7).unwrap();
    c.finish_run(run, Outcome::Found, None).unwrap();
    run
}

/// A case with one of everything, including deleted and withdrawn items.
fn full(c: &dyn Case) {
    let a = add(c, domain("a.example"));
    let b = add(c, Entity::new(T::USERNAME, "@Some_Name").unwrap());
    let ivan = add(
        c,
        Entity::named(T::PERSON, "Іван Приклад", Identity::Within("user-1")).unwrap(),
    );
    let same = add(
        c,
        Entity::named(
            T::PERSON,
            "Ivan Pryklad",
            Identity::Official {
                register: "x",
                number: "7",
            },
        )
        .unwrap(),
    );
    add(c, Entity::new(T::EMAIL, "Ivan@приклад.укр").unwrap());
    c.add_link(
        b,
        ivan,
        "belongs_to",
        Share::parse("12.5"),
        C::Possible,
        Period {
            from: Some(-5),
            to: Some(9),
            ..Period::default()
        },
    )
    .unwrap();
    c.add_property(
        a,
        &Property::new("used_by_many", "hosting").unwrap(),
        C::Likely,
        Period::default(),
    )
    .unwrap();
    c.add_property(
        a,
        &Property::new("used_by_many", "no").unwrap(),
        C::Likely,
        Period::default(),
    )
    .unwrap();
    c.merge(ivan, same, "one number").unwrap();
    c.add_note(same, "=not a formula\n  as written ").unwrap();
    c.set_tag(&[ivan], "key person", true).unwrap();
    c.dismiss("a-rule", ivan, "they said why", 4).unwrap();
    c.dismiss("a-rule", a, "gone-6", 4).unwrap();
    c.undismiss("a-rule", a).unwrap();
    let namesake = Entity::named(T::PERSON, "Ivan Pryklad", Identity::Within("user-2")).unwrap();
    let namesake = add(c, namesake);
    c.set_apart(namesake, ivan, "gone-7").unwrap();
    c.set_apart(ivan, namesake, "Why not").unwrap();
    c.describe(&CaseDetails {
        purpose: "Why".into(),
        out_of_scope: String::new(),
        review: Some(0),
    })
    .unwrap();
    let score = Finding {
        verdict: true,
        ..has(domain("a.example"), "score", "7/90")
    };
    run(
        c,
        a,
        &[score, is(domain("kept.example"))],
        b"{\"raw\":\"kept-reply\"}",
    );
    run(c, a, &[is(domain("bin.example"))], &[0xff, 0, 1]);
    let empty = c
        .start_run(&RunStart {
            asked_with: None,
            source: "b".into(),
            source_name: "B".into(),
            revision: 1,
            origin: None,
            input: a,
        })
        .unwrap();
    c.finish_run(
        empty,
        Outcome::CouldNotCheck,
        Some(osint_model::Problem::TimedOut),
    )
    .unwrap();
    let read = PageRead {
        page: "https://pages.example/a".into(),
        findings: vec![has(domain("a.example"), "founded", "1999")],
        quote: Some("Founded in 1999".into()),
        capture: None,
    };
    let start = RunStart {
        asked_with: None,
        source: "c".into(),
        source_name: "C".into(),
        revision: 1,
        origin: None,
        input: a,
    };
    c.add_page(&start, &read).unwrap();
    let gone = add(c, domain("gone-1.example"));
    run(c, gone, &[is(domain("from-gone.example"))], b"about gone-2");
    c.delete_entities(&[gone]).unwrap();
    let back = run(c, a, &[has(domain("a.example"), "secret", "gone-3")], b"gone-4");
    c.withdraw_run(back).unwrap();
    let note = c.add_note(a, "gone-5").unwrap();
    c.delete_note(note).unwrap();
    let at = |entity, x| Position {
        entity,
        x,
        y: 0.1 + 0.2,
        pinned: true,
    };
    c.settle(GraphId::MAIN, &[at(a, 1.0), at(gone, 2.0)]).unwrap();
    c.add_graph("Second", &[at(ivan, -1e-300)]).unwrap();
}

/// Visible state without ids.
fn seen(c: &dyn Case) -> Vec<String> {
    let rows = c.entities(None, 1000).unwrap();
    let name = |id: EntityId| c.rows(&[id]).unwrap().pop().map(|r| r.value);
    let mut all: Vec<String> = Vec::new();
    for r in rows {
        let d = c.entity(r.id).unwrap();
        let mut claims: Vec<_> = d
            .claims
            .iter()
            .map(|x| {
                format!(
                    "{:?}",
                    (
                        &x.property,
                        &x.value,
                        x.maker,
                        &x.source,
                        &x.origin,
                        x.confidence,
                        x.period,
                        x.fetched_at,
                        (x.verdict, &x.asked_with),
                        x.has_reply.then(|| c.reply(x.id).unwrap())
                    )
                )
            })
            .collect();
        claims.sort();
        let looks: Vec<_> = d
            .looks
            .iter()
            .map(|l| {
                (
                    &l.source,
                    l.revision,
                    l.started,
                    l.finished,
                    l.outcome,
                    l.problem,
                    &l.asked_with,
                )
            })
            .collect();
        let merges: Vec<_> = d.merges.iter().map(|m| (&m.display, &m.reason)).collect();
        let notes: Vec<_> = d.notes.iter().map(|n| (&n.text, n.at)).collect();
        all.push(format!(
            "{:?}",
            (
                &r.kind, &r.value, &r.display, r.support, r.shared, claims, looks, merges, notes, &d.tags
            )
        ));
    }
    for l in c.links(None, 1000).unwrap() {
        let mut claims: Vec<_> = c
            .link_claims(l.id)
            .unwrap()
            .iter()
            .map(|x| format!("{:?}", (x.maker, x.confidence, x.period, x.fetched_at)))
            .collect();
        claims.sort();
        all.push(format!(
            "{:?}",
            (name(l.from), l.relation, name(l.to), l.support, claims)
        ));
    }
    for g in c.graphs().unwrap() {
        let mut places: Vec<_> = c
            .positions(g.id)
            .unwrap()
            .iter()
            .filter_map(|p| name(p.entity).map(|n| format!("{n} {} {} {}", p.x, p.y, p.pinned)))
            .collect();
        places.sort();
        all.push(format!("{:?}", (g.name, places)));
    }
    all.push(format!("{:?}", c.info().unwrap().details));
    all.sort();
    all
}

#[test]
fn a_case_goes_out_and_comes_in_as_the_same_one() {
    let c = SqliteCase::in_memory(clock()).unwrap();
    full(&c);
    let text = c.export(ALL).unwrap().write().unwrap();
    let new = SqliteCase::from_data(clock(), &CaseData::read(&text).unwrap()).unwrap();
    assert_eq!(seen(&new), seen(&c));
    assert_eq!(new.export(ALL).unwrap().write().unwrap(), text);
    assert_eq!(new.search("приклад", 9).unwrap().len(), 3);
    assert_eq!(new.search("Pryklad", 9).unwrap().len(), 2);
    assert_eq!(new.undo().unwrap(), None, "the steps stay behind");
    let run = new.runs(None, 9, None).unwrap().pop().unwrap().id;
    new.withdraw_run(run).unwrap();
    assert_eq!(new.undo().unwrap(), Some(ChangeKind::WithdrawRun));
    assert_eq!(seen(&new), seen(&c));
}

#[test]
fn nothing_deleted_or_left_out_is_in_the_text() {
    let c = SqliteCase::in_memory(clock()).unwrap();
    full(&c);
    let whole = c.export(ALL).unwrap().write().unwrap();
    for word in ["gone-1", "gone-3", "gone-4", "gone-5", "gone-7"] {
        assert!(!whole.contains(word), "{word}");
    }
    // Raw replies are exported unchanged. The UI warns about that.
    assert!(whole.contains("gone-2") && whole.contains("kept-reply") && whole.contains("as written"));
    let less = c
        .export(ExportOptions {
            notes: false,
            replies: false,
            captures: false,
        })
        .unwrap()
        .write()
        .unwrap();
    for word in ["gone-2", "kept-reply", "as written", "Why", "\"reply\""] {
        assert!(!less.contains(word), "{word}");
    }
    assert!(less.contains("from-gone.example") && less.contains("key person"));
    for table in [Table::Entities, Table::Links, Table::Facts] {
        assert!(
            !export_table(&c, table, Separator::Comma)
                .unwrap()
                .contains("gone-")
        );
    }
}

#[test]
fn what_is_not_sound_is_refused_as_a_whole() {
    let c = SqliteCase::in_memory(clock()).unwrap();
    full(&c);
    let good: Value = serde_json::from_str(&c.export(ALL).unwrap().write().unwrap()).unwrap();
    let entity = |v: &str| json!({"id": 90, "type": "domain", "value": v, "display": v, "claims": []});
    let claim = json!({"maker": "user", "confidence": "likely", "fetched_at": 1});
    let with = |at: &str, v: Value| {
        let mut all = good.clone();
        let (parent, key) = at.rsplit_once('/').unwrap();
        match all.pointer_mut(parent).unwrap() {
            Value::Array(list) => list[key.parse::<usize>().unwrap()] = v,
            object => object[key] = v,
        }
        all
    };
    let and = |list: &str, v: Value| {
        let mut all = good.clone();
        all.pointer_mut(list).unwrap().as_array_mut().unwrap().push(v);
        all
    };
    let mut said = claim.clone();
    let mut claim_with = |key: &str, v: Value| {
        said = claim.clone();
        said[key] = v;
        and("/case/entities/0/claims", said.clone())
    };
    let bad = [
        with("/format", json!("other")),
        with(
            "/case/runs/0/asked_with",
            json!({"number": "12", "confidence": "likely"}),
        ),
        with(
            "/case/runs/0/asked_with",
            json!({"number": "a:\n1", "confidence": "likely"}),
        ),
        with("/version", json!(0)),
        with("/version", json!(-1)),
        with("/case", json!({"entities": []})),
        with("/case/entities/0/id", json!(2)),
        with("/case/entities/0/id", json!(-1)),
        with("/case/entities/0/value", json!("A.example")),
        with("/case/entities/0/type", json!("Domain")),
        with("/case/entities/0/type", json!("ip")),
        with("/case/entities/0/tags", json!([" "])),
        with("/case/entities/0/notes", json!([{"text": " ", "at": 1}])),
        with("/case/entities/0/other", json!(1)),
        and("/case/entities", entity("a.example")),
        and("/case/entities", entity("not a domain")),
        claim_with("run", json!(1)),
        claim_with("maker", json!("source")),
        claim_with("maker", json!("somebody")),
        claim_with("confidence", json!("certain")),
        claim_with("property", json!("alone")),
        claim_with("verdict", json!(true)),
        claim_with("reply", json!(1)),
        claim_with("fetched_at", json!(i64::MAX)),
        claim_with("to", json!(i64::MIN)),
        and(
            "/case/entities/0/claims",
            json!({"maker": "user", "fetched_at": 1, "from": 2, "to": 1, "confidence": "likely"}),
        ),
        and(
            "/case/entities/0/claims",
            json!({"maker": "derived", "fetched_at": 1}),
        ),
        with("/case/links/0/from", json!(99)),
        with("/case/links/0/relation", json!("")),
        with("/case/links/0/claims", json!([])),
        with("/case/links/0/claims/0/value", json!("12,5 %")),
        with("/case/links/0/claims/0/property", json!("other")),
        with("/case/runs/0/input", json!(99)),
        with("/case/runs/0/finished", Value::Null),
        with("/case/runs/0/page", json!("file:///c:/a")),
        with("/case/runs/0/page", json!("HTTPS://Pages.example")),
        with("/case/runs/0/outcome", json!("great")),
        with("/case/merges/0/kept", json!(1)),
        and(
            "/case/merges",
            json!({"kept": 4, "merged": 3, "reason": "", "at": 1}),
        ),
        with("/case/apart/0/other", json!(99)),
        with("/case/apart/0/reason", json!(" not tidy")),
        with("/case/apart/0/at", json!(i64::MAX)),
        with(
            "/case/apart",
            json!([{"one": 1, "other": 1, "reason": "", "at": 1}]),
        ),
        with(
            "/case/apart",
            json!([{"one": 1, "other": 2, "reason": "", "at": 1}, {"one": 2, "other": 1, "reason": "", "at": 2}]),
        ),
        with("/case/graphs/0/name", json!("Main")),
        with("/case/graphs/1/name", json!("")),
        and(
            "/case/graphs/0/positions",
            json!({"entity": 99, "x": 0, "y": 0, "pinned": false}),
        ),
        and(
            "/case/graphs/0/positions",
            json!({"entity": 1, "x": 0, "y": 0, "pinned": false}),
        ),
        with("/case/replies/0/text", Value::Null),
        with("/case/replies/0/id", json!(2)),
        with("/case/replies/1/base64", json!("***")),
        with("/case/details/review", json!(-1)),
        with("/case/report", json!({"hidden": [99]})),
        with("/case/report", json!({"graph": 99})),
        with(
            "/case/report",
            json!({"conclusions": [{"evidence": [{"capture": 99}]}]}),
        ),
        with("/case/report", json!({"other": 1})),
    ];
    let read = |v: &Value| CaseData::read(&v.to_string()).and_then(|d| SqliteCase::from_data(clock(), &d));
    assert!(read(&good).is_ok());
    for b in &bad {
        let changed = b.to_string();
        let e = read(b).expect_err(&changed);
        assert!(matches!(e, CaseError::BadExport), "{e:?}\n{changed}");
    }
    assert!(matches!(
        read(&with("/version", json!(6))),
        Err(CaseError::NewerVersion)
    ));
    for text in ["", "{}", "[]", "null", "a,b", "{\"format\":\"osint-graph-case\"}"] {
        assert!(
            matches!(CaseData::read(text), Err(CaseError::BadExport)),
            "{text}"
        );
    }
}

#[test]
fn a_shown_text_cannot_hide_another_value() {
    let text = json!({"format": "osint-graph-case", "version": 1, "case": {"links": [], "entities": [
        {"id": 1, "type": "domain", "value": "evil.example", "display": "bank.example",
         "claims": [{"maker": "user", "confidence": "likely", "fetched_at": 1}]}]}});
    let c = SqliteCase::from_data(clock(), &CaseData::read(&text.to_string()).unwrap()).unwrap();
    assert_eq!(c.entities(None, 9).unwrap()[0].display, "evil.example");
}

#[tokio::test]
async fn an_imported_case_is_a_new_file() {
    let dir = tempfile::tempdir().unwrap();
    let files = || CaseFolder::with_clock(dir.path().to_owned(), clock());
    let engine = engine(dir.path());
    engine.create_case("One", None).await.unwrap();
    full(&*engine.case().unwrap());
    let before = seen(&*engine.case().unwrap());
    let text = engine.export_case(ALL).unwrap();
    assert!(matches!(
        engine.import_case("One", None, &text).await,
        Err(CaseError::Exists)
    ));
    assert!(matches!(
        engine.import_case("Two", None, "{}").await,
        Err(CaseError::BadExport)
    ));
    let broken = text.replace("\"maker\":\"derived\"", "\"maker\":\"source\"");
    assert!(matches!(
        engine.import_case("Two", None, &broken).await,
        Err(CaseError::BadExport)
    ));
    assert_eq!(
        engine.files().unwrap().list().unwrap().len(),
        1,
        "a refused one leaves no file"
    );
    assert_eq!(engine.case().unwrap().info().unwrap().name, "One");

    let password = Secret::new("four words nobody guesses".to_owned());
    let info = engine.import_case("Two", Some(&password), &text).await.unwrap();
    assert!(info.protected && info.name == "Two");
    assert_eq!(seen(&*engine.case().unwrap()), before);
    engine.close_case().await.unwrap();
    let raw = std::fs::read(dir.path().join("Two.osint-case")).unwrap();
    assert!(!raw.windows(9).any(|w| w == b"a.example"));
    let again = files().open("Two", Some(&password)).unwrap();
    assert_eq!(seen(&*again), before);
    assert!(files().backups("Two").unwrap().is_empty());
}

#[tokio::test]
async fn a_table_comes_in_as_one_step() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    engine.create_case("One", None).await.unwrap();
    let c = engine.case().unwrap();
    add(&*c, domain("a.example"));
    let before = seen(&*c);
    let text = "type,value,relation,to_type,to,tags,note,Country\n\
        company,ACME,owns,website,A.example,\"x; y\",Seen,UA\n\
        company,acme,owns,domain,b.example,,Seen,\n\
        planet,Mars,,,,,,\n\
        email,Ivan@c.example,,,,,,\n";
    let mut plan = preview_table(None, text, None, None).unwrap().plan;
    plan.tag = Some("From a list".into());
    let saved = engine.import_table(text, plan.clone()).unwrap();
    assert_eq!(saved.bad, 1);
    let rows = c.entities(None, 99).unwrap();
    let company: Vec<_> = rows.iter().filter(|r| r.kind == T::COMPANY).collect();
    assert_eq!(company.len(), 1, "one name in one table is one company");
    let d = c.entity(company[0].id).unwrap();
    assert_eq!((d.links.len(), d.notes.len(), d.tags.len()), (2, 1, 3));
    assert!(d.claims.iter().all(|x| x.confidence == C::Possible));
    assert_eq!(
        c.search("list", 9).unwrap().len(),
        5,
        "with the host of the address"
    );
    assert_eq!(
        rows[0].support.confidence,
        C::Confirmed,
        "what was known stays as sure as it was"
    );

    let after = seen(&*c);
    assert_eq!(c.undo().unwrap(), Some(ChangeKind::Add));
    assert_eq!(seen(&*c), before);
    c.redo().unwrap();
    assert_eq!(seen(&*c), after);
    // Another register: only the user can tell if it is the same company.
    engine.import_table(text, plan).unwrap();
    assert_eq!(
        c.entities(None, 99)
            .unwrap()
            .iter()
            .filter(|r| r.kind == T::COMPANY)
            .count(),
        2
    );
}

/// Fails when the format changes. Regenerate the sample case then.
#[tokio::test]
async fn the_sample_cases_come_in() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let ui = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/ui/src/sample");
    let mut sizes = Vec::new();
    for lang in ["en", "uk"] {
        let text = std::fs::read_to_string(ui.join(format!("{lang}.json"))).unwrap();
        let info = engine.import_case(lang, None, &text).await.unwrap();
        assert!(info.entities > 15 && info.links > 15, "{info:?}");
        sizes.push((info.entities, info.links));
        // How are these two connected, and since when?
        let case = engine.case().unwrap();
        let id = |name: &str| {
            case.search(name, 50)
                .unwrap()
                .into_iter()
                .find(|e| e.value == name)
                .unwrap()
                .id
        };
        let ends = (id("harbour-login.example"), id("parcel-desk.example"));
        let scope = PathScope {
            through_shared: false,
            least: C::Possible,
        };
        let found = connections(&*case, ends.0, ends.1, scope).unwrap();
        let over: Vec<_> = found
            .ways
            .iter()
            .map(|w| (w.steps[0].to, w.weakest, w.dated, w.since))
            .collect();
        // Same contact, and the same address since the newer of the two names.
        let day = 1_794_528_000_000;
        let (contact, address) = (id("desk@parcel-desk.example"), id("203.0.113.24"));
        assert_eq!(
            over,
            [
                (contact, C::Confirmed, 0, None),
                (address, C::Likely, 2, Some(KnownDate::exact(day)))
            ]
        );
        // The real shop is only connected through the CDN, which doesn't count.
        let shop = id("harbour-goods.example");
        assert!(connections(&*case, ends.0, shop, scope).unwrap().ways.is_empty());
        // Neither the CDN nor an imprecise town is a key entity.
        let whole = structure(&*case, false).unwrap();
        assert_eq!(
            (whole.group_count, whole.left_out, whole.keys[0].entity),
            (2, 2, ends.0)
        );
    }
    assert_eq!(sizes[0], sizes[1]);
}

#[test]
fn dates_of_a_connection_come_from_all_its_statements() {
    let c = SqliteCase::in_memory(clock()).unwrap();
    let mut ids = Vec::new();
    for name in ["a.example", "b.example", "c.example"] {
        let name = Entity::new(T::DOMAIN, name).unwrap();
        ids.push(
            c.add(&[Finding::new(Found::Entity(name), C::Confirmed)])
                .unwrap()
                .entities[0],
        );
    }
    let period = |from, to| Period {
        from,
        to,
        ..Period::default()
    };
    let say = |a: usize, b: usize, p| c.add_link(ids[a], ids[b], "x", None, C::Likely, p).unwrap();
    let scope = PathScope {
        through_shared: false,
        least: C::Possible,
    };
    let way = || connections(&c, ids[0], ids[2], scope).unwrap().ways.remove(0);
    say(0, 1, period(Some(10), Some(20)));
    say(1, 2, period(Some(30), None));
    assert_eq!((way().dated, way().since, way().apart), (2, None, true));
    // An undated link leaves the overlap open.
    let open = c
        .add_link(ids[1], ids[0], "y", None, C::Likely, Period::default())
        .unwrap();
    assert_eq!((way().dated, way().since, way().apart), (2, None, false));
    c.delete_link(open).unwrap();
    // A second period of the same link closes the gap.
    c.add_link(ids[0], ids[1], "x", None, C::Likely, period(Some(40), None))
        .unwrap();
    assert_eq!((way().since, way().apart), (Some(KnownDate::exact(40)), false));
    assert_eq!(way().steps[0].periods.len(), 2);
    let refused = |to| connections(&c, ids[0], to, scope).unwrap_err();
    assert!(matches!(refused(ids[0]), CaseError::NotAllowed));
    assert!(matches!(refused(EntityId(99)), CaseError::NotFound));
}

#[test]
fn our_own_tables_can_be_read_back() {
    let c = SqliteCase::in_memory(clock()).unwrap();
    full(&c);
    for separator in [Separator::Comma, Separator::Semicolon, Separator::Tab] {
        for (table, links) in [(Table::Entities, 1), (Table::Links, 2)] {
            let text = export_table(&c, table, separator).unwrap();
            assert!(text.starts_with('\u{feff}'));
            let p = preview_table(Some(&c), &text, None, None).unwrap();
            assert_eq!(
                (p.plan.separator, p.plan.header, p.bad),
                (separator, true, 0),
                "{text}\n{p:?}"
            );
            assert_eq!(p.links, links, "{p:?}");
            if table == Table::Entities {
                assert_eq!(p.total, c.info().unwrap().entities);
                assert!(text.contains("'=not a formula"));
            } else {
                assert!(text.contains("\"12.5\""), "{text}");
            }
        }
    }
    let facts = export_table(&c, Table::Facts, Separator::Comma).unwrap();
    assert!(
        facts.contains(r#""score","7/90","likely","Source A","Logs","1970-01-01T00:00:00Z","","","yes""#),
        "{facts}"
    );
}

#[tokio::test]
async fn a_month_or_year_stays_what_it_is() {
    let c = SqliteCase::in_memory(clock()).unwrap();
    let [a, b] = ["a.example", "b.example"].map(|n| add(&c, domain(n)));
    let period = |from, to| Period::new(date::read(from).ok(), date::read(to).ok());
    let first = period("2019-03", "2021");
    c.add_link(a, b, "x", None, C::Likely, first).unwrap();
    // Starts at the same moment, but says something else.
    let exact = period("2019-03-01", "");
    c.add_link(a, b, "x", None, C::Likely, exact).unwrap();
    let born = Property::new("born", "1971-03").unwrap();
    c.add_property(a, &born, C::Likely, Period::default()).unwrap();
    let made_up = Period {
        from: first.from.map(|m| m + 1),
        ..first
    };
    let refused = c.add_link(a, b, "y", None, C::Likely, made_up);
    assert!(matches!(refused, Err(CaseError::NotAllowed)));

    let of_links = |c: &dyn Case| -> Vec<Period> {
        let dated = timeline(c, None, 100).unwrap().items;
        let mut all: Vec<_> = dated
            .iter()
            .filter(|d| d.link.is_some())
            .map(|d| d.period)
            .collect();
        all.sort_unstable();
        all
    };
    let mut both = vec![first, exact];
    both.sort_unstable();
    assert_eq!(of_links(&c), both);
    c.undo().unwrap();
    c.undo().unwrap();
    assert_eq!(of_links(&c), [first]);
    c.redo().unwrap();
    c.redo().unwrap();
    assert_eq!(of_links(&c), both);

    let text = c.export(ALL).unwrap().write().unwrap();
    let data = CaseData::read(&text).unwrap();
    let again = SqliteCase::from_data(clock(), &data).unwrap();
    assert_eq!(of_links(&again), both);
    let mut bad = data;
    bad.links[0].claims[0].from_within = Some(Within::Year);
    assert!(SqliteCase::from_data(clock(), &bad).is_err());

    let folder = tempfile::tempdir().unwrap();
    let app = engine(folder.path());
    app.create_case("New", None).await.unwrap();
    let links = export_table(&c, Table::Links, Separator::Comma).unwrap();
    assert!(links.contains(r#""2019-03","2021""#), "{links}");
    let facts = export_table(&c, Table::Facts, Separator::Comma).unwrap();
    let p = preview_table(None, &facts, None, None).unwrap();
    assert_eq!((p.bad, p.total), (0, 1), "{p:?}");
    for table in [&links, &facts] {
        let plan = preview_table(None, table, None, None).unwrap().plan;
        app.import_table(table, plan).unwrap();
    }
    let new = app.case().unwrap();
    assert_eq!(of_links(&*new), both);
    let said = new.stated(&["born"]).unwrap();
    assert_eq!(said.iter().map(|s| &*s.value).collect::<Vec<_>>(), ["1971-03"]);

    let wrong =
        "value,to,true_from,true_to\na.example,b.example,03/04/2019,\na.example,c.example,2020,2019\n";
    let p = preview_table(None, wrong, None, None).unwrap();
    assert_eq!(
        p.bad_rows.iter().map(|r| r.flaw).collect::<Vec<_>>(),
        [RowFlaw::BadDate; 2]
    );
}

#[test]
fn the_timeline_has_what_can_be_seen_and_nothing_else() {
    let c = SqliteCase::in_memory(clock()).unwrap();
    let [a, b, other, gone] =
        ["a.example", "b.example", "c.example", "d.example"].map(|n| add(&c, domain(n)));
    let day = 86_400_000;
    let on = |n: i64| Period {
        from: Some(n * day),
        to: None,
        ..Period::default()
    };
    let say = |e, name: &str, value: &str, p| {
        c.add_property(e, &Property::new(name, value).unwrap(), C::Likely, p)
            .unwrap();
    };
    say(a, "registered", "1970-01-03", Period::default());
    say(a, "expires", "1970-01-09", Period::default());
    say(a, "open_port", "2015", Period::default());
    say(a, "txt", "2015-99-99 is no date", Period::default());
    // An explicit period wins over the value.
    say(other, "registered", "1970-01-03", on(5));
    say(gone, "registered", "1970-01-03", Period::default());
    let to_gone = c.add_link(a, gone, "x", None, C::Likely, on(1)).unwrap();
    let link = c.add_link(a, b, "x", None, C::Likely, on(6)).unwrap();
    let between = c.add_link(b, other, "x", None, C::Likely, on(7)).unwrap();
    let start = run(
        &c,
        a,
        &[has(domain("a.example"), "last_seen", "1970-01-08")],
        b"{}",
    );

    let all = || timeline(&c, None, 1000).unwrap().items;
    assert_eq!(all().len(), 8);
    assert!(all().iter().any(|d| d.link == Some(to_gone)));
    c.delete_entities(&[gone]).unwrap();
    c.withdraw_run(start).unwrap();
    // Now one entity: inner links disappear, and its dates move to the visible one.
    c.merge(b, other, "same").unwrap();
    let seen: Vec<_> = all()
        .iter()
        .map(|d| {
            (
                d.entity,
                d.link,
                d.period.from.map(|m| m / day),
                d.period.to.map(|m| m / day),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            (Some(a), None, Some(2), None),
            (Some(a), None, None, Some(8)),
            (Some(b), None, Some(5), None),
            (None, Some(link), Some(6), None),
        ]
    );
    assert!(all().iter().all(|d| d.link != Some(between)));

    // The page size must not matter, even for pages without any dates.
    for size in 1..6 {
        let (mut items, mut after) = (Vec::new(), None);
        loop {
            let page = timeline(&c, after, size).unwrap();
            items.extend(page.items);
            after = page.next;
            if after.is_none() {
                break;
            }
        }
        assert_eq!(items, all(), "in pages of {size}");
    }
}

/// What a GraphML reader sees: nodes and edges with their attributes by key name.
type Item = std::collections::BTreeMap<String, String>;
fn graphml(text: &str) -> (Vec<Item>, Vec<Item>) {
    use quick_xml::{Reader, XmlVersion, events::Event};
    let mut reader = Reader::from_str(text);
    let (mut names, mut nodes, mut links) = (Item::new(), Vec::new(), Vec::new());
    let (mut now, mut key) = (Item::new(), None::<String>);
    loop {
        let event = reader.read_event().unwrap();
        match &event {
            Event::Start(e) | Event::Empty(e) => {
                let of: Item = e
                    .attributes()
                    .map(|a| a.unwrap())
                    .map(|a| {
                        let value = a.normalized_value(XmlVersion::Implicit1_0).unwrap();
                        (a.key.as_ref().to_owned(), value.into_owned())
                    })
                    .collect();
                match e.name().as_ref() {
                    "key" => {
                        let twice = names.insert(of["id"].clone(), of["attr.name"].clone());
                        assert_eq!(twice, None, "every id is there once");
                    }
                    "node" | "edge" => now = of,
                    "data" => key = Some(names[&of["key"]].clone()),
                    _ => {}
                }
            }
            Event::Text(t) if key.is_some() => {
                *now.entry(key.clone().unwrap()).or_default() += t.as_ref();
            }
            Event::GeneralRef(r) if key.is_some() => {
                let c = match r.as_ref() {
                    "amp" => '&',
                    "lt" => '<',
                    "gt" => '>',
                    "quot" => '"',
                    other => panic!("&{other};"),
                };
                now.entry(key.clone().unwrap()).or_default().push(c);
            }
            Event::End(e) => match e.name().as_ref() {
                "data" => key = None,
                "node" => nodes.push(std::mem::take(&mut now)),
                "edge" => links.push(std::mem::take(&mut now)),
                _ => {}
            },
            Event::Eof => return (nodes, links),
            _ => {}
        }
    }
}

#[test]
fn a_graph_goes_out_as_graphml() {
    let dir = tempfile::tempdir().unwrap();
    let c = CaseFolder::with_clock(dir.path().to_owned(), clock())
        .create("Graph", None)
        .unwrap();
    let odd = "A & B <script> \"Ґанок\" ]]>";
    let a = add(&*c, domain("a.example"));
    let b = add(&*c, domain("b.example"));
    let person = add(
        &*c,
        Entity::named(T::PERSON, odd, Identity::Within("user-1")).unwrap(),
    );
    let twin = add(&*c, domain("twin.example"));
    run(&*c, a, &[is(domain("a.example"))], b"secret reply");
    c.add_link(a, b, "redirects_to", None, C::Possible, Period::default())
        .unwrap();
    c.add_link(person, a, "owns", None, C::Likely, Period::default())
        .unwrap();
    c.set_tag(&[a, twin], "main", true).unwrap();
    c.set_tag(&[twin], "old", true).unwrap();
    c.add_note(a, "private note").unwrap();
    c.merge(a, twin, "").unwrap();
    let at = |entity, x, y| Position {
        entity,
        x,
        y,
        pinned: false,
    };
    c.place(GraphId::MAIN, &[at(a, 10.0, -20.25)]).unwrap();
    let small = c.add_graph("Small", &[at(a, 1.0, 2.0), at(b, 3.0, 4.0)]).unwrap();

    let text = export_graph(&*c, GraphId::MAIN).unwrap();
    assert!(!text.contains("private note") && !text.contains("secret reply"));
    let (nodes, links) = graphml(&text);
    assert_eq!(
        (nodes.len(), links.len()),
        (3, 2),
        "the merged one is a part of the other"
    );
    let node = |label: &str| nodes.iter().find(|n| n["label"] == label).unwrap();
    let main = node("a.example");
    assert_eq!((&*main["type"], &*main["tags"]), ("domain", "main; old"));
    assert_eq!(
        (&*main["sources"], &*main["confidence"]),
        ("Source A; user", "confirmed")
    );
    assert_eq!((&*main["x"], &*main["y"]), ("10.0", "20.2"), "y grows upwards");
    assert!(!node("b.example").contains_key("x"), "nobody placed it");
    assert_eq!(node(odd)["value"], odd);
    assert!(
        !node(odd).contains_key("official"),
        "a number that only we know is no official one"
    );
    let owns = links.iter().find(|l| l["relation"] == "owns").unwrap();
    assert_eq!(
        (&owns["source"], &owns["target"]),
        (&node(odd)["id"], &main["id"])
    );
    assert_eq!((&*owns["confidence"], &*owns["sources"]), ("likely", "user"));

    let (nodes, links) = graphml(&export_graph(&*c, small).unwrap());
    assert_eq!((nodes.len(), links.len()), (2, 1), "only what is in that graph");
    assert!(matches!(export_graph(&*c, GraphId(99)), Err(CaseError::NotFound)));
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(48))]
    #[test]
    fn any_text_goes_through_graphml(name in "[\\PC\u{1}\u{8}\u{fffe}\u{ffff}<>&\"' ]{1,40}") {
        let person = Entity::named(T::PERSON, &format!("x{name}y"), Identity::Within("user-1")).unwrap();
        let c = SqliteCase::in_memory(clock()).unwrap();
        add(&c, person);
        let shown = c.entities(None, 9).unwrap()[0].display.clone();
        let wanted: String = shown.chars().filter(|c| !c.is_control() && !matches!(c, '\u{fffe}' | '\u{ffff}')).collect();
        let (nodes, _) = graphml(&export_graph(&c, GraphId::MAIN).unwrap());
        proptest::prop_assert_eq!(nodes[0].get("label"), Some(&wanted));
    }
}

#[test]
fn what_leaves_the_case_says_it_about_the_right_one_after_a_deletion() {
    let c = SqliteCase::in_memory(clock()).unwrap();
    let add = |name: &str| {
        let is = Finding::new(Found::Entity(Entity::new(T::DOMAIN, name).unwrap()), C::Confirmed);
        c.add(&[is]).unwrap().entities[0]
    };
    let (gone, one, two) = (add("gone.example"), add("one.example"), add("two.example"));
    let first = c
        .add_link(gone, one, "knows", None, C::Confirmed, Period::default())
        .unwrap();
    c.add_link(one, two, "knows", None, C::Confirmed, Period::default())
        .unwrap();
    c.set_tag(&[one], "first", true).unwrap();
    c.set_tag(&[two], "second", true).unwrap();
    c.delete_link(first).unwrap();
    c.delete_entities(&[gone]).unwrap();
    let table = export_table(&c, Table::Entities, Separator::Comma).unwrap();
    let line = |name: &str| table.lines().find(|l| l.contains(name)).unwrap().to_owned();
    assert!(line("one.example").contains("\"first\""), "{table}");
    assert!(line("two.example").contains("\"second\""), "{table}");
    let links = export_table(&c, Table::Links, Separator::Comma).unwrap();
    assert!(links.contains("\"user\""), "{links}");
    let graph = export_graph(&c, GraphId::MAIN).unwrap();
    let node = |name: &str| graph.lines().find(|l| l.contains(name)).unwrap().to_owned();
    assert!(node("one.example").contains("first"), "{graph}");
    assert!(node("two.example").contains("second"), "{graph}");
}
