//! Duplicate suggestions.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed test should stop")]

use osint_engine::{
    Case, CaseError, ChangeKind, ExportOptions, SamePair, SystemClock, Tied, names::Why, same_pairs,
};
use osint_model::{
    Confidence as C, Entity, EntityId, EntityType as T, Finding, Found, Identity, Period, Property,
};
use osint_store::SqliteCase;
use std::sync::Arc;

fn case() -> SqliteCase {
    SqliteCase::in_memory(Arc::new(SystemClock)).unwrap()
}
/// `id` is an official number, or a scope for a name without one.
fn add(c: &dyn Case, kind: T, name: &str, id: &str) -> EntityId {
    let identity = match id.split_once(':') {
        Some((register, number)) => Identity::Official { register, number },
        None => Identity::Within(id),
    };
    let e = Entity::named(kind, name, identity).unwrap();
    c.add(&[Finding::new(Found::Entity(e), C::Confirmed)])
        .unwrap()
        .entities[0]
}
fn person(c: &dyn Case, name: &str, id: &str) -> EntityId {
    add(c, T::PERSON, name, id)
}
fn company(c: &dyn Case, name: &str, id: &str) -> EntityId {
    add(c, T::COMPANY, name, id)
}
fn say(c: &dyn Case, e: EntityId, name: &str, value: &str) {
    let property = Property::new(name, value).unwrap();
    c.add_property(e, &property, C::Likely, Period::default())
        .unwrap();
}
fn link(c: &dyn Case, a: EntityId, relation: &str, b: EntityId) {
    c.add_link(a, b, relation, None, C::Likely, Period::default())
        .unwrap();
}
fn found(c: &dyn Case) -> Vec<SamePair> {
    let all = same_pairs(c).unwrap();
    assert_eq!(all.more, 0);
    all.items
}
fn ids(c: &dyn Case) -> Vec<(EntityId, EntityId)> {
    found(c).iter().map(|p| (p.one, p.other)).collect()
}

#[test]
fn a_person_in_two_registers_is_pointed_out() {
    let c = case();
    let a = person(&c, "Олексій Прикладенко", "reg_a:1");
    let b = person(&c, "Aleksei PRIKLADENKO", "reg_b:77");
    let other = person(&c, "Olena Prykladenko", "reg_b:78");
    let one = found(&c).remove(0);
    assert_eq!((one.one, one.other), (a, b));
    assert!(one.why.contains(&Why::OtherSpelling), "{one:?}");
    let alone = one.score;
    assert!(alone <= 92, "a name is no proof");

    say(&c, a, "born", "1971");
    say(&c, b, "born", "1971-03-12");
    let born = found(&c).remove(0);
    assert!(born.score > alone && born.why.contains(&Why::BornSame));
    // Former names count as much as the current one.
    say(&c, other, "other_name", "Zrazok Testenko");
    let d = person(&c, "Zrazok TESTENKO", "reg_c:5");
    let by_alias = found(&c).into_iter().find(|p| p.other == d).unwrap();
    assert_eq!(
        (by_alias.one, by_alias.one_name.as_str()),
        (other, "Zrazok Testenko")
    );
    assert!(by_alias.why.contains(&Why::Alias));
    // Never mixes people and companies.
    company(&c, "Zrazok Testenko", "reg_c:6");
    assert_eq!(found(&c).len(), 2);
}

