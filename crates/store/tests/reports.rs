//! Reports: citations and redaction.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed test should stop")]

use base64::{Engine as _, prelude::BASE64_STANDARD};
use osint_engine::{
    Case, CaseData, CaseDetails, CaseError, CaseFiles, Cited, Conclusion, Exhibit, ExportOptions, HiddenFact,
    NewCapture, Odds, OwnText, Position, Report, ReportBuilt, RunStart, Standing, SystemClock, build_report,
    citable,
};
use osint_model::{
    AskedWith, CaptureId, CaptureWay, Confidence as C, Entity, EntityId, EntityType as T, Finding, Found,
    GraphId, Identity, Language, LinkId, Outcome, Period, Problem, Property, RunId,
};
use osint_store::{CaseFolder, SqliteCase};
use std::sync::Arc;

fn empty() -> SqliteCase {
    SqliteCase::in_memory(Arc::new(SystemClock)).unwrap()
}
fn add(c: &dyn Case, entity: Entity) -> EntityId {
    c.add(&[Finding::new(Found::Entity(entity), C::Confirmed)])
        .unwrap()
        .entities[0]
}
fn plain(kind: T, value: &str) -> Entity {
    Entity::new(kind, value).unwrap()
}
fn person(name: &str) -> Entity {
    Entity::named(T::PERSON, name, Identity::Within("test")).unwrap()
}
fn says(c: &dyn Case, id: EntityId, name: &str, value: &str) {
    c.add_property(
        id,
        &Property::new(name, value).unwrap(),
        C::Likely,
        Period::default(),
    )
    .unwrap();
}
fn link(c: &dyn Case, from: EntityId, to: EntityId, relation: &str) -> LinkId {
    c.add_link(from, to, relation, None, C::Likely, Period::default())
        .unwrap()
}
fn look(c: &dyn Case, input: EntityId, name: &str, outcome: Outcome, problem: Option<Problem>) -> RunId {
    let run = c
        .start_run(&RunStart {
            asked_with: None,
            source: name.to_lowercase(),
            source_name: name.to_owned(),
            revision: 1,
            origin: None,
            input,
        })
        .unwrap();
    c.finish_run(run, outcome, problem).unwrap();
    run
}
fn keep(c: &dyn Case, about: EntityId, page: &str, title: &str) -> CaptureId {
    let mut picture = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x04\0\0\0\x03".to_vec();
    picture.push(7);
    let new = NewCapture {
        page: page.to_owned(),
        title: title.to_owned(),
        picture: Some(BASE64_STANDARD.encode(picture)),
        text: Some("text of the page".to_owned()),
    };
    c.add_capture(about, &new.check(CaptureWay::Hand).unwrap())
        .unwrap()
}
fn concludes(text: &str, evidence: &[Cited]) -> Conclusion {
    Conclusion {
        text: text.to_owned(),
        evidence: evidence.to_vec(),
        ..Conclusion::default()
    }
}
fn build(c: &dyn Case, report: Report) -> ReportBuilt {
    build_report(c, report, 5).unwrap()
}
/// Input of the renderer.
fn seen(built: &ReportBuilt) -> String {
    serde_json::to_string(&built.view).unwrap()
}

#[test]
fn a_conclusion_says_what_it_rests_on() {
    let c = empty();
    let site = add(&c, plain(T::DOMAIN, "site.example"));
    let nothing = look(&c, site, "Register", Outcome::NothingFound, None);
    let failed = look(
        &c,
        site,
        "Broken",
        Outcome::CouldNotCheck,
        Some(Problem::Unavailable),
    );
    let page = keep(&c, site, "https://pages.example/a", "A page");
    let built = build(
        &c,
        Report {
            title: "  One \n two ".to_owned(),
            conclusions: vec![
                concludes("Typed", &[Cited::Entity(site)]),
                concludes("Looked up", &[Cited::Entity(site), Cited::Run(nothing)]),
                concludes("Failed", &[Cited::Run(failed)]),
                concludes("Kept", &[Cited::Capture(page), Cited::Capture(CaptureId(99))]),
                concludes("Nothing", &[]),
                concludes("", &[]),
            ],
            ..Report::default()
        },
    );
    let view = &built.view;
    assert_eq!((view.title.as_str(), view.at), ("One two", 5));
    let of = |i: usize| (view.conclusions[i].standing, view.conclusions[i].evidence.clone());
    assert_eq!(of(0), (Standing::OnlyWords, vec![1]));
    assert_eq!(
        of(1),
        (Standing::Evidence, vec![1, 2]),
        "nothing found is a finding"
    );
    assert_eq!(
        of(2),
        (Standing::OnlyWords, vec![3]),
        "a failed lookup proves nothing"
    );
    assert_eq!(of(3), (Standing::Evidence, vec![4]));
    assert_eq!(view.conclusions[3].gone, 1);
    assert_eq!(of(4), (Standing::Nothing, vec![]));
    assert_eq!(view.conclusions.len(), 5);
    assert_eq!(view.evidence.len(), 4, "each piece of evidence is there once");
    let outcomes: Vec<_> = view.checked.iter().map(|r| (r.outcome, r.problem)).collect();
    assert_eq!(
        outcomes,
        [
            (Some(Outcome::NothingFound), None),
            (Some(Outcome::CouldNotCheck), Some(Problem::Unavailable))
        ]
    );
    let Exhibit::Capture { capture, .. } = &view.evidence[3].exhibit else {
        panic!()
    };
    assert!(capture.unchanged && capture.hash.len() == 64);
    assert!(
        capture.picture.is_none(),
        "a picture is only there if the user wants it"
    );
}

