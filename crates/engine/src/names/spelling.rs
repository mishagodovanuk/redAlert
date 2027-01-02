//! Name normalisation and word similarity.

use std::{
    collections::{HashMap, HashSet},
    sync::OnceLock,
};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Weight of an initial.
pub(super) const INITIAL: f64 = 0.8;
const LEAST: f64 = 0.9;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Word {
    /// Transliterated to Latin. Unsupported scripts are left as they are.
    pub plain: String,
    /// Phonetic key, e.g. `serhi` for "Serhii" and "Sergiy".
    pub sound: String,
    pub same_as: Option<usize>,
    /// Legal form or similar.
    pub legal: bool,
    pub little: bool,
}

/// Given names with several official spellings. Variants that sound alike are covered by the phonetic key.
const GIVEN: &[&str] = &[
    "oleksii alexei aleksey alexiy aleksy",
    "oleksandr aleksandr alexander aleksander aliaksandr olexander",
    "oleksandra aleksandra alexandra",
    "mykola nikolai nikolay mikalai nicholas nikolaj",
    "volodymyr vladimir wladimir uladzimir volodimir",
    "serhii sergei sergey siarhei serge",
    "andrii andrei andrey andriy andrew andrej",
    "dmytro dmitri dmitry dmitriy dzmitry dimitri",
    "yevhen evgeny yevgeny evgenii yevgeniy yauheni eugene",
    "yevheniia evgeniia yevgenia evgenia eugenia",
    "mykhailo mikhail michael mikhailo mihail",
    "petro petr pyotr piotr peter",
    "pavlo pavel paul",
    "ihor igor ihar",
    "yurii yuri yury iurii juri george",
    "heorhii georgy georgii george",
    "hryhorii grigory grigorii grigori ryhor gregory",
    "vasyl vasily vasilii vasiliy vasil",
    "kostiantyn konstantin constantine kanstantsin",
    "artem artyom artiom",
    "denys denis",
    "maksym maxim maksim",
    "mykyta nikita mikita",
    "kyrylo kirill kiril kiryl cyril",
    "fedir fedor fyodor fiodar theodore",
    "illia ilya ilia",
    "anatolii anatoly anatoli anatol",
    "borys boris barys",
    "semen semyon simon siamion",
    "stepan stefan stephen",
    "viacheslav vyacheslav viachaslau",
    "stanislav stanislau",
    "vladyslav vladislav uladzislau",
    "yaroslav jaroslav yaraslau",
    "rostyslav rostislav",
    "bohdan bogdan",
    "lev leo leon",
    "matvii matvey matthew",
    "timur tymur",
    "tymofii timofei timofey timothy",
    "ivan ioann john",
    "yakiv yakov jacob",
    "yosyp iosif osip joseph",
    "olena elena yelena helena alena helen",
    "iryna irina iryna irene",
    "kateryna ekaterina yekaterina katsiaryna catherine",
    "olha olga volha",
    "tetiana tatiana tatyana tatsiana",
    "nataliia natalia natalya nataliya nathalie",
    "svitlana svetlana sviatlana",
    "liudmyla lyudmila ludmila liudmila",
    "hanna anna",
    "mariia maria marya marie mary",
    "yuliia yulia julia iuliia",
    "liubov lyubov lubov",
    "nadiia nadezhda",
    "halyna galina",
    "viktoriia victoria viktoria",
    "mohammed muhammad mohamed mohammad mohamad muhammed mohamud mukhammad magomed",
    "ahmed ahmad akhmed akhmad achmed",
    "hussein husayn husein hossein hussain husain",
    "hassan hasan",
    "yusuf youssef yousef yousuf yusif",
    "abdullah abdallah abdulla abdula",
    "omar umar",
    "osama usama",
    "mustafa mostafa moustafa",
    "khaled khalid",
    "saeed said saeid sayid",
    "suleiman sulayman soleiman suleyman",
    "abdurrahman abdulrahman abdelrahman abdalrahman",
    "jamal gamal djamal",
    "georgios giorgos yorgos",
    "ioannis giannis yiannis yannis",
    "dimitrios dimitris",
    "konstantinos kostas costas",
    "nikolaos nikos",
];

