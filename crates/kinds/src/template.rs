//! Placeholders like `{{input.value}}`. Values are encoded for the place they are inserted in.

use crate::change;
use osint_engine::SourceError;
use osint_model::{Entity, Problem, SourceInput};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use regex::Regex;
use std::{borrow::Cow, collections::BTreeMap};

/// Characters that could end a URL component or start another one.
pub(crate) const IN_ADDRESS: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~')
    .remove(b':');

/// Server from a bootstrap lookup. An address, so it isn't encoded.
pub(crate) const SERVER: &str = "server";
/// Page number or cursor.
pub(crate) const PAGE: &str = "page";

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Part<'a> {
    Text(&'a str),
    Place(&'a str),
}

/// Parses a template. `None` for an unclosed or empty placeholder.
pub(crate) fn parts(template: &str) -> Option<Vec<Part<'_>>> {
    let mut out = Vec::new();
    let mut rest = template;
    while let Some((before, after)) = rest.split_once("{{") {
        let (name, after) = after.split_once("}}")?;
        let name = name.trim();
        if name.is_empty() || name.contains(['{', '}']) {
            return None;
        }
        if !before.is_empty() {
            out.push(Part::Text(before));
        }
        out.push(Part::Place(name));
        rest = after;
    }
    if !rest.is_empty() {
        out.push(Part::Text(rest));
    }
    Some(out)
}

/// Host of a template as `https://host`, including placeholders.
pub(crate) fn host(template: &str) -> String {
    let (scheme, rest) = template.split_once("://").unwrap_or(("", template));
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    // `{{server}}` ends with "/", so the rest is the path.
    let host = rest[..end]
        .split_inclusive("}}")
        .next()
        .filter(|p| p.contains(SERVER) && scheme.is_empty());
    let host = host.unwrap_or(&rest[..end]);
    if scheme.is_empty() {
        host.to_owned()
    } else {
        format!("{scheme}://{host}")
    }
}

/// Placeholder values of a lookup.
#[derive(Debug, Clone, Default)]
pub(crate) struct Vars {
    texts: BTreeMap<String, String>,
    made: BTreeMap<String, Vec<Entity>>,
    /// Entry of the register that is looked up. In replies it means the input.
    asked: Option<Entity>,
}

/// Reserved names.
pub(crate) const OWN_NAMES: &[&str] = &["value", "number"];

/// Named groups, as `input.name`.
fn groups(pattern: &Regex, value: &str) -> Vec<(String, String)> {
    let Some(found) = pattern.captures(value) else {
        return Vec::new();
    };
    let names = pattern.capture_names().flatten();
    names
        .filter(|n| !OWN_NAMES.contains(n))
        .filter_map(|n| Some((format!("input.{n}"), found.name(n)?.as_str().to_owned())))
        .collect()
}

impl Vars {
    /// Prepares the input and the parameters.
    pub fn of(
        rules: &SourceInput,
        input: &Entity,
        params: &BTreeMap<String, String>,
    ) -> Result<Self, SourceError> {
        let refuse = |what: &str| SourceError::with(Problem::NotAccepted, what);
        let named = input.kind().needs_identity();
        let text = if named { input.display() } else { input.value() };
        let changed = change::apply(&rules.change, vec![text.to_owned()]);
        let value = changed
            .into_iter()
            .find(|v| !v.is_empty())
            .ok_or_else(|| refuse("input"))?;
        let mut vars = BTreeMap::new();
        if let Some(p) = &rules.pattern {
            let p = Regex::new(p).ok().filter(|p| p.is_match(&value));
            let p = p.ok_or_else(|| refuse("input.pattern"))?;
            vars.extend(groups(&p, &value));
        }
        vars.insert("input.value".to_owned(), value);
        let number = input
            .value()
            .split_once(':')
            .filter(|(r, _)| named && !r.starts_with('?'));
        if let Some((_, number)) = number {
            vars.insert("input.number".to_owned(), number.to_owned());
        }
        if let Some(unknown) = params.keys().find(|k| !rules.params.contains_key(*k)) {
            return Err(refuse(unknown));
        }
        for (k, v) in rules.params.iter().chain(params) {
            vars.insert(format!("param.{k}"), v.clone());
        }
        Ok(Self {
            texts: vars,
            made: BTreeMap::new(),
            asked: None,
        })
    }

    pub fn set(&mut self, name: String, value: String) {
        self.texts.insert(name, value);
    }

    pub fn ask_with(&mut self, entry: &Entity, number: &str) {
        self.set("input.number".to_owned(), number.to_owned());
        self.asked = Some(entry.clone());
    }

    pub fn is_asked(&self, e: &Entity) -> bool {
        self.asked
            .as_ref()
            .is_some_and(|a| a.kind() == e.kind() && a.value() == e.value())
    }

    /// Same lookup with another input. Drops everything derived from the first one.
    pub fn about(&self, rules: &SourceInput, value: &str) -> Self {
        let mut texts = self.texts.clone();
        texts.retain(|name, _| !name.starts_with("input."));
        let pattern = rules.pattern.as_deref().and_then(|p| Regex::new(p).ok());
        texts.extend(pattern.iter().flat_map(|p| groups(p, value)));
        texts.insert("input.value".to_owned(), value.to_owned());
        Self {
            texts,
            made: BTreeMap::new(),
            asked: None,
        }
    }

    pub fn keep_made(&mut self, made: BTreeMap<String, Vec<Entity>>) {
        self.made.extend(made);
    }

