//! Normalisation: known answers and properties.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed test should stop")]

use osint_model::{
    Confidence, Entity, EntityType as T, Finding, Found, Identity, detect, fold, with_derived,
};
use proptest::prelude::*;

fn value(kind: T, text: &str) -> Option<String> {
    Entity::new(kind, text).ok().map(|e| e.value().to_owned())
}

#[test]
fn known_values_get_their_canonical_form() {
    let table = [
        (T::DOMAIN, " WWW.Example.COM. ", "www.example.com"),
        (T::DOMAIN, "*.example.com", "example.com"),
        (T::DOMAIN, "ПРИКЛАД.укр", "xn--80aikifvh.xn--j1amh"),
        (T::DOMAIN, "_dmarc.example.com", "_dmarc.example.com"),
        (T::IP, "2001:0DB8:0:0:0:0:0:1", "2001:db8::1"),
        (T::IP, "::ffff:192.0.2.1", "192.0.2.1"),
        (T::ASN, "as64500", "AS64500"),
        (T::ASN, "64500", "AS64500"),
        (T::NETBLOCK, "192.0.2.77/24", "192.0.2.0/24"),
        (T::NETBLOCK, "2001:db8::1/32", "2001:db8::/32"),
        (T::NETBLOCK, "::ffff:192.0.2.0/120", "192.0.2.0/24"),
        (T::NETBLOCK, "192.0.2.1/0", "0.0.0.0/0"),
        (T::URL, "HTTPS://Example.com:443/A b", "https://example.com/A%20b"),
        (T::EMAIL, "John.Doe@EXAMPLE.com", "John.Doe@example.com"),
        (T::USERNAME, "@Some_One", "some_one"),
        (
            T::ACCOUNT,
            "HTTPS://www.Guild.example/u/Olena/",
            "https://guild.example/u/Olena",
        ),
        (
            T::ACCOUNT,
            "https://olena.guild.example",
            "https://olena.guild.example/",
        ),
        (
            T::ACCOUNT,
            "https://guild.example/u/?id=olena/",
            "https://guild.example/u/?id=olena/",
        ),
        (T::ACCOUNT, "https://www.example/u", "https://www.example/u"),
        (
            T::ACCOUNT,
            "https://guild\u{200B}.example/u/o\u{1}lena",
            "https://guild.example/u/olena",
        ),
        (T::ACCOUNT, "https:\u{1}e.c:\\u", "https://e.c/u"),
        (T::ACCOUNT, " Olena at the Guild ", "Olena at the Guild"),
        (T::PHONE, "+380 (44) 123-45-67", "+380441234567"),
        (
            T::FILE_HASH,
            "D41D8CD98F00B204E9800998ECF8427E",
            "d41d8cd98f00b204e9800998ecf8427e",
        ),
        (T::CERTIFICATE, "AB:CD:EF:01:23", "abcdef0123"),
        (T::CERTIFICATE, "d4:1d8c\u{1}d98f", "d41d8cd98f"),
        (T::VULNERABILITY, "cve-2024-12345", "CVE-2024-12345"),
        (T::LOCATION, "50.4501000,+30.52341999", "50.4501, 30.52342"),
        (T::LOCATION, "-33, -0.000001", "-33, 0"),
        (T::LOCATION, "91, 10", "91, 10"),
        (T::LOCATION, "1e1, inf", "1e1, inf"),
        (T::LOCATION, "  Київ,  Україна ", "Київ, Україна"),
        (T::ADDRESS, "  вул.  Хрещатик,\n 1 ", "вул. Хрещатик, 1"),
    ];
    for (kind, text, expected) in table {
        assert_eq!(
            value(kind.clone(), text).as_deref(),
            Some(expected),
            "{kind} {text}"
        );
    }
}