/// Legal forms and related words, transliterated.
const LEGAL: &str = "ltd limited llc llp lp plc inc incorporated corp corporation co company companies gmbh mbh ag kg \
    kgaa ohg ug se sa sas sarl spa srl sro bv nv ab as asa oy oyj aps hf ehf jsc ojsc pjsc cjsc ooo oao zao pao ao \
    tov tzov tdv at pat prat zat vat pp fop dp tnv kft zrt nyrt doo dooel ad ead eood ood pte pty sdn bhd fze fzco \
    fzc fzllc dmcc wll qsc s \
    liability joint stock public private open closed \
    tovarystvo obmezhenoiu vidpovidalnistiu aktsionerne aktsionernoe obshchestvo obshchestva ohranychennoi ogranichennoi \
    otvetstvennostiu publichne publychnoe pryvatne zakryte zakrytoe vidkryte otkrytoe nepublychnoe pidpryiemstvo \
    predpryiatye \
    ae epe ike shps spy pby bby";

/// Particles that are often omitted.
const LITTLE: &str = "al el ul bin ibn ben bint bat abu van von der den de di da la le the of and ta";

fn sounds(list: &'static str) -> impl Iterator<Item = String> {
    list.split_whitespace().map(sound)
}

fn has(list: &'static str, cell: &'static OnceLock<HashSet<String>>, word: &str) -> bool {
    cell.get_or_init(|| sounds(list).collect()).contains(word)
}

/// Letters that read the same wherever they stand. Cyrillic follows the Ukrainian passport rules, Georgian
/// its national system.
const fn latin(c: char) -> Option<&'static str> {
    Some(match c {
        'а' => "a",
        'б' => "b",
        'в' => "v",
        'г' => "h",
        'ґ' | 'ѓ' => "g",
        'д' => "d",
        'ђ' => "dj",
        'е' | 'э' => "e",
        'є' => "ie",
        'ё' => "io",
        'ж' => "zh",
        'з' => "z",
        'и' | 'ы' => "y",
        'і' | 'ї' | 'й' | 'ј' => "i",
        'к' | 'ќ' => "k",
        'л' => "l",
        'љ' => "lj",
        'м' => "m",
        'н' => "n",
        'њ' => "nj",
        'о' => "o",
        'п' => "p",
        'р' => "r",
        'с' => "s",
        'т' => "t",
        'ћ' | 'ч' => "ch",
        'у' | 'ў' => "u",
        'ф' => "f",
        'х' => "kh",
        'ц' => "ts",
        'џ' => "dzh",
        'ш' => "sh",
        'щ' => "shch",
        'ь' | 'ъ' => "",
        'ю' => "iu",
        'я' => "ia",
        'ł' => "l",
        'ø' => "o",
        'đ' | 'ð' => "d",
        'þ' => "th",
        'ß' => "ss",
        'æ' => "ae",
        'œ' => "oe",
        'ı' => "i",
        'ə' | 'ә' => "a",
        'ħ' | 'һ' | 'ҳ' => "h",
        'ŧ' => "t",
        'ŋ' | 'ң' => "n",
        'ғ' => "g",
        'қ' => "k",
        'ө' => "o",
        'ұ' | 'ү' => "u",
        'җ' | 'ҷ' => "j",
        'ѣ' => "e",
        'ѳ' => "f",
        'ა' => "a",
        'ბ' => "b",
        'გ' => "g",
        'დ' => "d",
        'ე' => "e",
        'ვ' => "v",
        'ზ' => "z",
        'თ' | 'ტ' => "t",
        'ი' => "i",
        'კ' | 'ქ' => "k",
        'ლ' => "l",
        'მ' => "m",
        'ნ' => "n",
        'ო' => "o",
        'პ' | 'ფ' => "p",
        'ჟ' => "zh",
        'რ' => "r",
        'ს' => "s",
        'უ' => "u",
        'ღ' => "gh",
        'ყ' => "q",
        'შ' => "sh",
        'ჩ' | 'ჭ' => "ch",
        'ც' | 'წ' => "ts",
        'ძ' => "dz",
        'ხ' => "kh",
        'ჯ' => "j",
        'ჰ' => "h",
        _ => return None,
    })
}