/// A person's name in every possible place.
fn with_somebody() -> (SqliteCase, EntityId, Report) {
    let c = empty();
    let who = add(&c, person("Тарас Вигаданенко"));
    let twin = add(&c, person("Jane Roebuck"));
    c.merge(who, twin, "the same").unwrap();
    let site = add(&c, plain(T::DOMAIN, "site.example"));
    let mail = add(&c, plain(T::EMAIL, "jane.roebuck@mail.example"));
    for (name, value) in [
        ("born", "1981-02-03"),
        ("occupation", "lamplighter"),
        ("phone_number", "+380441234567"),
        ("other_name", "Cornelius Quill"),
    ] {
        says(&c, who, name, value);
    }
    says(&c, site, "registrar", "Registrar of Jane Roebuck");
    says(&c, site, "contact", "+380 44 123-45-67");
    let owns = link(&c, who, site, "owned by Jane Roebuck");
    let run = look(&c, who, "Register of Roebuck", Outcome::Found, None);
    let page = keep(
        &c,
        site,
        "https://pages.example/Jane%20Roebuck",
        "JANE ROEBUCK, born 1981-02-03",
    );
    let about_who = keep(&c, who, "https://pages.example/b", "About");
    c.describe(&CaseDetails {
        purpose: "Who is Тарас Вигаданенко?".to_owned(),
        ..CaseDetails::default()
    })
    .unwrap();
    let at = |entity, x| Position {
        entity,
        x,
        y: 1.0,
        pinned: false,
    };
    c.place(GraphId::MAIN, &[at(who, 1.0), at(site, 2.0), at(mail, 3.0)])
        .unwrap();
    let report = Report {
        language: Language::Uk,
        title: "Про Тараса Вигаданенка".to_owned(),
        author: "Cornelius Quill".to_owned(),
        summary: "Roebuck, Jane has it. Call (044) 123 45 67.".to_owned(),
        open: "Nothing".to_owned(),
        purpose: true,
        conclusions: vec![Conclusion {
            odds: Some(Odds::Likely),
            why: "jane-roebuck says so".to_owned(),
            ..concludes(
                "Сайт належить Тарасові Вигаданенку",
                &[
                    Cited::Entity(who),
                    Cited::Entity(site),
                    Cited::Entity(mail),
                    Cited::Link(owns),
                    Cited::Run(run),
                    Cited::Capture(page),
                    Cited::Capture(about_who),
                ],
            )
        }],
        graph: Some(GraphId::MAIN),
        map: true,
        pictures: vec![page, about_who],
        ..Report::default()
    };
    (c, who, report)
}

const SECRETS: [&str; 10] = [
    "вигад",
    "тарас",
    "jane",
    "1981-02-03",
    "lamplighter",
    "4567",
    "45-67",
    "45 67",
    "quill",
    "%20roebuck",
];

