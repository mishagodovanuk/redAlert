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

/// Invented people, as they write themselves and as a list writes them.
const WRITTEN: &[(&str, &str)] = &[
    ("Κώστας Παραδειγματίδης", "Kostas PARADEIGMATIDIS"),
    ("Ευάγγελος Υποδειγματάκης", "Evangelos Ypodeigmatakis"),
    ("Χρήστος Δοκιμόπουλος", "Christos DOKIMOPOULOS"),
    ("Αυγή Μπεϊκοπούλου", "Avgi Beikopoulou"),
    ("Ιωάννης Ντοκιμίδης", "Giannis DOKIMIDIS"),
    ("ΓΕΩΡΓΙΟΣ ΨΕΥΤΑΚΗΣ", "Giorgos Pseftakis"),
    ("გიორგი ნიმუშაშვილი", "Giorgi NIMUSHASHVILI"),
    ("ქეთევან მაგალითაძე", "Ketevan Magalitadze"),
    ("ჯაბა ჭყონიაშვილი", "Jaba CHKONIASHVILI"),
    ("ღვთისო ცრუაშვილი", "Ghvtiso Tsruashvili"),
    ("Արամ Օրինակյան", "Aram ORINAKYAN"),
    ("Հովհաննես Նմուշյան", "Hovhannes Nmushian"),
    ("Եղիազար Փորձյան", "Yeghiazar PORDZYAN"),
    ("Ոսկան Կեղծունի", "Voskan Keghtsuni"),
    ("Սևակ Չեղյան", "Sevak CHEGHYAN"),
    ("Əli Nümunəli", "Ali Numunali"),
    ("Қасым Үлгіұлы", "Kasym Ulgiuly"),
];

fn a_person(names: &[(NameMeans, &str)]) -> Known {
    Known {
        kind: Some(EntityType::PERSON),
        names: names.iter().map(|(m, n)| (*m, (*n).to_owned())).collect(),
        ..Known::default()
    }
}

#[test]
fn names_in_other_letters_are_found_and_kept_apart() {
    let listed: Vec<Known> = WRITTEN
        .iter()
        .map(|(_, l)| a_person(&[(NameMeans::Name, l)]))
        .collect();
    let list = Names::new(&listed);
    for (at, (own, latin)) in WRITTEN.iter().enumerate() {
        assert!(readable(own), "{own}");
        let score = |name: &str| {
            let found = list.search(&a_person(&[(NameMeans::Name, name)]), 80);
            let all: Vec<usize> = found.iter().map(|f| f.at).collect();
            assert_eq!(all, [at], "{name}: {found:?}");
            found[0].score
        };
        let (a, b) = (score(own), score(latin));
        assert!(a.abs_diff(b) <= 5, "{own}: {a}, {latin}: {b}");
    }
    for other in ["Κώστας Δοκιμόπουλος", "გიორგი მაგალითაძე", "Արամ Նմուշյան"]
    {
        let found = list.search(&a_person(&[(NameMeans::Name, other)]), 80);
        assert_eq!(found, [], "{other}");
    }
}

#[test]
fn it_is_known_which_names_cannot_be_compared() {
    for name in [
        "Олексій",
        "Łukasz Ørsted",
        "Ψάρης",
        "",
        "...",
        "Іван-2",
        "Ｉｖａｎ",
        "İbrahim",
    ] {
        assert!(readable(name), "{name}");
    }
    for name in [
        "محمد المثالي",
        "王小明",
        "דוגמה",
        "ตัวอย่าง",
        "김예시",
        "Ivan 王",
        "やまだ",
    ] {
        assert!(!readable(name), "{name}");
    }
    // Still found when written the same way.
    let who = a_person(&[(NameMeans::Name, "محمد المثالي")]);
    assert_eq!(Names::new([&who]).search(&who, 80).len(), 1);
}

#[test]
fn letters_that_look_alike_or_are_not_seen_do_no_harm() {
    // Cyrillic "а" and "о", a joiner, a direction mark and a soft hyphen.
    for name in [
        "Oleksiy Prykl\u{0430}denk\u{043e}",
        "Ole\u{200B}ksiy\u{202E} Prykla\u{00AD}denko",
    ] {
        assert_eq!(person(name).first().map(|f| f.at), Some(0), "{name}");
    }
}

#[test]
fn other_names_of_the_person_are_compared_too() {
    use NameMeans::{Alias, Name, WeakAlias};
    let names = Names::new(&list());
    let search = |all: &[(NameMeans, &str)]| names.search(&a_person(all), 75);
    let main = (Name, "Zoriana Nevidoma");
    assert_eq!(search(&[main]), []);
    let alone = search(&[(Name, "Oleksii Prykladenko")]);
    let found = search(&[main, (Alias, "Oleksii Prykladenko")]);
    assert_eq!((found.len(), found[0].at, found[0].score), (1, 0, alone[0].score));
    assert_eq!(found[0].searched, "Oleksii Prykladenko");
    assert!(found[0].why.contains(&Why::OtherName));
    let unsure = search(&[main, (WeakAlias, "Oleksii Prykladenko")]);
    assert!(unsure[0].score < found[0].score && unsure[0].why.contains(&Why::UnsureName));
    // Several names never add up, and the plainest explanation stays.
    let both = search(&[
        (Name, "Oleksii Prykladenko"),
        (Alias, "Олексій Прикладенко"),
        (Alias, "Oleksii Prykladenko"),
    ]);
    assert_eq!(both, alone);
    // Limits hold for another name as well.
    let common = search(&[main, (Alias, "Ivan Ivanov")]);
    assert!(common.len() == 12 && common.iter().all(|f| f.score <= 84));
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