/// Greek letter without its accent, and whether it stands for itself beside another vowel.
fn bare(c: char) -> (char, bool) {
    let mut parts = std::iter::once(c).nfd();
    let base = parts.next().unwrap_or(c);
    (base, parts.any(|m| m == '\u{0308}'))
}

/// Greek by ELOT 743. Some letters depend on their neighbours.
fn greek(before: bool, rest: &[char]) -> Option<(&'static str, usize)> {
    let c = *rest.first()?;
    let (base, _) = bare(c);
    let next = rest.get(1).map(|n| bare(*n));
    // An accent on the first vowel keeps two vowels apart.
    let joined = next.filter(|(_, apart)| !apart && base == c).map(|(n, _)| n);
    let pair = match (base, joined) {
        ('ο', Some('υ')) => Some("ou"),
        ('α' | 'ε' | 'η', Some('υ')) => {
            let after = rest.get(2).map(|n| bare(*n).0);
            let hard = after.is_none_or(|a| !a.is_alphabetic() || "θκξπσςτφχψ".contains(a));
            Some(match (base, hard) {
                ('α', false) => "av",
                ('α', true) => "af",
                ('ε', false) => "ev",
                ('ε', true) => "ef",
                (_, false) => "iv",
                (_, true) => "if",
            })
        }
        ('γ', Some('γ')) => Some("ng"),
        ('γ', Some('ξ')) => Some("nx"),
        ('γ', Some('χ')) => Some("nch"),
        ('μ', Some('π')) if !before => Some("b"),
        _ => None,
    };
    if let Some(pair) = pair {
        return Some((pair, 2));
    }
    let one = match base {
        'α' => "a",
        'β' => "v",
        'γ' => "g",
        'δ' => "d",
        'ε' => "e",
        'ζ' => "z",
        'η' | 'ι' => "i",
        'θ' => "th",
        'κ' => "k",
        'λ' => "l",
        'μ' => "m",
        'ν' => "n",
        'ξ' => "x",
        'ο' | 'ω' => "o",
        'π' => "p",
        'ρ' => "r",
        'σ' | 'ς' => "s",
        'τ' => "t",
        'υ' => "y",
        'φ' => "f",
        'χ' => "ch",
        'ψ' => "ps",
        _ => return None,
    };
    Some((one, 1))
}

/// Eastern Armenian as in passports. Some letters depend on their neighbours.
fn armenian(before: bool, rest: &[char]) -> Option<(&'static str, usize)> {
    let pair = match rest {
        ['ո', 'ւ', ..] => Some("u"),
        ['ե', 'ւ', ..] => Some(if before { "ev" } else { "yev" }),
        _ => None,
    };
    if let Some(pair) = pair {
        return Some((pair, 2));
    }
    let one = match rest.first()? {
        'ա' => "a",
        'բ' => "b",
        'գ' => "g",
        'դ' => "d",
        'ե' if !before => "ye",
        'ե' | 'է' => "e",
        'զ' => "z",
        'ը' | 'յ' => "y",
        'թ' | 'տ' => "t",
        'ժ' => "zh",
        'ի' => "i",
        'լ' => "l",
        'խ' => "kh",
        'ծ' | 'ց' => "ts",
        'կ' | 'ք' => "k",
        'հ' => "h",
        'ձ' => "dz",
        'ղ' => "gh",
        'ճ' | 'չ' => "ch",
        'մ' => "m",
        'ն' => "n",
        'շ' => "sh",
        'ո' if !before && rest.get(1) != Some(&'վ') => "vo",
        'ո' | 'օ' => "o",
        'պ' | 'փ' => "p",
        'ջ' => "j",
        'ռ' | 'ր' => "r",
        'ս' => "s",
        'վ' | 'ւ' => "v",
        'ֆ' => "f",
        _ => return None,
    };
    Some((one, 1))
}

