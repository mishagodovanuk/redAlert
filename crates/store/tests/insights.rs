//! Insight rules and dismissals.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed test should stop")]

use osint_engine::{Case, CaseError, ChangeKind, ExportOptions, Insight, RuleRow, SystemClock, insights};
use osint_model::{
    Common, Confidence as C, Dates, Entity, EntityId, EntityType as T, Finding, Found, KnownDate, Period,
    Property, Rule, When, Within,
};
use osint_store::SqliteCase;
use std::sync::Arc;

const DAY: i64 = 86_400_000;

fn case() -> SqliteCase {
    SqliteCase::in_memory(Arc::new(SystemClock)).unwrap()
}
/// Without derived findings, so only the test's own links exist.
fn add(c: &dyn Case, kind: T, name: &str) -> EntityId {
    let e = Entity::new(kind, name).unwrap();
    c.add(&[Finding::new(Found::Entity(e), C::Confirmed)])
        .unwrap()
        .entities[0]
}
fn domain(c: &dyn Case, name: &str) -> EntityId {
    add(c, T::DOMAIN, name)
}
fn link(c: &dyn Case, a: EntityId, b: EntityId, says: &str, sure: C, day: Option<i64>) {
    let from = day.map(|d| d * DAY);
    c.add_link(
        a,
        b,
        says,
        None,
        sure,
        Period {
            from,
            to: None,
            ..Period::default()
        },
    )
    .unwrap();
}
fn say(c: &dyn Case, e: EntityId, name: &str, value: &str) {
    c.add_property(
        e,
        &Property::new(name, value).unwrap(),
        C::Likely,
        Period::default(),
    )
    .unwrap();
}
fn rule(kinds: &[T], common: &[T], relations: &[&str], at_least: u32, dates: Option<Dates>) -> RuleRow {
    let rule = Rule {
        name: osint_model::LocalText::One("a rule".into()),
        types: kinds.to_vec(),
        common: (!common.is_empty()).then(|| Common {
            types: common.to_vec(),
            relations: relations.iter().map(|&r| r.to_owned()).collect(),
            used_by_many: false,
        }),
        at_least,
        dates,
        ..Rule::default()
    };
    assert_eq!(rule.check(), []);
    RuleRow {
        id: "r".into(),
        revision: 1,
        rule,
    }
}
fn found(c: &dyn Case, r: &RuleRow) -> Vec<Insight> {
    let all = insights(c, std::slice::from_ref(r)).unwrap();
    assert_eq!(all.more, 0);
    all.items
}
fn things(i: &Insight) -> Vec<EntityId> {
    i.things.iter().map(|t| t.entity).collect()
}
fn thing(name: &str) -> When {
    When::Thing(name.to_owned())
}

#[test]
fn things_with_the_same_neighbour_are_counted_by_name() {
    let c = case();
    let ip = add(&c, T::IP, "192.0.2.1");
    let [top, sub, deep, other] =
        ["a.example", "www.a.example", "x.b.example", "c.example"].map(|n| domain(&c, n));
    let r = rule(&[T::DOMAIN], &[T::IP], &["resolves_to"], 3, None);
    link(&c, top, ip, "resolves_to", C::Confirmed, None);
    link(&c, sub, ip, "resolves_to", C::Confirmed, None);
    // Direction is ignored, the relation is not.
    link(&c, ip, deep, "resolves_to", C::Likely, None);
    link(&c, other, ip, "related_to", C::Confirmed, None);
    assert_eq!(found(&c, &r), []);

    link(&c, other, ip, "resolves_to", C::Possible, None);
    let one = found(&c, &r).remove(0);
    assert_eq!((one.about, one.count, one.neighbours), (ip, 3, 4));
    assert_eq!(things(&one), [top, sub, deep, other]);
    assert_eq!(one.weakest, Some(C::Possible));
    assert!(one.things.iter().all(|t| t.links.len() == 1 && t.first.is_none()));

    // Any relation if the rule names none. The best link of a pair counts.
    let any = rule(&[T::DOMAIN], &[T::IP], &[], 3, None);
    let one = found(&c, &any).remove(0);
    assert_eq!((one.things[3].links.len(), one.weakest), (2, Some(C::Likely)));

    // Shared infrastructure is ignored unless the rule allows it.
    say(&c, ip, "used_by_many", "CDN");
    assert_eq!(found(&c, &r), []);
    let mut also = r;
    also.rule.common.as_mut().unwrap().used_by_many = true;
    assert_eq!(found(&c, &also).len(), 1);
    c.delete_entities(&[deep]).unwrap();
    assert_eq!(found(&c, &also), []);
}

