//! Location precision.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed test should stop")]

use osint_engine::{Case, Place, Precision as P, SystemClock, places};
use osint_model::{
    Confidence as C, Entity, EntityId, EntityType as T, Finding, Found, LinkId, Period, Property,
};
use osint_store::SqliteCase;
use std::sync::Arc;

const KYIV: &str = "50.4501, 30.5234";

fn case() -> SqliteCase {
    SqliteCase::in_memory(Arc::new(SystemClock)).unwrap()
}
fn add(c: &dyn Case, kind: T, name: &str) -> EntityId {
    let e = Entity::new(kind, name).unwrap();
    c.add(&[Finding::new(Found::Entity(e), C::Confirmed)])
        .unwrap()
        .entities[0]
}
fn link(c: &dyn Case, a: EntityId, b: EntityId, sure: C) -> LinkId {
    c.add_link(a, b, "located_in", None, sure, Period::default())
        .unwrap()
}
fn say(c: &dyn Case, e: EntityId, name: &str, value: &str) {
    let property = Property::new(name, value).unwrap();
    c.add_property(e, &property, C::Likely, Period::default())
        .unwrap();
}
fn of(c: &dyn Case, e: EntityId) -> Vec<Place> {
    let all = places(c).unwrap();
    assert_eq!(all.more, 0);
    all.items.into_iter().filter(|p| p.entity == e).collect()
}

#[test]
fn a_thing_is_where_its_location_or_address_is() {
    let c = case();
    let kyiv = add(&c, T::LOCATION, KYIV);
    let address = add(&c, T::ADDRESS, "1 Harbour Street");
    let site = add(&c, T::DOMAIN, "a.example");
    let far = add(&c, T::DOMAIN, "b.example");
    let here = link(&c, address, kyiv, C::Likely);
    let at = link(&c, address, site, C::Possible);
    link(&c, far, site, C::Confirmed);

    let own = of(&c, kyiv).remove(0);
    assert_eq!(
        (own.location, own.precision, own.links.len()),
        (Some(kyiv), None, 0)
    );
    assert_eq!(own.point.unwrap().latitude, 50.4501);
    assert_eq!(of(&c, address)[0].weakest, C::Likely);
    let through = of(&c, site).remove(0);
    assert_eq!((through.links, through.weakest), (vec![at, here], C::Possible));
    assert_eq!(of(&c, far), [], "a neighbour of something is not in its place");

    // Own location wins over the one of the address.
    let other = add(&c, T::LOCATION, "49.8397, 24.0297");
    link(&c, site, other, C::Possible);
    let now = of(&c, site);
    assert_eq!((now.len(), now[0].location), (1, Some(other)));
}

#[test]
fn a_name_alone_is_no_place() {
    let c = case();
    let name = add(&c, T::LOCATION, "Kyiv");
    assert_eq!(of(&c, name), []);
}

#[test]
fn a_computer_is_never_on_a_spot() {
    let c = case();
    let kyiv = add(&c, T::LOCATION, KYIV);
    let ip = add(&c, T::IP, "192.0.2.1");
    let site = add(&c, T::DOMAIN, "a.example");
    link(&c, ip, kyiv, C::Likely);
    link(&c, site, kyiv, C::Likely);
    say(&c, kyiv, "precision", "Exact");
    assert_eq!(of(&c, site)[0].precision, Some(P::Exact));
    assert_eq!(of(&c, ip)[0].precision, Some(P::City));
    // The user's latest valid entry wins.
    say(&c, kyiv, "precision", "region");
    assert_eq!(of(&c, ip)[0].precision, Some(P::Region));
    assert_eq!(of(&c, site)[0].precision, Some(P::Region));
    say(&c, kyiv, "precision", "about here");
    assert_eq!(of(&c, site)[0].precision, None);
}

#[test]
fn a_country_is_only_the_last_resort() {
    let c = case();
    let ip = add(&c, T::IP, "192.0.2.1");
    say(&c, ip, "country", "Ukraine");
    assert_eq!(
        of(&c, ip),
        [],
        "only the two letters are sure to mean one country"
    );
    say(&c, ip, "country", "ua");
    let one = of(&c, ip).remove(0);
    assert_eq!(
        (one.country.as_deref(), one.precision, one.point),
        (Some("UA"), Some(P::Country), None)
    );
    let kyiv = add(&c, T::LOCATION, KYIV);
    link(&c, ip, kyiv, C::Possible);
    let one = of(&c, ip);
    assert_eq!((one.len(), one[0].location), (1, Some(kyiv)));
}

#[test]
fn what_is_deleted_or_merged_is_followed() {
    let c = case();
    let (a, b) = (add(&c, T::DOMAIN, "a.example"), add(&c, T::DOMAIN, "b.example"));
    let kyiv = add(&c, T::LOCATION, KYIV);
    link(&c, b, kyiv, C::Likely);
    c.merge(a, b, "").unwrap();
    assert_eq!((of(&c, a).len(), of(&c, b).len()), (1, 0));
    c.delete_entities(&[kyiv]).unwrap();
    assert_eq!(of(&c, a), []);
}