/// Marks that are not seen, such as joiners and writing directions.
const fn unseen(c: char) -> bool {
    matches!(c, '\u{00AD}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
}

/// Whether every letter of the name could be turned into Latin. Others are only compared as they are.
pub(super) fn readable(name: &str) -> bool {
    split(name).iter().all(|w| w.is_ascii())
}

/// Splits a name into words. Keeps "L.L.C." and "O'Hara" together.
fn split(name: &str) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    let mut now = String::new();
    let mut letters = 0; // since the last dot, before Latin letters replace them
    let small: String = name.nfkc().flat_map(char::to_lowercase).nfc().collect();
    let small: Vec<char> = small.chars().filter(|c| !unseen(*c)).collect();
    let mut at = 0;
    while let Some(c) = small.get(at).copied() {
        let rest = small.get(at..).unwrap_or_default();
        at += 1;
        if c.is_alphanumeric() {
            letters += 1;
            let before = letters > 1;
            let some = latin(c).map(|l| (l, 1));
            match some
                .or_else(|| greek(before, rest))
                .or_else(|| armenian(before, rest))
            {
                Some((l, used)) => {
                    now.push_str(l);
                    letters += used - 1;
                    at += used - 1;
                }
                None => now.extend(
                    c.nfkd()
                        .filter(|c| !is_combining_mark(*c))
                        .flat_map(char::to_lowercase),
                ),
            }
            continue;
        }
        let joins = matches!(
            c,
            '\'' | '`' | '\u{2018}' | '\u{2019}' | '\u{02BC}' | '\u{02BB}' | '\u{02B9}'
        ) || is_combining_mark(c);
        if joins || (c == '.' && letters == 1) {
            if c == '.' {
                letters = 0;
            }
            continue;
        }
        letters = 0;
        if !now.is_empty() {
            all.push(std::mem::take(&mut now));
        }
    }
    if !now.is_empty() {
        all.push(now);
    }
    all
}

/// Phonetic key. Only used for comparison, never shown.
fn sound(plain: &str) -> String {
    // "CCC" and "KKK" are names, not initials.
    let mut letters = plain.chars();
    let first = letters.next();
    if plain.chars().nth(1).is_some() && letters.all(|c| Some(c) == first) {
        return plain.to_owned();
    }
    let mut s = plain.to_owned();
    // Greek has no letters for these sounds and writes two.
    for (from, to) in [("nt", "d"), ("gk", "g"), ("mp", "b")] {
        if let Some(rest) = s.strip_prefix(from) {
            s = format!("{to}{rest}");
            break;
        }
    }
    // Order matters. Upper case letters mark digraphs, so later steps skip them.
    for (from, to) in [
        ("shch", "S"),
        ("sch", "S"),
        ("sh", "S"),
        ("tch", "C"),
        ("ch", "C"),
        ("zh", "Z"),
        ("kh", "h"),
        ("ck", "k"),
        ("ph", "f"),
        ("tz", "ts"),
        ("x", "ks"),
        ("w", "v"),
        ("q", "k"),
        ("c", "k"),
        ("g", "h"),
        ("y", "i"),
        ("j", "i"),
        ("ou", "u"),
        ("oe", "o"),
        ("ue", "u"),
        ("ie", "e"),
        ("io", "o"),
        ("iu", "u"),
        ("ia", "a"),
    ] {
        if s.contains(from) {
            s = s.replace(from, to);
        }
    }
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii_digit() || !out.ends_with(c) {
            out.push(c);
        }
    }
    if out.len() > 4 && out.ends_with("of") {
        out.pop();
        out.push('v');
    }
    out
}