#[test]
fn dates_have_to_be_close() {
    let c = case();
    let ns = domain(&c, "ns.example");
    let made: Vec<_> = [
        ("a.example", "1970-01-10"),
        ("b.example", "1970-01-12"),
        ("c.example", "1970-01-14"),
        ("d.example", "1970-03-01"),
    ]
    .iter()
    .map(|(name, day)| {
        let e = domain(&c, name);
        say(&c, e, "registered", day);
        link(&c, e, ns, "name_server", C::Confirmed, None);
        e
    })
    .collect();
    let together = |days| {
        let dates = Dates {
            first: thing("registered"),
            second: None,
            days,
        };
        rule(&[T::DOMAIN], &[T::DOMAIN], &["name_server"], 2, Some(dates))
    };
    assert_eq!(found(&c, &together(1)), []);
    // Tie between two windows, the first one wins.
    assert_eq!(things(&found(&c, &together(2))[0]), made[..2]);
    let three = found(&c, &together(4)).remove(0);
    assert_eq!((things(&three), three.count), (made[..3].to_vec(), 3));
    assert_eq!(three.things[1].first, Some(KnownDate::exact(11 * DAY)));

    let ip = add(&c, T::IP, "192.0.2.1");
    link(&c, made[0], ip, "resolves_to", C::Likely, Some(40));
    link(&c, made[1], ip, "resolves_to", C::Likely, Some(9));
    let used = |days| {
        let dates = Dates {
            first: When::Link,
            second: Some(When::Common("registered".into())),
            days,
        };
        rule(&[T::IP], &[T::DOMAIN], &["resolves_to"], 1, Some(dates))
    };
    // The distance is absolute.
    assert_eq!(found(&c, &used(1)), []);
    let early = found(&c, &used(2)).remove(0);
    assert_eq!((early.about, things(&early)), (made[1], vec![ip]));
    assert_eq!(
        (early.things[0].first, early.things[0].second),
        (Some(KnownDate::exact(9 * DAY)), Some(KnownDate::exact(11 * DAY)))
    );

    // Two dates of the same entity need no neighbour.
    say(&c, made[3], "expires", "1970-03-31");
    let dates = Dates {
        first: thing("registered"),
        second: Some(thing("expires")),
        days: 30,
    };
    let short = found(&c, &rule(&[T::DOMAIN], &[], &[], 1, Some(dates))).remove(0);
    assert_eq!(
        (short.about, things(&short), short.weakest),
        (made[3], vec![made[3]], None)
    );
}

#[test]
fn an_unknown_day_proves_no_closeness() {
    let c = case();
    let ns = domain(&c, "ns.example");
    for (name, day) in [("a.example", "2019"), ("b.example", "2019-03-12")] {
        let e = domain(&c, name);
        say(&c, e, "registered", day);
        link(&c, e, ns, "name_server", C::Confirmed, None);
    }
    let within = |days| {
        let dates = Dates {
            first: thing("registered"),
            second: None,
            days,
        };
        rule(&[T::DOMAIN], &[T::DOMAIN], &["name_server"], 2, Some(dates))
    };
    assert_eq!(found(&c, &within(2)), []);
    let year = found(&c, &within(365)).remove(0);
    assert_eq!(
        (year.count, year.things[0].first.unwrap().within),
        (2, Some(Within::Year))
    );
}