#[test]
fn values_that_do_not_fit_are_refused() {
    let table = [
        (T::DOMAIN, "localhost"),
        (T::DOMAIN, "192.0.2.1"),
        (T::DOMAIN, "a..b.com"),
        (T::DOMAIN, "exa mple.com"),
        (T::DOMAIN, "example.com/path"),
        (T::DOMAIN, "*.*.example.com"),
        (T::IP, "192.0.2.256"),
        (T::ASN, "AS4294967296"),
        (T::ASN, "AS"),
        (T::ASN, "AS+5"),
        (T::NETBLOCK, "192.0.2.0/33"),
        (T::NETBLOCK, "192.0.2.0/+4"),
        (T::URL, "javascript:alert(1)"),
        (T::URL, "file:///etc/passwd"),
        (T::EMAIL, "@example.com"),
        (T::EMAIL, "a@*.example.com"),
        (T::PHONE, "12"),
        (T::FILE_HASH, "abc"),
        (T::ADDRESS, " \u{202E} "),
        (T::PERSON, "A name is not an identity"),
    ];
    for (kind, text) in table {
        assert_eq!(value(kind.clone(), text), None, "{kind} {text}");
    }
}

#[test]
fn a_domain_keeps_its_readable_form() {
    let e = Entity::new(T::DOMAIN, "xn--80aikifvh.xn--j1amh").unwrap();
    assert_eq!(
        (e.display(), e.value()),
        ("приклад.укр", "xn--80aikifvh.xn--j1amh")
    );
}

#[test]
fn people_with_one_name_stay_apart() {
    let person = |i| Entity::named(T::PERSON, "Іван  Приклад", i).unwrap();
    assert_ne!(
        person(Identity::Within("run 1")),
        person(Identity::Within("run 2"))
    );
    assert_eq!(
        person(Identity::Within("run 1")),
        person(Identity::Within("run 1"))
    );
    let company = |number| {
        Entity::named(
            T::COMPANY,
            "Example",
            Identity::Official {
                register: "LEI",
                number,
            },
        )
        .unwrap()
    };
    assert_eq!(company("5493 00ab"), company("549300AB"));
    assert_eq!(company("5493 00ab").value(), "lei:549300AB");

    // Case sensitive register.
    let exact = |number| {
        let register = "ids_exact";
        Entity::named(T::PERSON, "Example", Identity::Official { register, number }).unwrap()
    };
    assert_ne!(exact("aB-1"), exact("ab-1"));
    assert_eq!(exact("aB-1").value(), "ids_exact:aB-1");
    let again = Entity::stored(T::PERSON, "ids_exact:aB-1", "Example").unwrap();
    assert_eq!(again, exact("aB-1"));
}

#[test]
fn pasted_text_is_recognised() {
    let table = [
        ("example.com", T::DOMAIN),
        ("приклад.укр", T::DOMAIN),
        ("https://example.com/x", T::URL),
        ("192.0.2.1", T::IP),
        ("192.0.2.0/24", T::NETBLOCK),
        ("AS64500", T::ASN),
        ("a@example.com", T::EMAIL),
        ("+380441234567", T::PHONE),
        ("d41d8cd98f00b204e9800998ecf8427e", T::FILE_HASH),
        ("CVE-2024-12345", T::VULNERABILITY),
        ("50.4501, 30.5234", T::LOCATION),
        ("@someone", T::USERNAME),
        ("someone", T::USERNAME),
        ("@someone@social.example", T::USERNAME),
        ("John Example", T::PERSON),
    ];
    for (text, first) in table {
        assert_eq!(detect(text).first(), Some(&first), "{text}");
    }
    assert!(
        detect("john.info").contains(&T::USERNAME),
        "could be both, so the user can choose"
    );
    assert_eq!(detect("  "), []);
    assert_eq!(detect(" \u{200B}\u{1}"), [], "nothing to see");
}

