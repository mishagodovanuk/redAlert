//! Script sources. The script writes one JSON message per line.
//!
//! The protocol is documented in `docs/scripts.md`. Process control lives in `osint-plugins`.

use crate::{mapping::Nameless, scrub::Scrub, template::Vars};
use osint_engine::{Context, Pending, Reply, Runner, ScriptJob, Secret, SourceError, date};
use osint_model::{
    Confidence, Entity, EntityType, Finding, Found, Identity, Period, Problem, Property, Share, SourceRecord,
};
use serde::{Deserialize, Deserializer, de::Error as _};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

const PROTOCOL: u32 = 1;
/// Reference to the input value.
const INPUT: &str = "input";
/// Reserved at the end of the time limit for stopping the script and reading its output.
const REST: Duration = Duration::from_secs(4);

/// String, number or boolean, as text.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Text(String);

fn as_text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

impl<'de> Deserialize<'de> for Text {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = as_text(&Value::deserialize(d)?).ok_or_else(|| D::Error::custom("no text"))?;
        Ok(Self(text))
    }
}

const fn likely() -> Confidence {
    Confidence::Likely
}

/// Invalid dates are ignored.
#[derive(Debug, Default, Deserialize)]
struct When {
    #[serde(default)]
    valid_from: Option<Text>,
    #[serde(default)]
    valid_to: Option<Text>,
}

impl When {
    fn period(&self) -> Period {
        let at = |t: &Option<Text>| t.as_ref().and_then(|t| date::moment(&t.0));
        let period = Period {
            from: at(&self.valid_from),
            to: at(&self.valid_to),
        };
        if period.is_valid() {
            period
        } else {
            Period::default()
        }
    }
}

/// Script messages. Unknown fields and types are ignored for forward compatibility.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Message {
    Entity {
        #[serde(default)]
        id: Option<Text>,
        kind: EntityType,
        value: Text,
        #[serde(default)]
        register: Option<String>,
        #[serde(default)]
        number: Option<Text>,
        #[serde(default)]
        properties: BTreeMap<String, Value>,
        #[serde(default)]
        relation: Option<String>,
        #[serde(default)]
        reverse: bool,
        #[serde(default)]
        share: Option<Text>,
        #[serde(default = "likely")]
        confidence: Confidence,
        #[serde(flatten)]
        when: When,
    },
    Link {
        from: Text,
        to: Text,
        relation: String,
        #[serde(default)]
        share: Option<Text>,
        #[serde(default = "likely")]
        confidence: Confidence,
        #[serde(flatten)]
        when: When,
    },
    Property {
        of: Text,
        name: String,
        value: Text,
        #[serde(default = "likely")]
        confidence: Confidence,
        #[serde(flatten)]
        when: When,
    },
    Error {
        #[serde(default)]
        code: String,
        #[serde(default)]
        text: String,
        #[serde(default)]
        retry_after: Option<u32>,
    },
    Done,
    #[serde(other)]
    Other,
}

#[derive(Debug, Default)]
pub(crate) struct Told {
    /// Deduplicated findings up to the first invalid line.
    pub found: Vec<Finding>,
    pub problem: Option<SourceError>,
}

struct Reader<'a> {
    input: &'a Entity,
    /// Entities declared so far. `None` for invalid values, whose links are skipped.
    named: HashMap<String, Option<Entity>>,
    nameless: Nameless,
    known: HashSet<Finding>,
    found: Vec<Finding>,
}

/// Invalid message.
struct Senseless;