#[test]
fn whoever_is_left_out_is_nowhere_in_it() {
    let (c, who, report) = with_somebody();
    let open = seen(&build(&c, report.clone())).to_lowercase();
    for secret in SECRETS {
        assert!(open.contains(secret), "{secret} has to be there first");
    }

    let built = build(
        &c,
        Report {
            hidden: vec![who],
            ..report
        },
    );
    let text = seen(&built).to_lowercase();
    for secret in SECRETS {
        assert!(!text.contains(secret), "{secret} is still in {text}");
    }
    assert!(!text.contains("roebuck"), "{text}");
    // Redacted, but recognisable as the same person throughout.
    let Exhibit::Entity { name } = &built.view.evidence[0].exhibit else {
        panic!()
    };
    assert_eq!((name.text.as_deref(), name.number), (None, Some(1)));
    let about = &built.view.evidence[0];
    assert!(about.said.iter().all(|c| c.value.is_none()) && about.left_out >= 4);
    assert_eq!(built.view.graph.as_ref().unwrap().entities[0].name, *name);
    assert!(built.view.left_out == 1 && text.contains('■'));
    let Exhibit::Capture { capture, .. } = &built.view.evidence[6].exhibit else {
        panic!()
    };
    assert!(capture.picture.is_none(), "a page about somebody can show them");
    // The author is told where their text was redacted and what may still identify someone.
    assert_eq!(
        built.struck,
        [
            OwnText::Title,
            OwnText::Author,
            OwnText::Summary,
            OwnText::Conclusion(1),
            OwnText::Purpose
        ]
    );
    let mail = built.items.iter().find(|i| i.kind == T::EMAIL).unwrap();
    assert!(mail.near && mail.personal && !mail.hidden);
}

#[test]
fn whoever_was_merged_into_somebody_is_left_out_with_them() {
    let (c, who, report) = with_somebody();
    let twin = c.entity(who).unwrap().merges[0].merged;
    let text = seen(&build(
        &c,
        Report {
            hidden: vec![twin],
            ..report
        },
    ))
    .to_lowercase();
    for secret in SECRETS {
        assert!(!text.contains(secret), "{secret}");
    }
}

#[test]
fn a_single_detail_can_be_left_out() {
    let (c, who, report) = with_somebody();
    let fact = HiddenFact {
        entity: who,
        property: "born".to_owned(),
    };
    let built = build(
        &c,
        Report {
            hidden_facts: vec![fact],
            ..report
        },
    );
    let text = seen(&built);
    assert!(
        !text.contains("1981-02-03"),
        "also not in the title of a page: {text}"
    );
    assert!(text.contains("lamplighter") && text.contains("Вигаданенко"));
    assert_eq!((built.view.evidence[0].left_out, built.view.left_out), (1, 1));
    let item = built
        .items
        .iter()
        .find(|i| i.property.as_deref() == Some("born"))
        .unwrap();
    assert!(item.hidden && item.personal && item.values == ["1981-02-03"]);
}

#[test]
fn a_hidden_number_is_not_told_by_the_lookup_that_used_it() {
    let c = empty();
    let firm = Entity::named(T::COMPANY, "Harbour Goods", Identity::Within("test")).unwrap();
    let firm = add(&c, firm);
    says(&c, firm, "reg_a", "5299001234");
    let start = RunStart {
        asked_with: Some(AskedWith {
            number: "reg_a:5299001234".to_owned(),
            by: vec!["Other register".to_owned()],
            by_user: false,
            confidence: C::Likely,
        }),
        source: "r".to_owned(),
        source_name: "Register".to_owned(),
        revision: 1,
        origin: None,
        input: firm,
    };
    let run = c.start_run(&start).unwrap();
    c.finish_run(run, Outcome::NothingFound, None).unwrap();
    let report = Report {
        conclusions: vec![concludes("Nothing there", &[Cited::Run(run)])],
        ..Report::default()
    };
    assert!(seen(&build(&c, report.clone())).contains("5299001234"));
    let whole = Report {
        hidden: vec![firm],
        ..report.clone()
    };
    assert!(!seen(&build(&c, whole)).contains("5299001234"));
    let hidden = HiddenFact {
        entity: firm,
        property: "reg_a".to_owned(),
    };
    let report = Report {
        hidden_facts: vec![hidden],
        ..report
    };
    let text = seen(&build(&c, report));
    assert!(
        !text.contains("5299001234") && text.contains("Other register"),
        "{text}"
    );
}

#[test]
fn a_place_that_would_tell_who_it_is_is_not_on_the_map() {
    let c = empty();
    let who = add(&c, person("Jane Roebuck"));
    let town = add(&c, plain(T::LOCATION, "49.84, 24.03"));
    let lives = link(&c, who, town, "located_in");
    let report = Report {
        conclusions: vec![concludes("There", &[Cited::Link(lives)])],
        map: true,
        ..Report::default()
    };
    let places = |hidden: Vec<EntityId>| {
        let built = build(
            &c,
            Report {
                hidden,
                ..report.clone()
            },
        );
        built.view.map.unwrap().len()
    };
    assert_eq!(places(vec![]), 2);
    assert_eq!(places(vec![who]), 1, "only the town itself");
    assert_eq!(places(vec![town]), 0);
}