#[test]
fn numbers_say_more_than_names() {
    let c = case();
    let a = company(&c, "Harbour Holding Ltd", "lei:LEI00000000000000001");
    let b = company(&c, "Completely Renamed Inc", "sec:0000012345");
    assert_eq!(found(&c), []);
    say(&c, b, "lei", "lei00000000000000001");
    let one = found(&c).remove(0);
    assert_eq!(
        (one.one, one.other, one.score, one.why[0]),
        (a, b, 99, Why::SameNumber)
    );

    // Same number, unknown register, with and without leading zeros.
    let d = company(&c, "Third Name GmbH", "wiki:Q900009");
    say(&c, d, "sec_number", "12345");
    let two = found(&c).remove(1);
    assert_eq!((two.one, two.other, two.why[0]), (b, d, Why::LikeNumber));
    // A fact with the name of any register counts as its number.
    let e = company(&c, "Fourth Name AB", "other:1");
    say(&c, e, "wiki", "q900009");
    assert!(ids(&c).contains(&(d, e)));
    c.delete_entities(&[e]).unwrap();
    // National numbers are only unique per country.
    say(&c, b, "country", "Ukraine");
    say(&c, d, "country", "DE");
    assert_eq!(ids(&c), [(a, b)]);
    // Phone numbers are often shared, short numbers match by chance.
    for (e, name, value) in [
        (a, "phone_number", "+380441234567"),
        (d, "phone_number", "+380441234567"),
        (a, "company_number", "12"),
        (d, "company_number", "12"),
    ] {
        say(&c, e, name, value);
    }
    assert_eq!(ids(&c), [(a, b)]);
}

#[test]
fn what_cannot_be_the_same_is_not_suggested() {
    let c = case();
    let a = company(&c, "Harbour Trading Ltd", "lei:LEI00000000000000001");
    let b = company(&c, "Harbour Trading GmbH", "lei:LEI00000000000000002");
    assert_eq!(found(&c), [], "one register gives a company one number");
    let named = company(&c, "Harbour Trading", "a lookup");
    assert_eq!(ids(&c), [(a, named), (b, named)]);
    // An ownership link means two entities.
    link(&c, named, "owned_by", a);
    assert_eq!(ids(&c), [(b, named)]);
    link(&c, b, "possible_match", named);
    assert_eq!(ids(&c), [(b, named)]);

    // Some registers issue a number per appointment.
    let x = person(&c, "Zrazok Testenko", "posts_exact:aB1");
    let y = person(&c, "Zrazok Testenko", "posts_exact:aB2");
    let pair = found(&c)
        .into_iter()
        .find(|p| p.one == x && p.other == y)
        .unwrap();
    assert!(pair.why.contains(&Why::OtherNumber));
    // A shared company raises the score, a shared list doesn't.
    let list = person(&c, "Zrazok Testenko Junior", "list:1");
    let before = |x, y| {
        found(&c)
            .into_iter()
            .find(|p| p.one == x && p.other == y)
            .unwrap()
    };
    let alone = before(x, y).score;
    link(&c, x, "possible_match", list);
    link(&c, y, "possible_match", list);
    assert_eq!(before(x, y).score, alone);
    link(&c, x, "director_of", a);
    link(&c, y, "director_of", a);
    let pair = before(x, y);
    assert!(pair.score > alone && pair.why.contains(&Why::SameNeighbour));
}

#[test]
fn a_merge_keeps_names_and_numbers_and_can_be_taken_back_exactly() {
    let c = case();
    let a = company(&c, "Harbour Trading Ltd", "lei:LEI00000000000000001");
    let b = company(&c, "Harbor Trading", "wiki:Q1");
    let other = company(&c, "Harbor Trading Limited", "wiki:Q2");
    say(&c, b, "country", "GB");
    c.add_note(b, "From the encyclopedia").unwrap();
    let all = ExportOptions {
        notes: true,
        replies: true,
        captures: true,
    };
    let state = || serde_json::to_string(&c.export(all).unwrap()).unwrap();
    let (before, pairs) = (state(), found(&c));
    assert_eq!(pairs.len(), 2);

    let merge = c.merge(a, b, "The same address").unwrap();
    assert_eq!(
        found(&c),
        [],
        "the number of what was merged still tells it from the third"
    );
    assert_ne!(state(), before);
    c.unmerge(merge).unwrap();
    assert_eq!((state(), found(&c)), (before.clone(), pairs.clone()));
    assert_eq!(c.undo().unwrap(), Some(ChangeKind::Unmerge));
    assert_eq!(c.undo().unwrap(), Some(ChangeKind::Merge));
    assert_eq!((state(), found(&c)), (before, pairs));
    assert!(c.rows(&[other]).unwrap().len() == 1);
}

