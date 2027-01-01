//! Offline phone number parsing.
//!
//! Follows the algorithm of libphonenumber, which the numbering plans come from (`tools/make-phones.mjs`).

use crate::{mapping, template::Vars};
use osint_engine::{Context, Pending, Runner, SourceError};
use osint_model::{Entity, Problem, SourceRecord};
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    sync::{Arc, LazyLock, OnceLock},
};

/// (type, possible lengths, pattern)
type Kind = (String, Vec<usize>, String);

/// Numbering plan of a country or a global service.
#[derive(Debug, Deserialize)]
struct Plan {
    code: String,
    #[serde(default)]
    country: Option<String>,
    /// Leading digits, for countries sharing a calling code.
    #[serde(default)]
    starts: Option<String>,
    abroad: String,
    /// National (trunk) prefix, not part of the number.
    #[serde(default)]
    trunk: Option<String>,
    /// Replacement for the trunk prefix, if any.
    #[serde(default)]
    becomes: Option<String>,
    any: String,
    types: Vec<Kind>,
    #[serde(skip)]
    ready: OnceLock<Patterns>,
}

/// Compiled on demand, there are more than a thousand patterns.
#[derive(Debug)]
struct Patterns {
    starts: Option<Regex>,
    abroad: Option<Regex>,
    trunk: Option<Regex>,
    any: Option<Regex>,
    types: Vec<Option<Regex>>,
}

#[derive(Default, Deserialize)]
struct File {
    plans: Vec<Plan>,
}

/// Sorted by calling code, main country first.
static PLANS: LazyLock<Vec<Plan>> = LazyLock::new(|| {
    let file: File = serde_json::from_str(include_str!("../data/phones.json")).unwrap_or_default();
    file.plans
});

const FIXED: &str = "fixed_line";
const MOBILE: &str = "mobile";
const EITHER: &str = "fixed_or_mobile";
/// Not a valid number in this country.
const NONE: &str = "not_in_use";

impl Plan {
    fn ready(&self) -> &Patterns {
        let start = |p: &String| Regex::new(&format!("^(?:{p})")).ok();
        let whole = |p: &String| Regex::new(&format!("^(?:{p})$")).ok();
        self.ready.get_or_init(|| Patterns {
            starts: self.starts.as_ref().and_then(start),
            abroad: start(&self.abroad),
            trunk: self.trunk.as_ref().and_then(start),
            any: whole(&self.any),
            types: self.types.iter().map(|(_, _, p)| whole(p)).collect(),
        })
    }

    fn fits(&self, national: &str) -> bool {
        self.ready().any.as_ref().is_some_and(|p| p.is_match(national))
    }

    fn type_of(&self, national: &str) -> Option<&str> {
        if !self.fits(national) {
            return None;
        }
        let is = |i: usize| {
            self.types[i].1.contains(&national.len())
                && self.ready().types[i]
                    .as_ref()
                    .is_some_and(|p| p.is_match(national))
        };
        let first = (0..self.types.len()).find(|i| is(*i))?;
        let name = self.types[first].0.as_str();
        let also_mobile =
            name == FIXED && (first + 1..self.types.len()).any(|i| self.types[i].0 == MOBILE && is(i));
        Some(if also_mobile { EITHER } else { name })
    }

    /// Strips the trunk prefix if the rest is still a valid number.
    fn without_trunk<'a>(&self, national: &'a str) -> Cow<'a, str> {
        let found = self.ready().trunk.as_ref().and_then(|p| p.captures(national));
        let Some(found) = found else {
            return national.into();
        };
        let rest = &national[found.get(0).map_or(0, |m| m.end())..];
        let last = found.get(found.len() - 1).filter(|_| found.len() > 1);
        let short = match (&self.becomes, last) {
            (Some(b), Some(_)) => {
                let mut s = String::new();
                found.expand(b, &mut s);
                Cow::Owned(s + rest)
            }
            _ => rest.into(),
        };
        if self.fits(&short) { short } else { national.into() }
    }
}

pub(crate) fn knows(country: &str) -> bool {
    at_home(country).is_some()
}

fn at_home(country: &str) -> Option<&'static Plan> {
    PLANS.iter().find(|p| p.country.as_deref() == Some(country))
}

/// Countries of a calling code and the rest of the number. Calling codes are prefix-free.
fn by_code(digits: &str) -> Option<(Vec<&'static Plan>, &str)> {
    (1..=3).find_map(|n| {
        let (code, national) = digits.split_at_checked(n)?;
        let all: Vec<_> = PLANS.iter().filter(|p| p.code == code).collect();
        (!all.is_empty()).then_some((all, national))
    })
}

