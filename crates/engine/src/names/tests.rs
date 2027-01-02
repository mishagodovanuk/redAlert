#![allow(clippy::unwrap_used, reason = "a failed test should stop")]

use super::*;
use proptest::prelude::*;

fn list() -> Vec<Known> {
    let person = |names: &[(NameMeans, &str)], born: &str, country: &str| Known {
        kind: Some(EntityType::PERSON),
        names: names.iter().map(|(m, n)| (*m, (*n).to_owned())).collect(),
        born: vec![born.to_owned()],
        countries: vec![country.to_owned()],
    };
    let company = |names: &[(NameMeans, &str)]| Known {
        kind: Some(EntityType::COMPANY),
        ..person(names, "", "Russia")
    };
    use NameMeans::{Alias, Name, WeakAlias};
    let mut all = vec![
        person(
            &[
                (Name, "Oleksiy Volodymyrovych PRYKLADENKO"),
                (WeakAlias, "Zrazok"),
            ],
            "12 Mar 1971",
            "Ukraine",
        ),
        person(
            &[(Name, "Abdullah AL-MITHALI"), (Alias, "Abu Namudhaj")],
            "circa 1962",
            "Yemen",
        ),
        company(&[
            (Name, "Obshchestvo S Ogranichennoi Otvetstvennostiu Vymyshlenka"),
            (Alias, "Vymyshlenka Trading LLC"),
        ]),
        company(&[(Name, "Primerbank Public Joint Stock Company")]),
    ];
    for i in 0..12 {
        all.push(person(
            &[(Name, "Ivan IVANOV")],
            &format!("{}", 1950 + i),
            "Russia",
        ));
    }
    all
}

fn find(kind: EntityType, name: &str, born: &str) -> Vec<Alike> {
    let who = Known {
        kind: Some(kind),
        names: vec![(NameMeans::Name, name.to_owned())],
        born: vec![born.to_owned()],
        countries: Vec::new(),
    };
    Names::new(&list()).search(&who, 80)
}

fn person(name: &str) -> Vec<Alike> {
    find(EntityType::PERSON, name, "")
}

#[test]
fn every_spelling_of_a_name_is_found() {
    for name in [
        "Oleksiy Prykladenko",
        "Oleksii Prykladenko",
        "Aleksey Prikladenko",
        "Alexey Prikladenko",
        "Alexei PRYKLADENKO",
        "Prykladenko Oleksii Volodymyrovych",
        "Олексій Прикладенко",
        "Прикладенко Олексій Володимирович",
        "Алексей Владимирович Прикладенко",
        "Olexiy Prikladenko",
    ] {
        let found = person(name);
        assert_eq!(found.first().map(|f| f.at), Some(0), "{name}: {found:?}");
        assert!(
            found[0].score <= 92,
            "a name alone is never a strong match: {found:?}"
        );
    }
}

#[test]
fn it_says_why() {
    let why = |n: &str| person(n).first().map(|f| f.why.clone()).unwrap();
    assert_eq!(why("Oleksiy Volodymyrovych Prykladenko"), [Why::SameName]);
    assert_eq!(
        why("Прикладенко Олексій"),
        [Why::OtherSpelling, Why::PartMissing, Why::WordOrder]
    );
    assert_eq!(why("Zrazok"), [Why::SameName, Why::WeakAlias, Why::OneWord]);
    let alias = person("Abu Namudhaj");
    assert_eq!((alias[0].at, alias[0].means), (1, NameMeans::Alias));
    assert_eq!(alias[0].name, "Abu Namudhaj");
    assert!(why("O. Prykladenko").contains(&Why::Initial));
}

#[test]
fn others_are_not_found() {
    for name in [
        "Prykladenko",         // half of a name
        "Pavlo Prykladenko",   // a relative, perhaps
        "Oleksii Prykhodenko", // another surname
        "Oleksii Zrazkovyi",
        "Al",
        "",
        "...",
        "Vymyshlenka", // a company
    ] {
        assert_eq!(person(name), [], "{name}");
    }
}

#[test]
fn letters_that_stand_for_a_company_are_no_initials() {
    let alike = |mine: &str, listed: &str| {
        let company = |name: &str| Known {
            kind: Some(EntityType::COMPANY),
            names: vec![(NameMeans::Name, name.to_owned())],
            ..Known::default()
        };
        !Names::new(&[company(listed)])
            .search(&company(mine), 80)
            .is_empty()
    };
    for (a, b) in [
        ("Al-Qaida", "CCC INC"),
        ("CCC INC", "KKK LLC"),
        ("Al-Zrazok", "Z Ltd"),
        ("Orbita", "OOO"),
    ] {
        assert!(!alike(a, b) && !alike(b, a), "{a} and {b}");
    }
    assert!(alike("CCC", "CCC INC") && alike("ТОВ «ААА»", "AAA LLC"));
    // Initials, including digraphs in Latin.
    for name in ["O. Prykladenko", "О. Прикладенко"] {
        assert_eq!(person(name).first().map(|f| f.at), Some(0), "{name}");
    }
    let yurii = Known {
        kind: Some(EntityType::PERSON),
        names: vec![(NameMeans::Name, "Yurii Zrazkovyi".to_owned())],
        ..Known::default()
    };
    for name in ["Yu. Zrazkovyi", "Ю. Зразковий"] {
        let who = Known {
            names: vec![(NameMeans::Name, name.to_owned())],
            ..yurii.clone()
        };
        assert_eq!(Names::new([&yurii]).search(&who, 80).len(), 1, "{name}");
    }
}