#[test]
fn what_is_not_the_same_stays_so() {
    let c = case();
    let [x, y, z] = ["reg_a:1", "reg_b:1", "reg_c:1"].map(|n| person(&c, "Zrazok Testenko", n));
    let domain = Entity::new(T::DOMAIN, "a.example").unwrap();
    let domain = c
        .add(&[Finding::new(Found::Entity(domain), C::Confirmed)])
        .unwrap()
        .entities[0];
    assert_eq!(ids(&c), [(x, y), (x, z), (y, z)]);
    // Order is irrelevant, and the reason is optional.
    c.set_apart(y, x, "").unwrap();
    c.set_apart(x, y, " Father and  son ").unwrap();
    let all = same_pairs(&c).unwrap();
    assert_eq!(all.items.len(), 2);
    assert_eq!(
        (all.apart.len(), all.apart[0].one, all.apart[0].reason.as_str()),
        (1, x, "Father and son")
    );
    // Applies to merged entities as well.
    let merge = c.merge(z, y, "").unwrap();
    assert_eq!(found(&c), []);
    assert_eq!(
        (
            same_pairs(&c).unwrap().apart[0].one,
            same_pairs(&c).unwrap().apart[0].other
        ),
        (x, z)
    );
    c.unmerge(merge).unwrap();
    assert_eq!(ids(&c), [(x, z), (y, z)]);
    // A later merge overrides it.
    let merge = c.merge(x, y, "").unwrap();
    assert_eq!((ids(&c), same_pairs(&c).unwrap().apart), (vec![(x, z)], vec![]));
    c.unmerge(merge).unwrap();

    // Exported only together with the notes.
    let data = c
        .export(ExportOptions {
            notes: true,
            replies: false,
            captures: false,
        })
        .unwrap();
    assert_eq!(data.apart.len(), 1);
    assert_eq!(
        c.export(ExportOptions {
            captures: false,
            notes: false,
            replies: false
        })
        .unwrap()
        .apart,
        []
    );

    c.unset_apart(x, y).unwrap();
    assert_eq!(found(&c).len(), 3);
    assert_eq!(c.undo().unwrap(), Some(ChangeKind::Dismiss));
    assert_eq!(same_pairs(&c).unwrap().apart[0].reason, "Father and son");
    assert_eq!(c.redo().unwrap(), Some(ChangeKind::Dismiss));
    assert!(matches!(c.unset_apart(x, y), Err(CaseError::NotFound)));
    assert!(matches!(c.set_apart(x, x, ""), Err(CaseError::NotAllowed)));
    assert!(matches!(c.set_apart(x, domain, ""), Err(CaseError::NotAllowed)));
    assert!(matches!(
        c.set_apart(x, y, &"a".repeat(5000)),
        Err(CaseError::NotAllowed)
    ));
    c.delete_entities(&[z]).unwrap();
    assert_eq!(ids(&c), [(x, y)]);
}

#[test]
fn a_large_case_has_a_bounded_answer() {
    let c = case();
    let sound = [
        "ba", "de", "ko", "lu", "mi", "no", "pa", "ri", "su", "te", "vo", "za", "chu",
    ];
    let word = |mut n: usize, long: usize| {
        let mut w = String::new();
        for _ in 0..long {
            w.push_str(sound[n % sound.len()]);
            n /= sound.len();
        }
        w
    };
    let mut findings = Vec::new();
    for i in 0..10_000_usize {
        // 5,000 surnames and 60 given names, like a town.
        let name = format!("{} {}", word(i % 60, 2), word(i * 7919 % 5000, 4));
        let (kind, name) = if i % 2 == 0 {
            (T::PERSON, name)
        } else {
            (T::COMPANY, format!("{name} Ltd"))
        };
        let number = i.to_string();
        let id = Identity::Official {
            register: if i % 3 == 0 { "a" } else { "b" },
            number: &number,
        };
        findings.push(Finding::new(
            Found::Entity(Entity::named(kind, &name, id).unwrap()),
            C::Likely,
        ));
    }
    c.add(&findings).unwrap();
    let all = same_pairs(&c).unwrap();
    // Coincidental matches: list the best, count the rest.
    assert!(
        all.items.len() == 200 && all.more > 0,
        "{} and {}",
        all.items.len(),
        all.more
    );
    assert!(all.items.is_sorted_by_key(|p| std::cmp::Reverse(p.score)));
}

