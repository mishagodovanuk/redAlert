//! Site checks: does an account with this name exist?
//!
//! Many sites respond the same for every name or show a captcha. Every hit is therefore verified with a
//! second request for a random name.

use crate::{
    change::pattern,
    format,
    http::{Filled, HttpRunner, Meaning, failed, fill},
    mapping,
    template::{Vars, address},
};
use osint_engine::{Context, Http, HttpReply, Pending, Reply, Runner, SourceError};
use osint_model::{Entity, Problem, SiteRules, SourceRecord};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fmt::Write as _,
    hash::{BuildHasher, RandomState},
    sync::Arc,
};
use tokio::task::spawn_blocking;

/// Characters of a page kept as evidence. The profile data is near the top.
const KEPT: usize = 64 << 10;
/// Captcha and bot protection phrases. Such a page tells nothing about the account.
const RIDDLES: &[&str] = &[
    "<span id=\"challenge-error-text\">",
    "<title>just a moment...</title>",
    "<h1>just a moment...</h1>",
    "<title>client challenge</title>",
    "<title>security verification</title>",
    "<title>attention required!",
    "window.pow_challenge_data=",
    "/validate-captcha",
    "oncaptchascriptloaded()",
    "name=\"jsc_token\"",
];
/// Id of the verification request in a test.
const NOBODY: &str = "nobody";

pub(crate) struct SiteRunner {
    web: HttpRunner,
    record: Arc<SourceRecord>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Says {
    Found,
    Missing,
    Blocked,
    /// Matches neither the "found" nor the "not found" rule.
    Unclear,
}

#[derive(Debug, Default)]
pub(crate) struct Texts {
    found: Vec<String>,
    missing: Vec<String>,
    blocked: Vec<String>,
}

impl Texts {
    pub fn of(rules: &SiteRules, vars: &Vars) -> Option<Self> {
        let fill = |all: &[String]| -> Option<Vec<String>> {
            all.iter().map(|t| Some(vars.plain(t)?.to_lowercase())).collect()
        };
        Some(Self {
            found: fill(&rules.found_texts)?,
            missing: fill(&rules.missing_texts)?,
            blocked: fill(&rules.blocked_texts)?,
        })
    }

    pub fn judge(&self, page: &str) -> Says {
        let page = page.to_lowercase();
        let any = |all: &[String]| all.iter().any(|t| page.contains(t.as_str()));
        if RIDDLES.iter().any(|r| page.contains(r)) || any(&self.blocked) {
            Says::Blocked
        } else if any(&self.missing) {
            Says::Missing
        } else if self.found.is_empty() || any(&self.found) {
            Says::Found
        } else if self.missing.is_empty() {
            Says::Missing
        } else {
            Says::Unclear
        }
    }
}

/// Random name that is unlikely to exist. `None` if none fits the pattern.
pub(crate) fn made_up(rule: Option<&str>) -> Option<String> {
    const LETTERS: &[u8] = b"bcdfghjkmnpqrstvwxz";
    const BOTH: &[u8] = b"bcdfghjkmnpqrstvwxz23456789";
    let rule = rule.map(pattern);
    let pick = |from: &[u8], len: usize| -> String {
        let one = |i| {
            let n = RandomState::new().hash_one(i) % from.len() as u64;
            usize::try_from(n).ok().and_then(|n| from.get(n)).copied()
        };
        (0..len).filter_map(one).map(char::from).collect()
    };
    // Shorter names could be taken.
    [12, 10, 16, 8, 20, 24, 32].into_iter().find_map(|len| {
        let half = || pick(LETTERS, len / 2);
        [
            pick(LETTERS, len),
            pick(LETTERS, 1) + &pick(BOTH, len - 1),
            half() + "_" + &half(),
            half() + "-" + &half(),
            half() + "." + &half(),
            pick(LETTERS, 1).to_uppercase() + &pick(LETTERS, len - 1),
            pick(LETTERS, len).to_uppercase(),
        ]
        .into_iter()
        .find(|n| match &rule {
            None => true,
            Some(p) => p.as_ref().is_some_and(|p| p.is_match(n)),
        })
    })
}

impl SiteRunner {
    pub fn new(http: Arc<dyn Http>, record: Arc<SourceRecord>) -> Self {
        Self {
            web: HttpRunner::new(http, Arc::clone(&record)),
            record,
        }
    }