#[test]
fn a_report_stays_in_the_case_and_moves_with_it() {
    let folder = tempfile::tempdir().unwrap();
    let cases = CaseFolder::new(folder.path().to_path_buf());
    let c = cases.create("One", None).unwrap();
    assert_eq!(c.report().unwrap(), Report::default());
    // Ids differ, as the deleted entity is not exported.
    let gone = add(&*c, plain(T::DOMAIN, "gone.example"));
    let site = add(&*c, plain(T::DOMAIN, "site.example"));
    let other = add(&*c, plain(T::DOMAIN, "other.example"));
    let owns = link(&*c, site, other, "knows");
    let old = look(&*c, gone, "First", Outcome::Found, None);
    let run = look(&*c, site, "Second", Outcome::NothingFound, None);
    let lost = keep(&*c, gone, "https://pages.example/gone", "Gone");
    let page = keep(&*c, site, "https://pages.example/a", "A page");
    c.delete_entities(&[gone]).unwrap();
    let evidence = [
        Cited::Entity(gone),
        Cited::Entity(site),
        Cited::Link(owns),
        Cited::Run(old),
        Cited::Run(run),
        Cited::Capture(lost),
        Cited::Capture(page),
    ];
    let report = Report {
        title: "Title".to_owned(),
        conclusions: vec![concludes("So it is", &evidence)],
        graph: Some(GraphId::MAIN),
        pictures: vec![lost, page],
        hidden: vec![gone, other],
        ..Report::default()
    };
    c.save_report(report.clone()).unwrap();
    assert_eq!(c.report().unwrap(), report);
    assert_eq!(
        citable(&*c).unwrap().captures.len(),
        1,
        "what was deleted is not offered"
    );

    let options = ExportOptions {
        notes: true,
        replies: true,
        captures: true,
    };
    let data = CaseData::read(&c.export(options).unwrap().write().unwrap()).unwrap();
    let copy = cases.import("Two", None, &data).unwrap();
    let moved = copy.report().unwrap();
    assert_eq!(moved.hidden.len(), 1);
    let (before, after) = (build(&*c, report), build(&*copy, moved));
    let names = |b: &ReportBuilt| {
        let all = b.view.evidence.iter();
        all.map(|e| serde_json::to_string(&e.exhibit).unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&before), names(&after));
    assert_eq!(
        (before.view.conclusions[0].gone, after.view.conclusions[0].gone),
        (3, 0)
    );

    // Excluded together with the notes.
    let bare = c
        .export(ExportOptions {
            notes: false,
            ..options
        })
        .unwrap();
    assert!(bare.report.is_none());
    // Dangling references in an untrusted file are dropped.
    let mut wrong = data;
    wrong.report.as_mut().unwrap().hidden.push(EntityId(77));
    assert!(matches!(
        cases.import("Three", None, &wrong),
        Err(CaseError::BadExport)
    ));
}

#[test]
fn a_report_has_limits() {
    let c = empty();
    let long = Report {
        summary: "x".repeat(1 << 17),
        ..Report::default()
    };
    assert!(matches!(c.save_report(long), Err(CaseError::TooLarge)));
    let many = Report {
        conclusions: vec![Conclusion::default(); 1000],
        ..Report::default()
    };
    assert!(matches!(c.save_report(many), Err(CaseError::TooLarge)));
}

#[test]
fn a_large_case_is_read_in_reasonable_time() {
    let c = empty();
    let people: Vec<Finding> = (0..1000)
        .map(|n| {
            let name = format!("Jane{n} Roebuck{}", n * 7);
            Finding::new(Found::Entity(person(&name)), C::Likely)
        })
        .collect();
    let ids = c.add(&people).unwrap().entities;
    let report = Report {
        conclusions: ids
            .chunks(400)
            .map(|some| {
                let all: Vec<Cited> = some.iter().map(|id| Cited::Entity(*id)).collect();
                concludes("Jane5 Roebuck35", &all)
            })
            .collect(),
        hidden: ids,
        ..Report::default()
    };
    let start = std::time::Instant::now();
    let text = seen(&build(&c, report));
    assert!(!text.contains("Roebuck"));
    let took = start.elapsed();
    assert!(took.as_secs() < 20, "{took:?}");
}
