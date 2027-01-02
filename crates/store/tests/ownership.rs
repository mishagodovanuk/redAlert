//! Ownership trees on a real case file.
#![allow(clippy::unwrap_used, reason = "a failed test should stop")]

use osint_engine::{Case, CaseError, Clock, Ownership, Tie, ownership};
use osint_model::{
    Confidence as C, Entity, EntityId, EntityType as T, Finding, Found, Identity, Period, Share,
};
use osint_store::SqliteCase;
use proptest::prelude::*;
use std::{collections::HashSet, sync::Arc};

struct Fixed;
impl Clock for Fixed {
    fn now(&self) -> i64 {
        NOW
    }
}
const NOW: i64 = 1_000;
const ALWAYS: Period = Period {
    from: None,
    to: None,
    from_within: None,
    to_within: None,
};

fn case() -> SqliteCase {
    SqliteCase::in_memory(Arc::new(Fixed)).unwrap()
}

fn company(c: &dyn Case, number: &str) -> EntityId {
    let identity = Identity::Official {
        register: "x",
        number,
    };
    let e = Entity::named(T::COMPANY, &format!("Made Up {number}"), identity).unwrap();
    let saved = c.add(&[Finding::new(Found::Entity(e), C::Confirmed)]).unwrap();
    saved.entities[0]
}

fn owns(c: &dyn Case, owner: EntityId, owned: EntityId, share: &str, period: Period) {
    let share = Share::parse(share);
    c.add_link(owned, owner, "owned_by", share, C::Likely, period)
        .unwrap();
}

fn show(c: &dyn Case, about: EntityId, past: bool) -> Ownership {
    ownership(c, about, past, NOW).unwrap()
}

fn tie(o: &Ownership, owned: EntityId, owner: EntityId) -> &Tie {
    let mut ties = o.ties.iter().filter(|t| (t.owned, t.owner) == (owned, owner));
    ties.next().unwrap()
}

fn set(ids: &[EntityId]) -> HashSet<EntityId> {
    ids.iter().copied().collect()
}

#[test]
fn owners_stand_above_and_what_is_owned_below() {
    let c = case();
    let [top, middle, about, child, sister] = ["1", "2", "3", "4", "5"].map(|n| company(&c, n));
    owns(&c, top, middle, "100", ALWAYS);
    owns(&c, middle, about, "25-50", ALWAYS);
    owns(&c, about, child, "", ALWAYS);
    owns(&c, middle, sister, "10", ALWAYS);
    owns(&c, top, child, "12.5", ALWAYS);
    c.add_link(about, sister, "related_to", None, C::Likely, ALWAYS)
        .unwrap();
    let o = show(&c, about, false);
    // Other holdings of an owner are not shown. The direct share of the top owner is.
    assert_eq!(o.entities, [about, middle, top, child]);
    assert_eq!((o.ties.len(), o.past, o.more), (4, 0, 0));
    let share = |a, b| tie(&o, a, b).said[0].share.map(|s| s.to_string());
    assert_eq!(share(about, middle).as_deref(), Some("25-50"));
    assert_eq!(share(child, top).as_deref(), Some("12.5"));
    assert_eq!(share(child, about), None);
    assert!(o.ties.iter().all(|t| !t.circle && !t.past && !t.skips));
    assert_eq!(
        set(&show(&c, middle, false).entities),
        set(&[top, middle, about, child, sister])
    );
    assert!(matches!(
        ownership(&c, EntityId(99), false, NOW),
        Err(CaseError::NotFound)
    ));
}

#[test]
fn companies_that_own_each_other_are_a_circle_and_end() {
    let c = case();
    let [a, b, d, out] = ["1", "2", "3", "4"].map(|n| company(&c, n));
    owns(&c, a, b, "60", ALWAYS);
    owns(&c, b, d, "60", ALWAYS);
    owns(&c, d, a, "60", ALWAYS);
    owns(&c, out, a, "40", ALWAYS);
    owns(&c, a, a, "5", ALWAYS);
    for about in [a, b, d] {
        let o = show(&c, about, false);
        assert_eq!(set(&o.entities), set(&[a, b, d, out]));
        let circle: Vec<bool> = [(b, a), (d, b), (a, d), (a, out), (a, a)]
            .map(|(x, y)| tie(&o, x, y).circle)
            .to_vec();
        assert_eq!(circle, [true, true, true, false, true]);
    }
}

#[test]
fn what_is_over_is_shown_only_when_asked() {
    let c = case();
    let [old, now, about, before] = ["1", "2", "3", "4"].map(|n| company(&c, n));
    let until = |to| Period {
        from: Some(1),
        to: Some(to),
        ..Period::default()
    };
    owns(&c, old, about, "100", until(500));
    owns(
        &c,
        now,
        about,
        "100",
        Period {
            from: Some(500),
            to: None,
            ..Period::default()
        },
    );
    owns(&c, before, old, "100", ALWAYS);
    let o = show(&c, about, false);
    assert_eq!((o.entities.as_slice(), o.past), (&[about, now][..], 1));
    let o = show(&c, about, true);
    assert_eq!((o.entities.len(), o.past), (4, 0));
    assert!(tie(&o, about, old).past && !tie(&o, about, now).past);
    // Left and came back: both periods, newest first.
    owns(
        &c,
        old,
        about,
        "30",
        Period {
            from: Some(700),
            to: None,
            ..Period::default()
        },
    );
    let o = show(&c, about, false);
    let both: Vec<_> = tie(&o, about, old).said.iter().map(|h| h.period.from).collect();
    assert_eq!((both, o.past), (vec![Some(700), Some(1)], 0));
}