impl Reader<'_> {
    fn add(&mut self, found: Found, confidence: Confidence, period: Period) {
        let finding = Finding {
            period,
            ..Finding::new(found, confidence)
        };
        if self.known.insert(finding.clone()) {
            self.found.push(finding);
        }
    }

    fn get(&self, name: &Text) -> Result<Option<Entity>, Senseless> {
        if name.0 == INPUT {
            return Ok(Some(self.input.clone()));
        }
        self.named.get(&name.0).cloned().ok_or(Senseless)
    }

    fn link(
        &mut self,
        from: Entity,
        to: Entity,
        relation: &str,
        share: Option<&Text>,
        confidence: Confidence,
        period: Period,
    ) {
        if from.kind() == to.kind() && from.value() == to.value() {
            return;
        }
        let found = Found::Link {
            from,
            to,
            relation: relation.trim().to_owned(),
            share: share.and_then(|s| Share::parse(&s.0)),
        };
        self.add(found, confidence, period);
    }

    fn take(&mut self, message: Message) -> Result<bool, Senseless> {
        match message {
            Message::Entity {
                id,
                kind,
                value,
                register,
                number,
                properties,
                relation,
                reverse,
                share,
                confidence,
                when,
            } => {
                let official = register.zip(number).filter(|(_, n)| !n.0.trim().is_empty());
                let entity = match official {
                    Some((register, number)) if kind.needs_identity() => {
                        let odd = register.trim().is_empty() || register.starts_with('?');
                        if odd || register.contains(':') {
                            return Err(Senseless);
                        }
                        let identity = Identity::Official {
                            register: &register,
                            number: &number.0,
                        };
                        Entity::named(kind, &value.0, identity).ok()
                    }
                    _ if kind.needs_identity() => self.nameless.entity(kind, &value.0),
                    _ => Entity::new(kind, &value.0).ok(),
                };
                if let Some(id) = id {
                    let taken = id.0 == INPUT || self.named.contains_key(&id.0);
                    if taken || id.0.is_empty() {
                        return Err(Senseless);
                    }
                    self.named.insert(id.0, entity.clone());
                }
                let Some(entity) = entity else { return Ok(true) };
                let period = when.period();
                match relation.filter(|r| !r.trim().is_empty()) {
                    Some(relation) => {
                        let ends = (self.input.clone(), entity.clone());
                        let (from, to) = if reverse { (ends.1, ends.0) } else { ends };
                        self.link(from, to, &relation, share.as_ref(), confidence, period);
                    }
                    None => self.add(Found::Entity(entity.clone()), confidence, period),
                }
                for (name, value) in &properties {
                    let all = match value {
                        Value::Array(all) => all.iter().filter_map(as_text).collect(),
                        one => Vec::from_iter(as_text(one)),
                    };
                    for p in all.iter().filter_map(|v| Property::new(name, v)) {
                        self.add(Found::Property(entity.clone(), p), confidence, Period::default());
                    }
                }
            }
            Message::Link {
                from,
                to,
                relation,
                share,
                confidence,
                when,
            } => {
                if relation.trim().is_empty() {
                    return Err(Senseless);
                }
                if let (Some(from), Some(to)) = (self.get(&from)?, self.get(&to)?) {
                    self.link(from, to, &relation, share.as_ref(), confidence, when.period());
                }
            }
            Message::Property {
                of,
                name,
                value,
                confidence,
                when,
            } => {
                if name.trim().is_empty() {
                    return Err(Senseless);
                }
                if let (Some(of), Some(p)) = (self.get(&of)?, Property::new(&name, &value.0)) {
                    self.add(Found::Property(of, p), confidence, when.period());
                }
            }
            Message::Error { .. } | Message::Done => return Ok(false),
            Message::Other => {}
        }
        Ok(true)
    }
}

/// Maps an error of the script to a known problem if possible.
fn reported(code: &str, text: &str, retry_after: Option<u32>) -> SourceError {
    let problem = match code {
        "needs_key" => Problem::NeedsKey,
        "bad_key" => Problem::BadKey,
        "not_accepted" => Problem::NotAccepted,
        "refused" => Problem::Refused,
        "rate_limited" => Problem::RateLimited,
        "unavailable" => Problem::Unavailable,
        "timed_out" => Problem::TimedOut,
        _ => Problem::ScriptFailed,
    };
    let text: String = text.trim().chars().take(300).collect();
    SourceError {
        problem,
        retry_after: retry_after.map(|s| Duration::from_secs(s.into())),
        detail: Some(text).filter(|t| !t.is_empty()),
    }
}