#[test]
fn hosts_and_wildcards_are_derived_once() {
    let find = |kind, text| {
        Finding::new(
            Found::Entity(Entity::new(kind, text).unwrap()),
            Confidence::Likely,
        )
    };
    let all = with_derived(vec![
        find(T::URL, "http://[2001:db8::1]/"),
        find(T::URL, "http://[2001:db8::1]/"),
        find(T::EMAIL, "a@example.com"),
        find(T::DOMAIN, "*.example.com"),
    ]);
    let derived: Vec<_> = all.iter().filter(|f| f.derived).map(|f| &f.found).collect();
    assert_eq!(derived.len(), 3, "{derived:?}");
    assert!(
        matches!(derived[0], Found::Link { to, .. } if to.value() == "2001:db8::1" && *to.kind() == T::IP)
    );
    assert!(matches!(derived[1], Found::Link { to, .. } if to.value() == "example.com"));
    assert!(matches!(derived[2], Found::Property(_, p) if p.name == "wildcard"));
}

/// Near-valid values, so that most get accepted, plus some noise.
fn texts() -> impl Strategy<Value = String> {
    prop_oneof![
        any::<String>(),
        r"(\*\.)?[a-zA-Z0-9а-яіїєґß_-]{1,12}(\.[a-zA-Zа-яії]{2,8}){1,3}\.?",
        r"[a-zA-Z.+]{1,10}@[a-zA-Z0-9-]{1,10}\.[a-zA-Z]{2,5}",
        r"https?://(www\.){0,3}[a-z0-9.]{1,8}(/{0,2}[a-zA-Z@]{0,4}){0,3}/{0,3}([?#][a-z/]{0,3})?",
        r"(https?|FTP)://[a-zA-Z0-9.-]{1,12}\.[a-z]{2,4}(:[0-9]{1,4})?(/[ -~а-я]{0,12})?",
        r"[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}(/[0-9]{1,2})?",
        r"[0-9a-fA-F:]{2,20}(/[0-9]{1,3})?",
        any::<std::net::Ipv6Addr>().prop_map(|a| a.to_string()),
        (any::<std::net::IpAddr>(), 0..=128u8).prop_map(|(a, b)| format!("{a}/{b}")),
        r"(AS|as)?[0-9]{1,11}",
        r"[0-9a-fA-F]{32}|[0-9A-F]{40}|([0-9A-F]{2}:){6,12}[0-9A-F]{2}",
        r"@{0,2}[\p{L}0-9_. ]{1,14}",
        r"\+?[0-9 ()-]{5,18}",
        r"[+-]?[0-9]{1,2}(\.[0-9]{0,8})?, ?[+-]?[0-9]{1,3}(\.[0-9]{0,8})?",
        r"(cve|CVE)-[0-9]{4}-[0-9]{3,6}",
    ]
}

fn built_in() -> impl Strategy<Value = T> {
    prop::sample::select(T::BUILT_IN.to_vec())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 20_000, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn normalising_twice_changes_nothing(kind in built_in(), text in texts()) {
        if let Ok(once) = Entity::new(kind.clone(), &text) {
            let twice = Entity::new(kind.clone(), once.value());
            prop_assert_eq!(twice.as_ref().map(Entity::value), Ok(once.value()));
            // Parsing the display form gives the same entity.
            let read = Entity::new(kind, once.display());
            prop_assert_eq!(read.as_ref().map(Entity::value), Ok(once.value()));
        }
    }

    #[test]
    fn letter_case_and_apostrophes_do_not_matter_for_search(text in r"[а-яіїєґa-z'’ʼ ]{0,20}") {
        prop_assert_eq!(fold(&text.to_uppercase()), fold(&text));
        prop_assert_eq!(fold(&text.replace('\'', "ʼ")), fold(&text));
        prop_assert_eq!(fold(&fold(&text)), fold(&text));
    }

    #[test]
    fn the_best_guess_is_always_usable(text in texts()) {
        if let Some(first) = detect(&text).first() {
            let made = if first.needs_identity() {
                Entity::named(first.clone(), &text, Identity::Within("user"))
            } else {
                Entity::new(first.clone(), &text)
            };
            // Only blank text may fail.
            prop_assert!(made.is_ok() || osint_model::tidy(&text).is_empty(), "{first} {text:?}");
        }
    }
}