#[test]
fn a_common_name_is_no_strong_match() {
    let found = person("Іван Іванов");
    assert_eq!(found.len(), 12);
    assert!(
        found
            .iter()
            .all(|f| f.score <= 84 && f.why.contains(&Why::CommonName))
    );
    // A birth year makes a common name as good as a rare one.
    let found = find(EntityType::PERSON, "Ivan Ivanov", "1955-04-01");
    assert_eq!((found[0].at, found[0].score), (9, 90));
    assert!(found[1..].iter().all(|f| f.score <= 84));
}

#[test]
fn birth_and_country_move_a_match_but_do_not_hide_it() {
    let score = |born: &str| {
        let f = find(EntityType::PERSON, "Oleksii Prykladenko", born);
        (f[0].score, f[0].why.last().copied())
    };
    let (alone, _) = score("");
    let (same, why) = score("1971-03-12");
    assert!(same > alone && why == Some(Why::BornSame), "{same} {alone}");
    let (near, _) = score("1972");
    assert_eq!(near, alone, "a year apart says nothing");
    for fits in ["1971", "1971-03", "March 1971"] {
        assert_eq!(score(fits), (same, Some(Why::BornSame)), "{fits}");
    }
    assert_eq!(
        score("1971-04").0,
        alone,
        "another month of the same year says nothing"
    );
    let (other, why) = score("1995");
    assert!(other < alone && why == Some(Why::BornDiffers));

    let mut who = Known {
        kind: Some(EntityType::PERSON),
        names: vec![(NameMeans::Name, "Oleksii Prykladenko".to_owned())],
        ..Known::default()
    };
    let names = Names::new(&list());
    for (country, why) in [("UA", Why::CountrySame), ("Німеччина", Why::CountryDiffers)] {
        who.countries = vec![country.to_owned()];
        assert!(names.search(&who, 80)[0].why.contains(&why), "{country}");
    }
}

#[test]
fn companies_are_compared_without_their_legal_form() {
    for (name, at) in [
        ("Vymyshlenka", 2),
        ("ТОВ «Вимишленка»", 2),
        ("ООО Вымышленка", 2),
        ("Vymyshlenka Trading GmbH", 2),
        ("PRIMERBANK", 3),
        ("Primer Bank PJSC", 3),
        ("Примербанк", 3),
        ("L.L.C. Primerbank", 3),
    ] {
        let found = find(EntityType::COMPANY, name, "");
        assert_eq!(found.first().map(|f| f.at), Some(at), "{name}: {found:?}");
    }
    for name in [
        "LLC",
        "Joint Stock Company",
        "Trading LLC",
        "Global Trading",
        "Bank",
    ] {
        assert_eq!(find(EntityType::COMPANY, name, ""), [], "{name}");
    }
}

#[test]
fn countries_are_known_by_many_names() {
    for (text, code) in [
        ("Ukraine", "UA"),
        ("Україна", "UA"),
        ("ua", "UA"),
        ("Korea, North", "KP"),
        ("Democratic People's Republic of Korea", "KP"),
        ("Iran (Islamic Republic of)", "IR"),
        ("Congo, Democratic Republic of the", "CD"),
        ("Congo", "CG"),
        ("The Gambia", "GM"),
        ("Türkiye", "TR"),
        ("Cote d Ivoire", "CI"),
        ("UK", "GB"),
        ("Virgin Islands, British", "VG"),
        ("Bosnia and Herzegovina", "BA"),
    ] {
        assert_eq!(country(text), Some(code), "{text}");
    }
    assert_eq!(country("na"), Some("NA"));
    for text in ["", "zz", "Region: Kafia Kingi", "unknown"] {
        assert_eq!(country(text), None, "{text}");
    }
}

#[test]
fn years_are_read_from_any_date() {
    for (text, from, to) in [
        ("12 Mar 1971", 1971, 1971),
        ("1962 to 1964", 1962, 1964),
        ("circa 1962", 1962, 1962),
        ("1971-03-12", 1971, 1971),
    ] {
        assert_eq!(years(text), Some(from..=to));
    }
    assert_eq!(years("12/03/71"), None);
    assert_eq!(years("19710312"), None);
}