    async fn look_up(&self, input: &Entity, context: &Context) -> Result<(), SourceError> {
        let rules = self.record.site.as_ref().ok_or(Problem::NotAccepted)?;
        let q = self.record.requests.first().ok_or(Problem::NotAccepted)?;
        let vars = Vars::of(&self.record.input, input, context.params())?;
        let page = address(&rules.page, &vars)?;
        // Without a name for verification the result would be worthless, so skip the site.
        let pattern = self.record.input.pattern.as_deref();
        let nobody = rules.nobody.clone().or_else(|| made_up(pattern));
        let nobody = nobody.ok_or_else(|| SourceError::with(Problem::NotAccepted, "site.nobody"))?;
        let local = context.local_addresses().await;

        let (mut seen, reply) = self.visit(rules, fill(q, &vars)?, &vars, context, &local).await?;
        if seen["found"] != true {
            return Ok(());
        }
        let other = vars.about(&self.record.input, &nobody);
        let mut request = fill(q, &other)?;
        NOBODY.clone_into(&mut request.id);
        let (control, _) = self.visit(rules, request, &other, context, &local).await?;
        if control["found"] == true {
            return Err(SourceError::with(Problem::FindsAnything, nobody));
        }

        // Evidence text: the result and how it was verified.
        if let Some(seen) = seen.as_object_mut() {
            seen.insert("name".to_owned(), vars.value().into());
            seen.insert("page".to_owned(), page.into());
            seen.insert("site".to_owned(), self.record.name.clone().into());
            seen.insert("not_found".to_owned(), nobody.into());
        }
        let reply = Reply {
            body: seen.to_string().into_bytes().into(),
            fetched_at: reply.fetched_at,
        };
        let (record, input, source) = (
            Arc::clone(&self.record),
            input.clone(),
            context.source_id().to_owned(),
        );
        let id = q.id.clone();
        let read = move || {
            let found = mapping::read(&record.mapping, &id, &seen, &input, &vars, &source);
            (found, seen)
        };
        let (found, seen) = spawn_blocking(read).await.map_err(|_| Problem::BadReply)?;
        context.show_data(&q.id, || format::sample(&seen, &mut 1000));
        let read = found.ok_or_else(|| SourceError::with(Problem::BadReply, "mapping"))?;
        context.found(read.found, Some(&reply)).await
    }

    /// Checks a single name.
    async fn visit(
        &self,
        rules: &SiteRules,
        request: Filled,
        vars: &Vars,
        context: &Context,
        local: &[String],
    ) -> Result<(Value, Reply), SourceError> {
        let texts = Texts::of(rules, vars).ok_or(Problem::NotAccepted)?;
        let texts = Arc::new(texts);
        let ask = || async {
            let meaning = |r: &HttpReply, key| self.meaning(rules, r, key);
            let got = self.web.exchange(&request, context, local, meaning).await?;
            let texts = Arc::clone(&texts);
            // Search off the async threads, pages can be large.
            let read = move || {
                let page = format::decode(&got.reply.body, true);
                let says = texts.judge(&page);
                let says = if got.nothing && says != Says::Blocked {
                    Says::Missing
                } else {
                    says
                };
                let answer = report(&got.address, &got.reply, &page, says == Says::Found);
                (says, answer)
            };
            let (says, answer) = spawn_blocking(read).await.map_err(|_| Problem::BadReply)?;
            match says {
                Says::Found | Says::Missing => Ok(answer.to_string().into_bytes()),
                Says::Blocked => Err(SourceError::with(Problem::Refused, "captcha")),
                Says::Unclear => Err(SourceError::with(Problem::BadReply, "site.found_texts")),
            }
        };
        let reply = context.fetch(&request.key(), ask).await?;
        let seen = serde_json::from_slice(&reply.body)
            .map_err(|_| SourceError::with(Problem::BadReply, request.id.clone()))?;
        Ok((seen, reply))
    }