fn thing(c: &dyn Case, kind: T, value: &str) -> EntityId {
    let e = Entity::new(kind, value).unwrap();
    c.add(&[Finding::new(Found::Entity(e), C::Confirmed)])
        .unwrap()
        .entities[0]
}
fn account(c: &dyn Case, value: &str) -> EntityId {
    thing(c, T::ACCOUNT, value)
}
fn owners(c: &dyn Case) -> Vec<(EntityId, EntityId, C, Vec<Tied>)> {
    let all = same_pairs(c).unwrap().accounts;
    all.into_iter()
        .map(|p| (p.one, p.other, p.confidence, p.why))
        .collect()
}
fn sure(c: &dyn Case, a: EntityId, relation: &str, b: EntityId) {
    c.add_link(a, b, relation, None, C::Confirmed, Period::default())
        .unwrap();
}

#[test]
fn accounts_that_name_each_other_are_likely_of_one_owner() {
    let c = case();
    let a = account(&c, "https://one.example/olena");
    let b = account(&c, "https://two.example/olena");
    sure(&c, b, "lists", a);
    // Anyone can link to someone else's profile.
    assert_eq!(owners(&c), vec![]);
    sure(&c, a, "lists", b);
    // Never confirmed automatically.
    assert_eq!(owners(&c), vec![(a, b, C::Likely, vec![Tied::EachOther])]);
}

#[test]
fn the_same_username_alone_is_no_reason() {
    let c = case();
    let name = thing(&c, T::USERNAME, "sunfish_ada");
    for site in ["one", "two", "three"] {
        let a = account(&c, &format!("https://{site}.example/sunfish_ada"));
        c.add_link(name, a, "has_account", None, C::Possible, Period::default())
            .unwrap();
    }
    assert_eq!(owners(&c), vec![]);
}

#[test]
fn a_guess_on_one_side_stays_a_guess() {
    let c = case();
    let (a, b) = (
        account(&c, "https://one.example/x"),
        account(&c, "https://two.example/x"),
    );
    sure(&c, a, "lists", b);
    c.add_link(b, a, "lists", None, C::Possible, Period::default())
        .unwrap();
    assert_eq!(owners(&c)[0].2, C::Possible);
}

#[test]
fn a_page_linked_with_both_connects_them() {
    let c = case();
    let page = thing(&c, T::URL, "https://olena.example/");
    let a = account(&c, "https://guild.example/@olena");
    let b = account(&c, "https://harbour.example/@olena");
    let direct = account(&c, "https://code.example/olena");
    sure(&c, a, "linked_both_ways", page);
    // Requires a link back.
    sure(&c, b, "lists", page);
    assert_eq!(owners(&c), vec![]);
    sure(&c, b, "linked_both_ways", page);
    sure(&c, a, "linked_both_ways", direct);
    let mut all = owners(&c);
    all.sort();
    assert_eq!(
        all,
        vec![
            (a, b, C::Likely, vec![Tied::SamePage]),
            (a, direct, C::Likely, vec![Tied::BothWays])
        ]
    );
    // A team page doesn't identify an owner.
    c.add_property(
        page,
        &Property::new("used_by_many", "yes").unwrap(),
        C::Confirmed,
        Period::default(),
    )
    .unwrap();
    assert_eq!(owners(&c).len(), 1);
}

#[test]
fn the_word_of_the_user_settles_accounts() {
    let c = case();
    let (a, b) = (
        account(&c, "https://one.example/x"),
        account(&c, "https://two.example/x"),
    );
    sure(&c, a, "lists", b);
    sure(&c, b, "lists", a);
    c.set_apart(b, a, "Two friends").unwrap();
    assert_eq!(owners(&c), vec![]);
    assert_eq!(same_pairs(&c).unwrap().apart.len(), 1);
    c.unset_apart(a, b).unwrap();
    assert_eq!(owners(&c).len(), 1);
    sure(&c, b, "same_owner", a);
    assert_eq!(owners(&c), vec![]);
    c.undo().unwrap();
    assert_eq!(owners(&c).len(), 1);
}