/// Parses the whole output. Everything before the first error is kept.
pub(crate) fn read(said: &[u8], input: &Entity, source: &str) -> Told {
    let mut reader = Reader {
        input,
        named: HashMap::new(),
        nameless: Nameless::new(source, input),
        known: HashSet::new(),
        found: Vec::new(),
    };
    let mut problem = None;
    for (i, line) in said.split(|b| *b == b'\n').enumerate() {
        let line = line.trim_ascii();
        if line.is_empty() {
            continue;
        }
        let message = serde_json::from_slice::<Message>(line).map_err(|_| Senseless);
        if let Ok(Message::Error {
            code,
            text,
            retry_after,
        }) = &message
        {
            problem = Some(reported(code, text, *retry_after));
        }
        match message.and_then(|m| reader.take(m)) {
            Ok(true) => {}
            Ok(false) => break,
            Err(Senseless) => {
                problem = Some(SourceError::with(Problem::BadReply, (i + 1).to_string()));
                break;
            }
        }
    }
    Told {
        found: reader.found,
        problem,
    }
}

pub(crate) struct ScriptRunner {
    record: Arc<SourceRecord>,
}

impl ScriptRunner {
    pub fn new(record: Arc<SourceRecord>) -> Self {
        Self { record }
    }

    fn question(&self, input: &Entity, vars: &Vars, context: &Context, key: Option<&Secret>) -> Secret {
        let mut about = json!({ "type": input.kind(), "value": vars.value() });
        if let Some(number) = vars.get("input.number") {
            about["number"] = number.into();
            about["register"] = input.value().split(':').next().into();
        }
        let params: BTreeMap<&String, &String> =
            self.record.input.params.iter().chain(context.params()).collect();
        let mut run = json!({
            "type": "run",
            "input": about,
            "params": params,
            "limit": context.limit(),
        });
        if let Some(key) = key {
            run["key"] = key.reveal().into();
        }
        Secret::new(run.to_string())
    }

    async fn ask(
        &self,
        input: &Entity,
        vars: &Vars,
        context: &Context,
        cut: &Mutex<Option<Vec<u8>>>,
    ) -> Result<Vec<u8>, SourceError> {
        // Check again right before the start: files may have changed while queued.
        let allowed = context.script(&self.record).await?;
        let scrub = allowed.key.as_ref().map(Scrub::new).unwrap_or_default();
        let rules = self.record.script.as_ref().ok_or(Problem::ScriptFailed)?;
        let time = context.patience();
        let most = usize::try_from(self.record.limits.largest_reply_mb).unwrap_or(1) << 20;
        let program = allowed.facts.program;
        let shown = program.to_string_lossy().into_owned();
        let end = context
            .run_script(ScriptJob {
                program,
                arguments: rules.arguments.clone(),
                folder: PathBuf::from(rules.folder.as_deref().unwrap_or_default()),
                hello: json!({ "type": "hello", "protocol": PROTOCOL }).to_string(),
                run: self.question(input, vars, context, allowed.key.as_ref()),
                patience: time.saturating_sub(REST).max(time / 2),
                most,
            })
            .await;
        let said = scrub.bytes(end.said);
        context.show("script", &shown, None, &said);
        if !end.errors.is_empty() {
            context.show("errors", &shown, None, scrub.text(&end.errors).as_bytes());
        }
        let own = read(&said, input, context.source_id()).problem;
        // Prefer the script's own error over its exit code.
        let Some(mut problem) = own.or(end.problem) else {
            return Ok(said);
        };
        problem.detail = problem.detail.map(|d| scrub.text(&d));
        *cut.lock().unwrap_or_else(PoisonError::into_inner) = Some(said);
        Err(problem)
    }