proptest! {
    #[test]
    fn letters_are_alike_both_ways(a in "[a-f]{0,8}", b in "[a-f]{0,8}") {
        let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
        let s = spelling::jaro_winkler(&a, &b);
        prop_assert!((0.0..=1.0).contains(&s));
        prop_assert!((spelling::jaro_winkler(&a, &a) - 1.0).abs() < 1e-9);
        if a != b { prop_assert!(s < 1.0) }
    }

    #[test]
    fn a_name_finds_itself_in_any_order(mut words in proptest::collection::vec("[a-zа-я]{4,9}", 2..5), n in 0usize..4) {
        let entry = Known { names: vec![(NameMeans::Name, words.join(" "))], ..Known::default() };
        let names = Names::new([&entry]);
        let len = words.len();
        words.rotate_left(n % len);
        let who = Known { names: vec![(NameMeans::Name, words.join(", ").to_uppercase())], ..Known::default() };
        let found = names.search(&who, 95);
        prop_assert_eq!(found.len(), 1);
    }

    #[test]
    fn any_text_can_be_compared(a in any::<String>(), b in any::<String>(), born in any::<String>()) {
        let one = |n: String| Known {
            kind: Some(EntityType::PERSON), names: vec![(NameMeans::Name, n)], born: vec![born.clone()], countries: vec![born.clone()],
        };
        for f in Names::new([&one(a)]).search(&one(b), 1) {
            prop_assert!(f.score <= 99 && !f.why.is_empty());
        }
    }
}

fn known(kind: EntityType, names: &[&str], born: &str) -> Known {
    let means = |i| if i == 0 { NameMeans::Name } else { NameMeans::Alias };
    Known {
        kind: Some(kind),
        names: names
            .iter()
            .enumerate()
            .map(|(i, n)| (means(i), (*n).to_owned()))
            .collect(),
        born: vec![born.to_owned()],
        countries: Vec::new(),
    }
}

#[test]
fn all_pairs_are_found_at_once() {
    let person = |names: &[&str], born: &str| known(EntityType::PERSON, names, born);
    let all = [
        person(&["Олексій Прикладенко"], "1971"),
        person(&["Aleksei PRIKLADENKO"], "12 Mar 1971"),
        person(&["O. Prykladenko"], ""),
        person(&["Zrazok Testenko", "Oleksii Prykladenko"], "1995"),
        person(&["Olena Prykladenko"], "1971"),
        known(EntityType::COMPANY, &["Prima Qasr LLC"], ""),
        known(EntityType::COMPANY, &["PRIMAQASR"], ""),
        known(EntityType::COMPANY, &["Olena Prykladenko"], ""),
    ];
    let names = Names::new(&all);
    let pairs = names.pairs(80);
    let found: Vec<_> = pairs.iter().map(|p| (p.one, p.other)).collect();
    assert_eq!(found, [(0, 1), (0, 2), (0, 3), (1, 3), (2, 3), (2, 4), (5, 6)]);
    assert!(pairs[0].score > pairs[1].score && pairs[0].why.contains(&Why::BornSame));
    assert_eq!(pairs[2].names.1, "Oleksii Prykladenko");
    assert!(pairs[2].why.contains(&Why::Alias) && pairs[2].why.contains(&Why::BornDiffers));
    assert!(pairs[1].why.contains(&Why::Initial));
}

proptest! {
    // The fast path must return the same as comparing every pair.
    #[test]
    fn pairs_are_what_searching_for_each_would_find(
        list in proptest::collection::vec(proptest::collection::vec(
            proptest::sample::select(vec!["ivan", "john", "oleksii", "aleksei", "smith", "smyth", "smithe", "testenko", "testenka", "o", "zrazok", "al", "ltd", "harbour", "harbor", "7"]), 1..4), 2..12),
        company in any::<bool>(),
    ) {
        let kind = if company { EntityType::COMPANY } else { EntityType::PERSON };
        let all: Vec<Known> = list.iter().map(|w| known(kind.clone(), &[&w.join(" ")], "")).collect();
        let names = Names::new(&all);
        // Initials only ("O. J." vs "John O.") don't count, unless they are the whole name.
        let told = |i: usize| words(&list[i].join(" ")).into_iter().filter(|w| !w.little && !(company && w.legal));
        let whole = |i| told(i).filter(|w| w.sound != "o");
        let joined = |i| told(i).map(|w| w.sound).collect::<String>();
        let a_word = |i, j| joined(i) == joined(j) || whole(i).any(|x| whole(j).any(|y| spelling::alike(&x, &y) > 0.0));
        let mut expected = Vec::new();
        for (i, k) in all.iter().enumerate() {
            expected.extend(names.search(k, 80).into_iter().filter(|a| a.at > i && a_word(i, a.at)).map(|a| (i, a.at, a.score)));
        }
        expected.sort_unstable();
        let found: Vec<_> = names.pairs(80).into_iter().map(|t| (t.one, t.other, t.score)).collect();
        prop_assert_eq!(found, expected);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4000))]
    #[test]
    fn no_word_that_is_alike_is_missed_at_a_glance(a in "[a-e]{4,12}", at in 0usize..12, change in "[a-e]{0,3}", cut in 0usize..3) {
        let mut b: Vec<char> = a.chars().collect();
        let from = at.min(b.len());
        let to = (from + cut).min(b.len());
        b.splice(from..to, change.chars());
        let b: String = b.into_iter().collect();
        let (x, y): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
        if spelling::jaro_winkler(&x, &y) >= 0.9 {
            prop_assert!(pairs::Glance::new(0, &a).could_be(&pairs::Glance::new(1, &b), x.len(), y.len()));
        }
    }
}