/// Parses digits with an optional `+`. Without it, the number is assumed to be dialled in `home`, and the
/// result is marked as an assumption.
pub(crate) fn read(value: &str, home: Option<&str>) -> Result<Value, SourceError> {
    let written = value.strip_prefix('+');
    let abroad = |digits: &'_ str| digits.strip_prefix("00").map(str::len);
    let home = home.and_then(at_home);
    let (plans, national) = match (written, home) {
        (Some(digits), _) => by_code(digits).unwrap_or_default(),
        (None, None) => {
            let rest = abroad(value).ok_or(Problem::NeedsCountry)?;
            by_code(&value[value.len() - rest..]).unwrap_or_default()
        }
        (None, Some(home)) => {
            let out = home.ready().abroad.as_ref().and_then(|p| p.find(value));
            let from_out = out.and_then(|m| by_code(&value[m.end()..]));
            // Missing plus. Only tried if nothing else matches.
            let bare = || {
                let rest = value.strip_prefix(home.code.as_str())?;
                (!home.fits(value) && home.fits(&home.without_trunk(rest))).then(|| by_code(value))?
            };
            match from_out.or_else(bare) {
                Some(found) => found,
                None => (same_code(home), value),
            }
        }
    };
    let Some(main) = plans.first() else {
        return Ok(json!({ "type": NONE, "assumed": written.is_none() }));
    };
    let national = home
        .filter(|h| written.is_none() && h.code == main.code)
        .unwrap_or(main)
        .without_trunk(national);
    let alone = plans.len() == 1;
    let plan = plans.iter().find(|p| match &p.ready().starts {
        _ if alone => true,
        Some(s) => s.is_match(&national),
        None => p.type_of(&national).is_some(),
    });
    let full = format!("+{}{national}", main.code);
    let kind = plan.and_then(|p| p.type_of(&national)).unwrap_or(NONE);
    let country = plan.and_then(|p| p.country.as_ref());
    // Countries with the same calling code may share numbers, e.g. toll-free ones.
    let also: Vec<&String> = plans
        .iter()
        .filter(|p| p.type_of(&national).is_some())
        .filter_map(|p| p.country.as_ref().filter(|c| Some(*c) != country))
        .collect();
    let other = (full != value && kind != NONE).then_some(&full);
    Ok(json!({
        "number": full,
        "other": other,
        "calling_code": format!("+{}", main.code),
        "country": country,
        "also": also,
        "type": kind,
        "assumed": written.is_none(),
    }))
}

/// All plans with the same calling code, main country first.
fn same_code(home: &Plan) -> Vec<&'static Plan> {
    PLANS.iter().filter(|p| p.code == home.code).collect()
}

pub(crate) struct PhoneRunner {
    record: Arc<SourceRecord>,
}

impl PhoneRunner {
    pub fn new(record: Arc<SourceRecord>) -> Self {
        Self { record }
    }

    async fn look_up(&self, input: &Entity, context: &Context) -> Result<(), SourceError> {
        const NAME: &str = "number";
        let vars = Vars::of(&self.record.input, input, context.params())?;
        let home = self.record.phone.as_ref().and_then(|p| p.country.as_deref());
        let rows = json!([read(vars.value(), home)?]);
        // Returned as a reply, so it is stored as evidence like any other.
        let reply = context
            .fetch(NAME, || async { Ok(rows.to_string().into_bytes()) })
            .await?;
        context.show(NAME, vars.value(), None, &reply.body);
        context.show_data(NAME, || rows.clone());
        let read = mapping::read(
            &self.record.mapping,
            NAME,
            &rows,
            input,
            &vars,
            context.source_id(),
        )
        .ok_or_else(|| SourceError::with(Problem::BadReply, "mapping"))?;
        context.found(read.found, Some(&reply)).await
    }
}