    pub fn made(&self, id: &str) -> &[Entity] {
        self.made.get(id).map(Vec::as_slice).unwrap_or_default()
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.texts.get(name).map(String::as_str)
    }

    pub fn value(&self) -> &str {
        self.get("input.value").unwrap_or_default()
    }

    /// Fills a template. `None` if a placeholder has no value, e.g. because an earlier request didn't return
    /// it.
    pub fn fill<'v>(&'v self, template: &str, encode: impl Fn(&'v str) -> Cow<'v, str>) -> Option<String> {
        let mut out = String::with_capacity(template.len());
        for part in parts(template)? {
            match part {
                Part::Text(t) => out.push_str(t),
                Part::Place(SERVER) => out.push_str(self.get(SERVER)?),
                Part::Place(p) => out.push_str(&encode(self.get(p)?)),
            }
        }
        Some(out)
    }

    /// Without encoding, for places that get encoded as a whole.
    pub fn plain(&self, template: &str) -> Option<String> {
        self.fill(template, Cow::Borrowed)
    }
}

/// Fills a URL. Values can't leave their component.
pub(crate) fn address(template: &str, vars: &Vars) -> Result<String, SourceError> {
    let missing = || SourceError::with(Problem::NotAccepted, "url");
    // "." and ".." as path segments would change the path even when encoded.
    let dots = parts(template).unwrap_or_default().iter().any(
        |p| matches!(p, Part::Place(name) if *name != SERVER && matches!(vars.get(name), Some("." | ".."))),
    );
    if dots {
        return Err(missing());
    }
    let text = vars
        .fill(template, |v| utf8_percent_encode(v, IN_ADDRESS).into())
        .ok_or_else(missing)?;
    let url = url::Url::parse(&text).map_err(|_| missing())?;
    let ok = matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none();
    if ok { Ok(url.into()) } else { Err(missing()) }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed test should stop")]
    use super::*;
    use proptest::prelude::*;

    fn vars(value: &str) -> Vars {
        let mut vars = Vars::default();
        vars.set("input.value".to_owned(), value.to_owned());
        vars
    }

    #[test]
    fn templates_are_split() {
        assert_eq!(
            parts("a{{ b }}c"),
            Some(vec![Part::Text("a"), Part::Place("b"), Part::Text("c")])
        );
        assert_eq!(parts(""), Some(vec![]));
        for bad in ["{{", "a{{b", "{{}}", "{{a{{b}}"] {
            assert_eq!(parts(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_host_of_a_template_is_shown_with_its_placeholders() {
        assert_eq!(host("https://a.example/x/{{input.value}}"), "https://a.example");
        assert_eq!(
            host("https://{{input.value}}.a.example:8080?q"),
            "https://{{input.value}}.a.example:8080"
        );
        assert_eq!(host("{{server}}domain/{{input.value}}"), "{{server}}");
    }

    #[test]
    fn parts_of_a_value_get_a_name() {
        let rules = SourceInput {
            types: vec![osint_model::EntityType::USERNAME],
            pattern: Some("^(?P<name>[a-z]+)(?:@(?P<host>[a-z.]+))?$".to_owned()),
            change: Vec::new(),
            numbers: BTreeMap::new(),
            params: BTreeMap::new(),
        };
        let of = |text: &str| {
            let input = Entity::new(osint_model::EntityType::USERNAME, text).unwrap();
            Vars::of(&rules, &input, &BTreeMap::new()).unwrap()
        };
        let place = "https://{{input.host}}/{{input.name}}";
        let both = of("olena@guild.example");
        assert_eq!(address(place, &both).unwrap(), "https://guild.example/olena");
        assert!(
            address(place, &of("olena")).is_err(),
            "a part that is missing is no value"
        );
        // No leftovers of the previous input.
        let other = both.about(&rules, "nobody");
        assert_eq!(
            (other.get("input.name"), other.get("input.host")),
            (Some("nobody"), None)
        );
    }

    #[test]
    fn dots_cannot_lead_to_another_page() {
        for bad in [".", ".."] {
            assert!(address("https://a.example/user/{{input.value}}/x", &vars(bad)).is_err());
        }
    }

    proptest! {
        /// Scheme, host, port and number of path segments never change.
        #[test]
        fn a_value_stays_in_its_place(value in "\\PC{1,40}|[a-z./?#@:%\\\\]{1,20}") {
            let made = address("https://api.example:444/v1/{{input.value}}/x?q={{input.value}}#e", &vars(&value));
            if let Ok(url) = made {
                let url = url::Url::parse(&url).unwrap();
                prop_assert_eq!(url.host_str(), Some("api.example"));
                prop_assert_eq!(url.port(), Some(444));
                prop_assert_eq!(url.path_segments().unwrap().count(), 3);
                let (name, got) = url.query_pairs().next().unwrap();
                prop_assert_eq!((name.as_ref(), url.query_pairs().count()), ("q", 1));
                // Percent signs must be encoded, and "+" would be decoded as a space.
                prop_assert_eq!(got.as_ref(), value.as_str());
            }
        }

        /// A value in the host can only add subdomains.
        #[test]
        fn a_value_cannot_choose_the_host(value in "[a-z0-9./?#@:%\\\\ -]{1,30}") {
            if let Ok(url) = address("https://{{input.value}}.fixed.example/", &vars(&value)) {
                let url = url::Url::parse(&url).unwrap();
                prop_assert!(url.host_str().unwrap().ends_with(".fixed.example"), "{}", url);
            }
        }
    }
}