#[test]
fn a_dismissed_insight_stays_dismissed() {
    let c = case();
    let ip = add(&c, T::IP, "192.0.2.1");
    let twin = add(&c, T::IP, "192.0.2.2");
    for n in ["a.example", "b.example"] {
        link(&c, domain(&c, n), ip, "resolves_to", C::Likely, None);
    }
    let r = rule(&[T::DOMAIN], &[T::IP], &[], 2, None);
    let state = |c: &dyn Case| {
        let d = found(c, &r).remove(0).dismissed;
        d.map(|d| (d.reason, d.count))
    };
    let is = |reason: &str, count| Some((reason.to_owned(), count));
    assert!(matches!(c.dismiss("r", ip, " ", 2), Err(CaseError::NotAllowed)));
    assert!(matches!(
        c.dismiss("r", EntityId(99), "x", 2),
        Err(CaseError::NotFound)
    ));
    assert!(matches!(c.undismiss("r", ip), Err(CaseError::NotFound)));
    c.dismiss("r", ip, "a hosting company", 2).unwrap();
    assert_eq!(state(&c), is("a hosting company", 2));

    // Stays dismissed when more is found, and remembers the old count.
    link(&c, domain(&c, "c.example"), ip, "resolves_to", C::Likely, None);
    assert_eq!(found(&c, &r)[0].count, 3);
    assert_eq!(state(&c), is("a hosting company", 2));
    let other = RuleRow {
        id: "s".into(),
        ..r.clone()
    };
    assert_eq!(found(&c, &other)[0].dismissed, None);

    // A new reason replaces the old one in a single step.
    c.dismiss("r", ip, "asked them", 3).unwrap();
    assert_eq!(c.undo().unwrap(), Some(ChangeKind::Dismiss));
    assert_eq!(state(&c), is("a hosting company", 2));
    c.redo().unwrap();
    assert_eq!(state(&c), is("asked them", 3));

    // Merging keeps one dismissal.
    c.merge(twin, ip, "same").unwrap();
    assert_eq!(state(&c), is("asked them", 3));
    c.dismiss("r", twin, "still nothing", 3).unwrap();
    assert_eq!(
        (c.dismissals().unwrap().len(), state(&c)),
        (1, is("still nothing", 3))
    );

    // Exported only together with the notes.
    let export = |notes| {
        c.export(ExportOptions {
            notes,
            replies: false,
            captures: false,
        })
        .unwrap()
    };
    assert_eq!(export(false).dismissals, []);
    let out = export(true);
    assert_eq!(out.dismissals.len(), 1);
    c.undismiss("r", twin).unwrap();
    assert_eq!(state(&c), None);
    assert_eq!(c.undo().unwrap(), Some(ChangeKind::Dismiss));
    assert_eq!(state(&c), is("still nothing", 3));
}

#[test]
fn all_things_of_an_insight_are_tagged_in_one_step() {
    let c = case();
    let all = ["a.example", "b.example"].map(|n| domain(&c, n));
    c.set_tag(&all, "campaign", true).unwrap();
    let tags = || all.map(|e| c.entity(e).unwrap().tags.len());
    assert_eq!(tags(), [1, 1]);
    assert_eq!(c.undo().unwrap(), Some(ChangeKind::Tag));
    assert_eq!(tags(), [0, 0]);
    // All or nothing.
    assert!(c.set_tag(&[all[0], EntityId(99)], "campaign", true).is_err());
    assert_eq!(tags(), [0, 0]);
}

#[test]
fn a_rule_that_is_too_wide_is_cut_short() {
    let c = case();
    let mut first = None;
    for i in 0..55 {
        let ip = add(&c, T::IP, &format!("192.0.2.{i}"));
        first.get_or_insert(ip);
        for n in ["a", "b"] {
            link(
                &c,
                domain(&c, &format!("{n}{i}.example")),
                ip,
                "resolves_to",
                C::Likely,
                None,
            );
        }
    }
    let r = rule(&[T::DOMAIN], &[T::IP], &[], 2, None);
    let all = insights(&c, std::slice::from_ref(&r)).unwrap();
    assert_eq!((all.items.len(), all.more), (50, 5));
    // Dismissed insights don't count towards the limit.
    c.dismiss("r", first.unwrap(), "x", 2).unwrap();
    let all = insights(&c, &[r]).unwrap();
    assert_eq!((all.items.len(), all.more), (51, 4));
}