/// Key of the father's name in a patronymic: "Volodymyrovych", "Vladimirovna".
fn father(sound: &str, groups: &HashMap<String, usize>) -> Option<usize> {
    let ends = [("oviC", 1), ("eviC", 1), ("ovna", 2), ("evna", 2), ("ivna", 2)];
    let (stem, sex) = ends
        .iter()
        .find_map(|(end, sex)| Some((sound.strip_suffix(end)?, sex)))?;
    // Kept apart from the given name: "Vladimir" is not "Vladimirovich".
    Some(groups.get(stem)? + sex * GIVEN.len())
}

pub(super) fn words(name: &str) -> Vec<Word> {
    static GROUPS: OnceLock<HashMap<String, usize>> = OnceLock::new();
    static FORMS: OnceLock<HashSet<String>> = OnceLock::new();
    static BETWEEN: OnceLock<HashSet<String>> = OnceLock::new();
    let groups = GROUPS.get_or_init(|| {
        let all = GIVEN
            .iter()
            .enumerate()
            .flat_map(|(n, g)| sounds(g).map(move |s| (s, n)));
        all.collect()
    });
    let all = split(name).into_iter().filter(|p| !p.is_empty());
    all.map(|plain| {
        let sound = sound(&plain);
        Word {
            same_as: groups.get(&sound).copied().or_else(|| father(&sound, groups)),
            legal: has(LEGAL, &FORMS, &sound),
            little: has(LITTLE, &BETWEEN, &sound),
            sound,
            plain,
        }
    })
    .collect()
}

/// 0.0 (different) to 1.0 (same).
pub(super) fn alike(a: &Word, b: &Word) -> f64 {
    if a.plain == b.plain {
        return 1.0;
    }
    if a.sound == b.sound {
        return 0.98;
    }
    if a.same_as.is_some() && a.same_as == b.same_as {
        return 0.96;
    }
    let (x, y): (Vec<char>, Vec<char>) = (a.sound.chars().collect(), b.sound.chars().collect());
    if x.len() == 1 || y.len() == 1 {
        let letters = x.iter().chain(&y).all(|c| c.is_alphabetic());
        return if letters && x.first() == y.first() {
            INITIAL
        } else {
            0.0
        };
    }
    // Short words match too easily, and digits have to be exact.
    let digits = |s: &[char]| s.iter().any(char::is_ascii_digit);
    if x.len().min(y.len()) < 4 || x.len().abs_diff(y.len()) > 3 || digits(&x) || digits(&y) {
        return 0.0;
    }
    let s = jaro_winkler(&x, &y);
    if s >= LEAST { s } else { 0.0 }
}

/// Jaro-Winkler.
#[expect(clippy::cast_precision_loss, reason = "words are short")]
pub(super) fn jaro_winkler(a: &[char], b: &[char]) -> f64 {
    if a.is_empty() || b.is_empty() {
        return if a.len() == b.len() { 1.0 } else { 0.0 };
    }
    let reach = (a.len().max(b.len()) / 2).saturating_sub(1);
    let mut taken = vec![false; b.len()];
    let mut from_a = Vec::new();
    for (i, c) in a.iter().enumerate() {
        let near = i.saturating_sub(reach)..(i + reach + 1).min(b.len());
        if let Some(j) = near.into_iter().find(|j| !taken[*j] && b[*j] == *c) {
            taken[j] = true;
            from_a.push(*c);
        }
    }
    if from_a.is_empty() {
        return 0.0;
    }
    let from_b = b.iter().zip(&taken).filter(|(_, t)| **t).map(|(c, _)| c);
    let moved = from_a.iter().zip(from_b).filter(|(x, y)| x != y).count();
    let m = from_a.len() as f64;
    let half = (moved / 2) as f64;
    let jaro = (m / a.len() as f64 + m / b.len() as f64 + (m - half) / m) / 3.0;
    let start = a.iter().zip(b).take(4).take_while(|(x, y)| x == y).count() as f64;
    (start * 0.1).mul_add(1.0 - jaro, jaro)
}