    fn meaning(&self, rules: &SiteRules, r: &HttpReply, has_key: bool) -> Meaning {
        let codes = &self.record.response;
        // Rules of the record first, since some sites use status codes differently.
        if codes.nothing_found.contains(&r.status) {
            return Meaning::Nothing;
        }
        if codes.rate_limited.contains(&r.status) {
            return failed(r, Problem::RateLimited);
        }
        if codes.bad_key.contains(&r.status) && has_key {
            return failed(r, Problem::BadKey);
        }
        match (r.status, &r.location) {
            (404 | 410, _) => Meaning::Nothing,
            (200..=299, _) => Meaning::Answer,
            (301 | 302 | 303 | 307 | 308, Some(_)) if rules.moved_is_missing => Meaning::Nothing,
            (301 | 302 | 303 | 307 | 308, Some(to)) => Meaning::Elsewhere(to.clone()),
            (408 | 500..=599, _) => failed(r, Problem::Unavailable),
            // An error status says nothing about the account.
            _ => failed(r, Problem::Refused),
        }
    }
}

/// Stored evidence. The hash covers the full page, even if only its start is kept.
fn report(address: &str, r: &HttpReply, page: &str, found: bool) -> Value {
    let mut out = json!({ "address": address, "status": r.status, "found": found });
    if found && let Some(out) = out.as_object_mut() {
        let mut hash = String::new();
        for b in Sha256::digest(&r.body) {
            let _ = write!(hash, "{b:02x}");
        }
        out.insert("size".to_owned(), r.body.len().into());
        out.insert("sha256".to_owned(), hash.into());
        out.insert(
            "text".to_owned(),
            page.chars().take(KEPT).collect::<String>().into(),
        );
    }
    out
}

impl Runner for SiteRunner {
    fn run<'a>(&'a self, input: &'a Entity, context: &'a Context) -> Pending<'a, Result<(), SourceError>> {
        Box::pin(self.look_up(input, context))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed test should stop")]
    use super::*;
    use proptest::prelude::*;

    fn texts(found: &[&str], missing: &[&str]) -> Texts {
        let own = |all: &[&str]| all.iter().map(|s| (*s).to_owned()).collect();
        Texts {
            found: own(found),
            missing: own(missing),
            blocked: own(&["not from here"]),
        }
    }

    #[test]
    fn a_page_is_judged_by_its_texts() {
        let status_only = texts(&[], &[]);
        assert_eq!(status_only.judge("anything"), Says::Found);
        let missing = texts(&[], &["no such user"]);
        assert_eq!(missing.judge("<h1>No such USER</h1>"), Says::Missing);
        assert_eq!(missing.judge("<h1>olena</h1>"), Says::Found);
        let found = texts(&["joined in"], &[]);
        assert_eq!(found.judge("Joined in 2020"), Says::Found);
        assert_eq!(found.judge("Welcome"), Says::Missing);
        let both = texts(&["joined in"], &["no such user"]);
        assert_eq!(both.judge("Welcome"), Says::Unclear, "a new design says nothing");
        assert_eq!(both.judge("no such user, joined in"), Says::Missing);
        assert_eq!(both.judge("Not from here. No such user."), Says::Blocked);
    }

    #[test]
    fn a_riddle_is_never_an_answer() {
        for r in RIDDLES {
            assert_eq!(*r, r.to_lowercase(), "it could never be found");
            assert_eq!(texts(&[], &[]).judge(&r.to_uppercase()), Says::Blocked);
        }
    }

    #[test]
    fn a_made_up_name_fits_the_usual_rules() {
        for rule in [
            r"^[a-z][a-z0-9_]{3,15}$",
            r"^[^.]*?$",
            r"\w+_\w+",
            r"^[A-Z][a-z]+$",
            r"^.+-[A-Za-z0-9]+$",
            r"^[a-zA-Z0-9]{4,8}$",
            r"^[\w@-]+?$",
            r"^.{20,40}$",
        ] {
            let name = made_up(Some(rule)).unwrap();
            assert!(
                pattern(rule).unwrap().is_match(&name) && name.len() >= 8,
                "{name}"
            );
        }
        assert_ne!(made_up(None), made_up(None));
        for none in [r"^\d+$", r"^.{1,5}$", "("] {
            assert_eq!(made_up(Some(none)), None, "{none}");
        }
    }

    proptest! {
        #[test]
        fn a_missing_text_always_wins(page in "\\PC{0,40}", end in "\\PC{0,40}") {
            let t = texts(&["joined in"], &["no such user"]);
            let says = t.judge(&format!("{page}No such user{end}"));
            prop_assert!(says == Says::Missing || says == Says::Blocked);
        }
    }
}