    async fn look_up(&self, input: &Entity, context: &Context) -> Result<(), SourceError> {
        let vars = Vars::of(&self.record.input, input, context.params())?;
        // The cached reply belongs to another version of the script.
        let mark = context.script(&self.record).await?.facts.mark;
        let params = serde_json::to_string(context.params()).unwrap_or_default();
        let cut = Mutex::new(None);
        let reply = context
            .fetch(&format!("{mark} {params}"), || {
                self.ask(input, &vars, context, &cut)
            })
            .await;
        let (reply, problem) = match reply {
            Ok(reply) => (reply, None),
            Err(e) => {
                let said = cut.lock().unwrap_or_else(PoisonError::into_inner).take();
                let said = said.ok_or_else(|| e.clone())?;
                let reply = Reply {
                    body: said.into(),
                    fetched_at: context.now(),
                };
                (reply, Some(e))
            }
        };
        let told = read(&reply.body, input, context.source_id());
        if problem.is_none() || !told.found.is_empty() {
            context.found(told.found, Some(&reply)).await?;
        }
        problem.map_or(Ok(()), Err)
    }
}

impl Runner for ScriptRunner {
    fn run<'a>(&'a self, input: &'a Entity, context: &'a Context) -> Pending<'a, Result<(), SourceError>> {
        Box::pin(self.look_up(input, context))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic, reason = "a failed test should stop")]

    use super::*;
    use proptest::prelude::*;

    fn input() -> Entity {
        Entity::new(EntityType::DOMAIN, "example.com").unwrap()
    }

    fn told(lines: &[Value]) -> Told {
        let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
        read(text.as_bytes(), &input(), "s")
    }

    fn short(f: &Finding) -> String {
        match &f.found {
            Found::Entity(e) => e.display().to_owned(),
            Found::Property(e, p) => format!("{} {}={}", e.display(), p.name, p.value),
            Found::Link {
                from,
                to,
                relation,
                share,
            } => {
                let share = share.map(|s| format!(" {s}")).unwrap_or_default();
                format!("{} {relation}{share} {}", from.display(), to.display())
            }
        }
    }

    #[test]
    fn every_message_is_understood() {
        let t = told(&[
            json!({ "type": "ready", "protocol": 1 }),
            json!({ "type": "log", "text": "hi" }),
            json!({ "type": "from_the_future", "kind": 5 }),
            json!({ "type": "entity", "id": 1, "kind": "ip", "value": "192.0.2.1", "relation": "resolves_to",
                    "valid_from": "2026-01-02", "properties": { "port": [22, 443], "open": true }, "new_field": [] }),
            json!({ "type": "entity", "id": "c", "kind": "company", "value": "Example Ltd", "register": "gb", "number": 123,
                    "relation": "registered_by", "reverse": true, "share": "25-50", "confidence": "possible" }),
            json!({ "type": "entity", "kind": "malware", "value": "Test" }),
            json!({ "type": "link", "from": "c", "to": 1, "relation": "owns" }),
            json!({ "type": "property", "of": "input", "name": "note", "value": 5 }),
            json!({ "type": "done" }),
            json!({ "type": "entity", "kind": "ip", "value": "192.0.2.9" }),
        ]);
        assert_eq!(t.problem, None);
        let all: Vec<String> = t.found.iter().map(short).collect();
        assert_eq!(
            all,
            [
                "example.com resolves_to 192.0.2.1",
                "192.0.2.1 open=true",
                "192.0.2.1 port=22",
                "192.0.2.1 port=443",
                "Example Ltd registered_by 25-50 example.com",
                "Test",
                "Example Ltd owns 192.0.2.1",
                "example.com note=5",
            ]
        );
        assert_eq!(t.found[0].period.from, Some(1_767_312_000_000));
        assert_eq!(t.found[0].confidence, Confidence::Likely);
        assert_eq!(t.found[4].confidence, Confidence::Possible);
    }

    /// `tools/check-scripts.mjs` checks the JSON schema against the same messages.
    #[test]
    fn the_published_messages_are_read_as_promised() {
        let all: Value =
            serde_json::from_str(include_str!("../../../fixtures/scripts/messages.json")).unwrap();
        let part = |name: &str| all[name].as_array().unwrap().clone();
        let mut lines = part("good");
        let t = told(&lines);
        assert_eq!(t.problem, None);
        assert_eq!(t.found.len(), 10, "{t:?}");
        for last in part("last") {
            let t = told(&[last.clone(), json!("not read any more")]);
            assert_eq!(t.problem.is_none(), last["type"] == "done", "{last}");
            assert_ne!(t.problem.map(|e| e.problem), Some(Problem::BadReply), "{last}");
        }
        let number = lines.len() + 1;
        for bad in part("bad") {
            lines.push(bad.clone());
            let e = told(&lines).problem.unwrap_or_else(|| panic!("{bad}"));
            assert_eq!(
                (e.problem, e.detail),
                (Problem::BadReply, Some(number.to_string())),
                "{bad}"
            );
            lines.pop();
        }
    }

    #[test]
    fn a_line_that_makes_no_sense_is_named_and_what_came_before_counts() {
        let good = json!({ "type": "entity", "id": "a", "kind": "ip", "value": "192.0.2.1" });
        for bad in [
            json!("text"),
            json!({ "kind": "ip" }),
            json!({ "type": "entity", "value": "x" }),
            json!({ "type": "entity", "kind": "Not A Type", "value": "x" }),
            json!({ "type": "entity", "id": "a", "kind": "ip", "value": "192.0.2.2" }),
            json!({ "type": "entity", "id": "input", "kind": "ip", "value": "192.0.2.2" }),
            json!({ "type": "entity", "kind": "company", "value": "A", "register": "a:b", "number": "1" }),
            json!({ "type": "link", "from": "a", "to": "nobody", "relation": "r" }),
            json!({ "type": "link", "from": "a", "to": "input", "relation": " " }),
            json!({ "type": "property", "of": "a", "name": "", "value": "x" }),
        ] {
            let t = told(&[good.clone(), bad.clone(), good.clone()]);
            let e = t.problem.unwrap();
            assert_eq!(
                (e.problem, e.detail.as_deref()),
                (Problem::BadReply, Some("2")),
                "{bad}"
            );
            assert_eq!(t.found.len(), 1);
        }
    }

    #[test]
    fn values_that_do_not_fit_are_left_out_with_their_links() {
        let t = told(&[
            json!({ "type": "entity", "id": "a", "kind": "ip", "value": "not an address", "relation": "r" }),
            json!({ "type": "link", "from": "input", "to": "a", "relation": "r" }),
            json!({ "type": "property", "of": "a", "name": "n", "value": "x" }),
            json!({ "type": "entity", "kind": "domain", "value": "EXAMPLE.com", "relation": "itself" }),
            json!({ "type": "done" }),
        ]);
        assert!(t.found.is_empty() && t.problem.is_none(), "{t:?}");
    }

    #[test]
    fn people_with_one_name_stay_apart_and_are_found_again() {
        let ada = json!({ "type": "entity", "kind": "person", "value": "Ada Example", "relation": "owner" });
        let twice = told(&[ada.clone(), ada]).found;
        assert_eq!(twice.len(), 2);
        assert_eq!(
            twice[0],
            told(&[
                json!({ "type": "entity", "kind": "person", "value": "Ada Example", "relation": "owner" })
            ])
            .found[0]
        );
    }

    #[test]
    fn a_script_says_what_went_wrong() {
        let e = told(&[
            json!({ "type": "error", "code": "rate_limited", "text": " slow down ", "retry_after": 7 }),
        ]);
        let e = e.problem.unwrap();
        assert_eq!(
            (e.problem, e.retry_after),
            (Problem::RateLimited, Some(Duration::from_secs(7)))
        );
        assert_eq!(e.detail.as_deref(), Some("slow down"));
        let e = told(&[json!({ "type": "error" })]).problem.unwrap();
        assert_eq!((e.problem, e.detail), (Problem::ScriptFailed, None));
    }

    proptest! {
        #[test]
        fn nothing_a_script_writes_breaks_the_reader(said in "(\\{\"type\":\"(entity|link|property|error|done)\"(,\"(id|kind|value|from|to|of|relation|properties)\":(\"[a-z]{0,3}\"|1|null|\\{\\}|\"ip\"|\"input\")){0,4}\\}\n|\\PC{0,20}\n){0,6}") {
            let first = read(said.as_bytes(), &input(), "s");
            prop_assert_eq!(first.found, read(said.as_bytes(), &input(), "s").found);
        }
    }
}