impl Runner for PhoneRunner {
    fn run<'a>(&'a self, input: &'a Entity, context: &'a Context) -> Pending<'a, Result<(), SourceError>> {
        Box::pin(self.look_up(input, context))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn told(value: &str, home: Option<&str>) -> (String, String, String, bool) {
        let v = read(value, home).unwrap();
        let text = |k: &str| v[k].as_str().unwrap_or("-").to_owned();
        (
            text("number"),
            text("country"),
            text("type"),
            v["assumed"] == true,
        )
    }

    #[test]
    fn every_pattern_works() {
        assert!(PLANS.len() > 240);
        for p in PLANS.iter() {
            let r = p.ready();
            assert_eq!(p.starts.is_some(), r.starts.is_some(), "{p:?}");
            assert_eq!(p.trunk.is_some(), r.trunk.is_some(), "{p:?}");
            assert!(r.abroad.is_some() && r.any.is_some(), "{p:?}");
            assert!(
                !r.types.is_empty() && r.types.iter().all(Option::is_some),
                "{p:?}"
            );
        }
        let codes: std::collections::BTreeSet<&str> = PLANS.iter().map(|p| p.code.as_str()).collect();
        for a in &codes {
            assert!(!codes.iter().any(|b| a != b && b.starts_with(a)), "{a}");
        }
    }

    /// The metadata has an example for every type and country.
    #[test]
    fn the_official_examples_are_recognised() {
        let file = std::fs::read_to_string("../../fixtures/phones.json").unwrap();
        let all: Vec<(String, Option<String>, String)> = serde_json::from_str(&file).unwrap();
        assert!(all.len() > 1000);
        let wrong: Vec<String> = all
            .iter()
            .filter_map(|(number, country, kind)| {
                let v = read(number, None).unwrap();
                let either = v["type"] == EITHER && [FIXED, MOBILE].contains(&kind.as_str());
                let ok = v["number"] == **number
                    && (v["country"].as_str() == country.as_deref()
                        || v["also"].as_array().unwrap().contains(&json!(country)))
                    && (v["type"] == **kind || either);
                (!ok).then(|| format!("{number} {country:?} {kind}: {v}"))
            })
            .collect();
        assert!(wrong.is_empty(), "{} wrong\n{}", wrong.len(), wrong.join("\n"));
    }

    #[test]
    fn numbers_are_read_as_people_write_them() {
        let cases = [
            ("+380441234567", None, "+380441234567", "UA", FIXED, false),
            // Trunk prefix.
            ("+4402079460000", None, "+442079460000", "GB", FIXED, false),
            // In Italy the leading zero is part of the number.
            ("+390612345678", None, "+390612345678", "IT", FIXED, false),
            ("00380501234567", None, "+380501234567", "UA", MOBILE, true),
            ("0441234567", Some("UA"), "+380441234567", "UA", FIXED, true),
            ("441234567", Some("UA"), "+380441234567", "UA", FIXED, true),
            ("380441234567", Some("UA"), "+380441234567", "UA", FIXED, true),
            ("0044207946000", Some("UA"), "+44207946000", "-", NONE, true),
            ("011380501234567", Some("US"), "+380501234567", "UA", MOBILE, true),
            ("2015550123", Some("US"), "+12015550123", "US", EITHER, true),
            // Shared calling code.
            ("+12042345678", None, "+12042345678", "CA", EITHER, false),
            ("+77710009998", None, "+77710009998", "KZ", MOBILE, false),
            ("+80012345678", None, "+80012345678", "-", "toll_free", false),
            ("+38044", None, "+38044", "UA", NONE, false),
            ("+99912345678", None, "-", "-", NONE, false),
        ];
        for (value, home, number, country, kind, assumed) in cases {
            let expected = (number.to_owned(), country.to_owned(), kind.to_owned(), assumed);
            assert_eq!(told(value, home), expected, "{value} {home:?}");
        }
        assert_eq!(read("+380441234567", None).unwrap()["also"], json!([]));
        let free = read("+18002345678", None).unwrap();
        assert!(free["country"] == "US" && free["also"].as_array().unwrap().contains(&json!("CA")));
        let e = read("0441234567", None).unwrap_err();
        assert_eq!(e.problem, Problem::NeedsCountry);
    }

    proptest! {
        #[test]
        fn a_full_number_stays_as_it_is(
            digits in "[0-9]{5,15}", plus in any::<bool>(), at in 0..400_usize, near in any::<bool>(),
        ) {
            let plan = &PLANS[at % PLANS.len()];
            let digits = if near { format!("{}{digits}", plan.code) } else { digits };
            let value = if plus { format!("+{digits}") } else { digits };
            if let Ok(v) = read(&value, plan.country.as_deref()) {
                prop_assert_eq!(v["assumed"].as_bool(), Some(!plus));
                if v["type"] != NONE {
                    let number = v["number"].as_str().unwrap();
                    let again = read(number, None).unwrap();
                    prop_assert_eq!((&again["country"], &again["type"]), (&v["country"], &v["type"]));
                    prop_assert!(again["other"].is_null(), "{}", again);
                }
            }
        }
    }
}