#[test]
fn a_director_who_left_and_returned_shows_both_periods() {
    let c = case();
    let firm = company(&c, "1");
    let who = Entity::named(T::PERSON, "Olena Sample", Identity::Within("1")).unwrap();
    let who = c
        .add(&[Finding::new(Found::Entity(who), C::Confirmed)])
        .unwrap()
        .entities[0];
    let periods = [(Some(10), Some(20)), (Some(30), None)].map(|(from, to)| Period {
        from,
        to,
        ..Period::default()
    });
    for p in periods {
        c.add_link(who, firm, "director_of", None, C::Confirmed, p)
            .unwrap();
    }
    let links = c.links(None, 10).unwrap();
    assert_eq!(links.len(), 1);
    let said = c.claims_of_links(&[links[0].id]).unwrap();
    assert_eq!(
        said.iter().map(|(_, c)| c.period).collect::<HashSet<_>>(),
        HashSet::from(periods)
    );
    // A gap doesn't make the tie a past one.
    for p in periods {
        owns(&c, who, firm, "50", p);
    }
    let o = show(&c, firm, false);
    let t = tie(&o, firm, who);
    assert_eq!(
        (t.past, t.said.iter().map(|h| h.period).collect::<Vec<_>>()),
        (false, vec![periods[1], periods[0]])
    );
}

#[test]
fn the_top_is_named_by_itself_only_if_the_way_is_not_known() {
    let c = case();
    let [top, middle, about] = ["1", "2", "3"].map(|n| company(&c, n));
    c.add_link(about, top, "ultimate_parent", None, C::Likely, ALWAYS)
        .unwrap();
    let o = show(&c, about, false);
    assert!(tie(&o, about, top).skips);
    owns(&c, middle, about, "", ALWAYS);
    assert!(tie(&show(&c, about, false), about, top).skips);
    owns(&c, top, middle, "", ALWAYS);
    let o = show(&c, about, false);
    assert_eq!((o.entities.len(), o.ties.iter().any(|t| t.skips)), (3, false));
}

#[test]
fn a_large_group_is_cut_and_says_so() {
    let c = case();
    let about = company(&c, "0");
    let owner = company(&c, "OWNER");
    for i in 1..=350 {
        owns(&c, about, company(&c, &i.to_string()), "", ALWAYS);
    }
    owns(&c, owner, about, "", ALWAYS);
    let o = show(&c, about, false);
    assert_eq!((o.entities.len(), o.more), (300, 52));
    assert!(o.entities.contains(&owner), "owners come first");
}

#[test]
fn a_share_is_evidence_like_any_other() {
    let c = case();
    let [a, b] = ["1", "2"].map(|n| company(&c, n));
    owns(&c, a, b, "25-50", ALWAYS);
    owns(&c, a, b, "40", ALWAYS);
    owns(&c, a, b, "", ALWAYS);
    let o = show(&c, b, false);
    let shares: HashSet<_> = o.ties[0]
        .said
        .iter()
        .map(|h| h.share.unwrap().to_string())
        .collect();
    assert_eq!(
        shares,
        HashSet::from(["25-50".into(), "40".into()]),
        "the statement without a share adds nothing"
    );
    let claims = c.link_claims(o.ties[0].links[0]).unwrap();
    assert_eq!(claims.len(), 3);
    assert_eq!(c.links(None, 9).unwrap().len(), 1);
    let wrong = claims.iter().find(|x| x.value.as_deref() == Some("40")).unwrap();
    c.delete_claim(wrong.id).unwrap();
    assert_eq!(show(&c, b, false).ties[0].said.len(), 1);
    c.undo().unwrap();
    assert_eq!(show(&c, b, false).ties[0].said.len(), 2);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(60))]
    /// Terminates on any graph, and everything shown is connected to the centre.
    #[test]
    fn any_net_can_be_shown(
        links in prop::collection::vec((0_usize..8, 0_usize..8, 0_u8..4, any::<bool>()), 0..24),
        past in any::<bool>(),
    ) {
        let c = case();
        let ids: Vec<_> = (0..8).map(|n| company(&c, &n.to_string())).collect();
        for (a, b, kind, ended) in links {
            let relation = ["owned_by", "controlled_by", "subsidiary_of", "ultimate_parent"][usize::from(kind)];
            let period = Period { from: None, to: ended.then_some(5), ..Period::default() };
            c.add_link(ids[a], ids[b], relation, None, C::Likely, period).unwrap();
        }
        for about in &ids {
            let o = show(&c, *about, past);
            let there = set(&o.entities);
            prop_assert_eq!(there.len(), o.entities.len());
            prop_assert!(o.ties.iter().all(|t| there.contains(&t.owned) && there.contains(&t.owner)));
            prop_assert!(past || o.ties.iter().all(|t| !t.past));
            for id in &o.entities {
                prop_assert!(id == about || o.ties.iter().any(|t| t.owned == *id || t.owner == *id));
            }
            // Cycle.
            for t in o.ties.iter().filter(|t| t.circle && t.owned != t.owner) {
                prop_assert!(o.ties.iter().any(|x| x.owned == t.owner));
            }
        }
    }
}
