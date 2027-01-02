//! HTTP sources.

use crate::{
    change::pattern,
    format, mapping,
    path::{path, texts},
    scrub::Scrub,
    template::{PAGE, SERVER, Vars, address},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use osint_engine::{
    Context, Http, HttpReply, HttpRequest, Pending, Reply, Runner, Secret, SourceError, origin,
};
use osint_model::{
    Auth, Entity, EntityType, KeyPlace, LookupBy, Meaning as Says, Pages, PagesBy, Problem, RequestBody,
    RequestMethod, ResponseRules, ServerLookup, SourceRecord, SourceRequest,
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    net::IpAddr,
    sync::Arc,
    time::Duration,
};
use tokio::task::spawn_blocking;
use url::Url;

const REDIRECTS: usize = 5;
/// Registries ask clients to cache their bootstrap files.
const KEEP_LIST: Duration = Duration::from_secs(24 * 3600);
const LIST_SIZE: usize = 20 << 20;

pub(crate) struct HttpRunner {
    http: Arc<dyn Http>,
    record: Arc<SourceRecord>,
}

/// Prepared request, without the key.
pub(crate) struct Filled {
    pub id: String,
    method: RequestMethod,
    url: String,
    headers: Vec<(String, String)>,
    body: Option<Vec<u8>>,
}

fn official(e: &Entity) -> Option<(&str, &str)> {
    let (register, number) = e.value().split_once(':')?;
    (e.kind().needs_identity() && !register.starts_with('?')).then_some((register, number))
}

fn bad_reply(what: &str) -> SourceError {
    SourceError::with(Problem::BadReply, what)
}

/// Parse off the async threads, replies can be large.
async fn parse(
    body: Arc<[u8]>,
    what: &str,
    read: impl FnOnce(&[u8]) -> Option<Value> + Send + 'static,
) -> Result<Arc<Value>, SourceError> {
    let parsed = spawn_blocking(move || read(&body)).await;
    parsed.ok().flatten().map(Arc::new).ok_or_else(|| bad_reply(what))
}

impl HttpRunner {
    pub fn new(http: Arc<dyn Http>, record: Arc<SourceRecord>) -> Self {
        Self { http, record }
    }

    async fn look_up(&self, input: &Entity, context: &Context) -> Result<(), SourceError> {
        let mut vars = Vars::of(&self.record.input, input, context.params())?;
        let own = official(context.official());
        if let Some((register, number)) = own {
            if !context.is_choosing() && !self.fits(register, number) {
                return Err(SourceError::with(Problem::BadNumber, number));
            }
            vars.ask_with(context.official(), number);
        }
        let local = context.local_addresses().await;
        let mine = |q: &&SourceRequest| q.types.is_empty() || q.types.contains(input.kind());
        let register = own.map(|(register, _)| register);
        let mut without_server = false;
        let mut open = false;
        let mut unfit = false;
        let mut wrong_register = false;
        let mut asked = false;
        for q in self.record.requests.iter().filter(mine) {
            // Name search requests only run in candidate mode.
            if q.choose && !(context.is_choosing() || (context.is_test() && register.is_none())) {
                open |= register.is_none();
                continue;
            }
            if !q.choose && context.is_choosing() {
                continue;
            }
            // Skip numbers of other registers.
            if q.register.as_deref().is_some_and(|r| Some(r) != register) {
                wrong_register = true;
                continue;
            }
            if let Some(p) = &q.pattern
                && !pattern(p).is_some_and(|p| p.is_match(vars.value()))
            {
                unfit = true;
                continue;
            }
            if let Some(l) = &q.server_lookup {
                let Some(server) = self.server(l, vars.value(), context, &local).await? else {
                    without_server = true;
                    continue;
                };
                vars.set(SERVER.to_owned(), server);
            }
            // A required value of an earlier request is missing.
            let needs = |v: &str| vars.get(v).is_none() && v != SERVER && v != PAGE;
            if templates(q).iter().any(|t| places(t).into_iter().any(needs)) {
                continue;
            }
            asked = true;
            self.ask(q, &mut vars, input, context, &local).await?;
        }
        if without_server && !asked {
            return Err(Problem::NoServer.into());
        }
        // No request was made, so this is not "nothing found".
        if unfit && !asked {
            return Err(SourceError::with(Problem::NotAccepted, "requests.pattern"));
        }
        if open && !asked {
            return Err(Problem::NeedsChoice.into());
        }
        if wrong_register && !asked {
            return Err(SourceError::with(Problem::NotAccepted, "requests.register"));
        }
        Ok(())
    }

    /// Runs a request with its pagination.
    async fn ask(
        &self,
        q: &SourceRequest,
        vars: &mut Vars,
        input: &Entity,
        context: &Context,
        local: &[String],
    ) -> Result<(), SourceError> {
        let mut turn = Turn::default();
        let mut count = 0;
        loop {
            count += 1;
            if let Some(p) = &q.pages {
                let place = match p.by {
                    PagesBy::Number => p
                        .start
                        .saturating_add(p.step.saturating_mul(count - 1))
                        .to_string(),
                    PagesBy::Cursor => turn.next.clone().unwrap_or_default(),
                    PagesBy::Link => String::new(),
                };
                vars.set(PAGE.to_owned(), place);
            }
            let mut request = fill(q, vars)?;
            if let Some(next) = turn.next.take().filter(|_| turn.by_link(q)) {
                request.url = next;
            }
            let reply = context
                .fetch(&request.key(), || self.send(&request, context, local))
                .await?;
            let record = Arc::clone(&self.record);
            let read = move |body: &[u8]| match body {
                NOTHING => Some(Value::Null),
                _ => format::read(&record.response, body),
            };
            let data = parse(Arc::clone(&reply.body), &q.id, read).await?;
            context.show_data(&q.id, || format::sample(&data, &mut SHOWN.clone()));
            if count == 1 {
                for (name, p) in &q.take {
                    if let Some(v) = path(p).and_then(|p| texts(&p, &data).into_iter().next()) {
                        vars.set(format!("{}.{name}", q.id), v);
                    }
                }
            }
            let rows = self
                .save(&q.id, Arc::clone(&data), &reply, input, vars, context)
                .await?;
            let Some(p) = &q.pages else { return Ok(()) };
            if !turn.goes_on(p, &data, rows, &reply.body, &request.url)? {
                return Ok(());
            }
            if count >= p.most {
                return Err(Problem::ResultLimit.into()); // more results available
            }
        }
    }

    /// Maps a reply and returns the number of rows.
    async fn save(
        &self,
        request: &str,
        json: Arc<Value>,
        reply: &Reply,
        input: &Entity,
        vars: &mut Vars,
        context: &Context,
    ) -> Result<usize, SourceError> {
        let (record, input, known) = (Arc::clone(&self.record), input.clone(), vars.clone());
        let (id, source) = (request.to_owned(), context.source_id().to_owned());
        let read = move || mapping::read(&record.mapping, &id, &json, &input, &known, &source);
        let read = spawn_blocking(read).await.ok().flatten();
        let read = read.ok_or_else(|| bad_reply("mapping"))?;
        context.found(read.found, Some(reply)).await?;
        vars.keep_made(read.made);
        Ok(read.rows)
    }

    /// Resolves the responsible server.
    async fn server(
        &self,
        l: &ServerLookup,
        value: &str,
        context: &Context,
        local: &[String],
    ) -> Result<Option<String>, SourceError> {
        let get = || async {
            let request = HttpRequest {
                method: RequestMethod::Get,
                url: l.url.clone(),
                headers: vec![("Accept".to_owned(), "application/json".to_owned())],
                body: None,
                allow_local: origin(&l.url).is_some_and(|o| local.contains(&o)),
                largest: LIST_SIZE,
            };
            let reply = self.http.send(request).await?;
            match reply.status {
                200 => Ok(reply.body),
                s if s >= 500 || s == 429 => Err(SourceError {
                    retry_after: reply.retry_after,
                    ..SourceError::with(Problem::Unavailable, s.to_string())
                }),
                s => Err(SourceError::with(Problem::Refused, s.to_string())),
            }
        };
        let list = context.fetch_list(&l.url, KEEP_LIST, get).await?;
        let list = parse(list.body, "server_lookup", |b| serde_json::from_slice(b).ok()).await?;
        let (rules, value) = (l.clone(), value.to_owned());
        let found = spawn_blocking(move || best_server(&rules, &list, &value)).await;
        let Some(server) = found.map_err(|_| bad_reply("server_lookup"))? else {
            return Ok(None);
        };
        // The list is untrusted as well.
        let ok = Url::parse(&server).is_ok_and(|u| matches!(u.scheme(), "https" | "http") && u.has_host());
        let slash = if server.ends_with('/') { "" } else { "/" };
        ok.then(|| Some(format!("{server}{slash}")))
            .ok_or_else(|| bad_reply("server_lookup"))
    }

    /// Sends a request and applies the response rules.
    pub(crate) async fn send(
        &self,
        q: &Filled,
        context: &Context,
        local: &[String],
    ) -> Result<Vec<u8>, SourceError> {
        let got = self
            .exchange(q, context, local, |r, key| self.explained(r, key))
            .await?;
        if got.nothing {
            return Ok(NOTHING.to_vec()); // an empty body is not a valid reply
        }
        // Decide before caching, so errors are not cached.
        self.spoken(got.reply, &q.id, got.has_key).await
    }

    /// Sends a request and follows redirects. `meaning` classifies the status.
    pub(crate) async fn exchange(
        &self,
        q: &Filled,
        context: &Context,
        local: &[String],
        meaning: impl Fn(&HttpReply, bool) -> Meaning + Send + Sync,
    ) -> Result<Got, SourceError> {
        let mut url = Url::parse(&q.url).map_err(|_| Problem::NotAccepted)?;
        let (mut method, mut body) = (q.method, q.body.clone());
        let mut scrub = Scrub::default();
        let mut left_behind = None;
        for hop in 0..=REDIRECTS {
            let here = origin(url.as_str()).ok_or(Problem::Refused)?;
            let mut headers = q.headers.clone();
            let mut full = url.clone();
            let mut has_key = false;
            if let Some(auth) = &self.record.auth {
                match context.key(&auth.credential, url.as_str()).await {
                    Ok(key) => {
                        scrub = Scrub::new(&key);
                        place(auth, &key, &mut full, &mut headers);
                        has_key = true;
                    }
                    // Some servers copy the query into the redirect, including the key.
                    Err(e) if scrub.finds(url.as_str()) => return Err(e),
                    // Redirects only keep the key if the new origin is approved.
                    Err(e) if hop > 0 => left_behind = Some(e),
                    Err(e) if auth.optional && e.problem == Problem::NeedsKey => {}
                    Err(e) => return Err(e),
                }
            }
            let request = HttpRequest {
                method,
                url: full.to_string(),
                headers,
                body: body.clone(),
                allow_local: local.contains(&here),
                largest: usize::try_from(self.record.limits.largest_reply_mb).unwrap_or(1) << 20,
            };
            let reply = self.http.send(request).await?;
            let answer = scrub.bytes(reply.body);
            context.show(&q.id, &scrub.text(full.as_str()), Some(reply.status), &answer);
            let reply = HttpReply {
                body: answer,
                ..reply
            };
            let next = match meaning(&reply, has_key) {
                m @ (Meaning::Answer | Meaning::Nothing) => {
                    return Ok(Got {
                        address: scrub.text(url.as_str()),
                        nothing: matches!(m, Meaning::Nothing),
                        reply,
                        has_key,
                    });
                }
                Meaning::Failed(e) if e.problem == Problem::Refused => {
                    // Failed because the key was dropped, so don't blame the source.
                    let refused = self.record.response.bad_key.contains(&reply.status);
                    return Err(left_behind.filter(|_| refused).unwrap_or(e));
                }
                Meaning::Failed(e) => return Err(e),
                Meaning::Elsewhere(to) => url.join(&to).map_err(|_| Problem::Refused)?,
            };
            let from_https = url.scheme() == "https";
            if (from_https && next.scheme() != "https")
                || !matches!(next.scheme(), "http" | "https")
                || !next.username().is_empty()
            {
                return Err(SourceError::with(
                    Problem::Refused,
                    next.host_str().unwrap_or_default(),
                ));
            }
            if reply.status == 303 || (matches!(reply.status, 301 | 302) && method == RequestMethod::Post) {
                (method, body) = (RequestMethod::Get, None);
            }
            url = next;
            url.set_fragment(None);
        }
        Err(SourceError::with(Problem::Refused, "redirects"))
    }

    /// Applies the response rules to a 2xx reply.
    async fn spoken(&self, reply: HttpReply, id: &str, has_key: bool) -> Result<Vec<u8>, SourceError> {
        if self.record.response.says.is_empty() {
            return Ok(reply.body);
        }
        let record = Arc::clone(&self.record);
        let body = reply.body;
        let read = move || {
            let said = format::read(&record.response, &body).and_then(|v| said(&record.response, &v));
            (body, said)
        };
        let (body, said) = spawn_blocking(read).await.map_err(|_| bad_reply(id))?;
        let (means, word) = said.ok_or_else(|| bad_reply(id))?;
        match means {
            Says::Answer => Ok(body),
            Says::NothingFound => Ok(NOTHING.to_vec()),
            _ => Err(worded(means, &word, reply.retry_after, has_key)),
        }
    }

    /// Classifies a reply. The body may explain an error status.
    fn explained(&self, r: &HttpReply, has_key: bool) -> Meaning {
        let meaning = self.meaning(r, has_key);
        let rules = &self.record.response;
        let refused = matches!(&meaning, Meaning::Failed(e) if e.problem == Problem::Refused);
        // Error messages are short. Don't scan large bodies here.
        let short = (400..500).contains(&r.status) && r.body.len() <= EXPLANATION;
        if !refused || !short || rules.says.is_empty() {
            return meaning;
        }
        match format::read(rules, &r.body).and_then(|v| said(rules, &v)) {
            // An error status never becomes a success.
            None | Some((Says::Answer, _)) => meaning,
            Some((Says::NothingFound, _)) => Meaning::Nothing,
            Some((means, word)) => Meaning::Failed(worded(means, &word, r.retry_after, has_key)),
        }
    }

    fn meaning(&self, r: &HttpReply, has_key: bool) -> Meaning {
        let rules = &self.record.response;
        let status = r.status;
        let failed = |problem| failed(r, problem);
        // Rules of the record first, since some APIs use status codes differently.
        if rules.nothing_found.contains(&status) {
            Meaning::Nothing
        } else if rules.rate_limited.contains(&status) {
            failed(Problem::RateLimited)
        } else if rules.bad_key.contains(&status) && has_key {
            failed(Problem::BadKey)
        } else {
            match (status, &r.location) {
                (204, _) => Meaning::Nothing,
                (200..=299, _) => Meaning::Answer,
                (301 | 302 | 303 | 307 | 308, Some(to)) => Meaning::Elsewhere(to.clone()),
                (408 | 500..=599, _) => failed(Problem::Unavailable),
                _ => failed(Problem::Refused),
            }
        }
    }
}

fn worded(means: Says, word: &str, retry_after: Option<Duration>, has_key: bool) -> SourceError {
    let problem = match means {
        Says::BadKey if has_key => Problem::BadKey,
        Says::RateLimited => Problem::RateLimited,
        Says::Unavailable => Problem::Unavailable,
        _ => Problem::Refused,
    };
    // Untrusted text that ends up in the run list.
    let word: String = word.chars().filter(|c| !c.is_control()).take(80).collect();
    SourceError {
        retry_after,
        ..SourceError::with(problem, word)
    }
}

/// First matching rule with the matched text.
fn said(rules: &ResponseRules, data: &Value) -> Option<(Says, String)> {
    rules.says.iter().find_map(|s| {
        let (value, matches) = (path(&s.value)?, pattern(&s.matches)?);
        let word = texts(&value, data).into_iter().find(|t| matches.is_match(t))?;
        Some((s.means, word))
    })
}

/// Placeholder reply for "nothing found" in any format.
const NOTHING: &[u8] = b"null";
/// Bytes searched for an explanation.
const EXPLANATION: usize = 64 << 10;
/// Parsed replies shown in a test.
const SHOWN: usize = 3000;

#[derive(Default)]
struct Turn {
    next: Option<String>,
    seen: HashSet<String>,
    last: Option<Arc<[u8]>>,
}

impl Turn {
    fn by_link(&self, q: &SourceRequest) -> bool {
        q.pages.as_ref().is_some_and(|p| p.by == PagesBy::Link)
    }

    /// Next page, if any.
    fn goes_on(
        &mut self,
        p: &Pages,
        data: &Value,
        rows: usize,
        body: &Arc<[u8]>,
        here: &str,
    ) -> Result<bool, SourceError> {
        if p.by == PagesBy::Number {
            // APIs that ignore the parameter return the same page forever.
            let same = self.last.replace(Arc::clone(body)).is_some_and(|l| l == *body);
            return Ok(rows > 0 && !same);
        }
        let next = p.next.as_deref().and_then(path);
        let next = next.and_then(|p| texts(&p, data).into_iter().find(|t| !t.trim().is_empty()));
        let Some(mut next) = next else { return Ok(false) };
        if p.by == PagesBy::Link {
            let url = Url::parse(here).and_then(|u| u.join(&next));
            let mut url = url.map_err(|_| bad_reply("pages"))?;
            url.set_fragment(None);
            // The reply must not choose the host.
            if origin(url.as_str()).is_none()
                || origin(url.as_str()) != origin(here)
                || !url.username().is_empty()
            {
                return Err(SourceError::with(
                    Problem::Refused,
                    url.host_str().unwrap_or_default(),
                ));
            }
            next = url.into();
        }
        if !self.seen.insert(next.clone()) {
            return Ok(false);
        }
        self.next = Some(next);
        Ok(true)
    }
}

/// Reply and its final address.
pub(crate) struct Got {
    pub reply: HttpReply,
    pub address: String,
    pub nothing: bool,
    has_key: bool,
}

pub(crate) enum Meaning {
    Answer,
    Nothing,
    Elsewhere(String),
    Failed(SourceError),
}

pub(crate) fn failed(r: &HttpReply, problem: Problem) -> Meaning {
    Meaning::Failed(SourceError {
        retry_after: r.retry_after,
        ..SourceError::with(problem, r.status.to_string())
    })
}

impl Runner for HttpRunner {
    fn run<'a>(&'a self, input: &'a Entity, context: &'a Context) -> Pending<'a, Result<(), SourceError>> {
        Box::pin(self.look_up(input, context))
    }

    fn finds_candidates(&self) -> bool {
        self.record.requests.iter().any(|r| r.choose)
    }

    fn registers(&self, kind: &EntityType) -> Vec<String> {
        let mine = |q: &&SourceRequest| !q.choose && (q.types.is_empty() || q.types.contains(kind));
        let mut all: Vec<String> = Vec::new();
        for r in self
            .record
            .requests
            .iter()
            .filter(mine)
            .filter_map(|q| q.register.as_ref())
        {
            if !all.contains(r) {
                all.push(r.clone());
            }
        }
        all
    }

    fn fits(&self, register: &str, number: &str) -> bool {
        let form = self.record.input.numbers.get(register);
        form.is_none_or(|p| pattern(p).is_some_and(|p| p.is_match(number)))
    }
}

fn place(auth: &Auth, key: &Secret, url: &mut Url, headers: &mut Vec<(String, String)>) {
    let name = auth.name.clone().unwrap_or_default();
    let mut header = |name: String, value: String| {
        headers.retain(|(n, _)| !n.eq_ignore_ascii_case(&name));
        headers.push((name, value));
    };
    match auth.place {
        KeyPlace::Header => header(name, key.reveal().to_owned()),
        KeyPlace::Bearer => header("Authorization".to_owned(), format!("Bearer {}", key.reveal())),
        KeyPlace::Basic => {
            // Many APIs take the key as the user name with an empty password.
            let end = if key.reveal().contains(':') { "" } else { ":" };
            let both = STANDARD.encode(format!("{}{end}", key.reveal()));
            header("Authorization".to_owned(), format!("Basic {both}"));
        }
        KeyPlace::Query => {
            let others: Vec<(String, String)> = url
                .query_pairs()
                .into_owned()
                .filter(|(n, _)| *n != name)
                .collect();
            url.query_pairs_mut()
                .clear()
                .extend_pairs(others)
                .append_pair(&name, key.reveal());
        }
    }
}

pub(crate) fn templates(q: &SourceRequest) -> Vec<&str> {
    fn texts<'a>(v: &'a Value, out: &mut Vec<&'a str>) {
        match v {
            Value::String(s) => out.push(s),
            Value::Array(a) => a.iter().for_each(|v| texts(v, out)),
            Value::Object(o) => o.values().for_each(|v| texts(v, out)),
            _ => {}
        }
    }
    let mut all = vec![q.url.as_str()];
    all.extend(q.query.values().chain(q.headers.values()).map(String::as_str));
    match &q.body {
        Some(RequestBody::Json(v)) => texts(v, &mut all),
        Some(RequestBody::Form(f)) => all.extend(f.values().map(String::as_str)),
        Some(RequestBody::Raw(s)) => all.push(s),
        None => {}
    }
    all
}

pub(crate) fn places(template: &str) -> Vec<&str> {
    let parts = crate::template::parts(template).unwrap_or_default();
    parts
        .into_iter()
        .filter_map(|p| match p {
            crate::template::Part::Place(name) => Some(name),
            crate::template::Part::Text(_) => None,
        })
        .collect()
}

fn fill_json(v: &Value, vars: &Vars) -> Option<Value> {
    Some(match v {
        Value::String(s) => Value::String(vars.plain(s)?),
        Value::Array(a) => Value::Array(a.iter().map(|v| fill_json(v, vars)).collect::<Option<_>>()?),
        Value::Object(o) => {
            let filled = o.iter().map(|(k, v)| Some((k.clone(), fill_json(v, vars)?)));
            Value::Object(filled.collect::<Option<_>>()?)
        }
        other => other.clone(),
    })
}

pub(crate) fn fill(q: &SourceRequest, vars: &Vars) -> Result<Filled, SourceError> {
    let refuse = |what: &str| SourceError::with(Problem::NotAccepted, what);
    let each = |m: &BTreeMap<String, String>, what: &str| {
        let filled = m.iter().map(|(k, v)| Some((k.clone(), vars.plain(v)?)));
        filled.collect::<Option<Vec<_>>>().ok_or_else(|| refuse(what))
    };
    let mut url = Url::parse(&address(&q.url, vars)?).map_err(|_| refuse("url"))?;
    if !q.query.is_empty() {
        // The first page has no cursor, so omit the parameter.
        let first = vars.get(PAGE).is_some_and(str::is_empty);
        let empty = |v: &str| first && places(v) == [PAGE] && vars.plain(v).is_some_and(|v| v.is_empty());
        let mut pairs = each(&q.query, "query")?;
        pairs.retain(|(k, _)| !q.query.get(k).is_some_and(|v| empty(v)));
        if !pairs.is_empty() {
            url.query_pairs_mut().extend_pairs(pairs);
        }
    }
    url.set_fragment(None);
    let mut headers = each(&q.headers, "headers")?;
    // CR/LF would allow header injection.
    if headers.iter().any(|(_, v)| v.contains(char::is_control)) {
        return Err(refuse("headers"));
    }
    let mut kind = |name: &str| {
        if !headers
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case("content-type"))
        {
            headers.push(("Content-Type".to_owned(), name.to_owned()));
        }
    };
    let body = match &q.body {
        Some(RequestBody::Json(v)) => {
            kind("application/json");
            Some(
                fill_json(v, vars)
                    .ok_or_else(|| refuse("body"))?
                    .to_string()
                    .into_bytes(),
            )
        }
        Some(RequestBody::Form(f)) => {
            kind("application/x-www-form-urlencoded");
            let mut s = url::form_urlencoded::Serializer::new(String::new());
            Some(s.extend_pairs(each(f, "body")?).finish().into_bytes())
        }
        Some(RequestBody::Raw(s)) => Some(vars.plain(s).ok_or_else(|| refuse("body"))?.into_bytes()),
        None => None,
    };
    Ok(Filled {
        id: q.id.clone(),
        method: q.method,
        url: url.into(),
        headers,
        body,
    })
}

impl Filled {
    /// Cache key of a request, without the API key.
    pub(crate) fn key(&self) -> String {
        format!(
            "{}\n{:?}\n{}\n{:?}\n{}",
            self.id,
            self.method,
            self.url,
            self.headers,
            String::from_utf8_lossy(self.body.as_deref().unwrap_or_default())
        )
    }
}

/// Match quality of a bootstrap entry, higher is better.
fn fits(by: LookupBy, key: &str, value: &str) -> Option<u128> {
    match by {
        LookupBy::DomainSuffix => {
            let key = key.trim_matches('.').to_ascii_lowercase();
            let rest = value.strip_suffix(&key)?;
            (rest.is_empty() || rest.ends_with('.')).then_some(key.len() as u128)
        }
        LookupBy::IpRange => {
            let (network, bits) = key.split_once('/')?;
            let bits: u32 = bits.parse().ok()?;
            let same = match (network.parse().ok()?, value.parse().ok()?) {
                (IpAddr::V4(a), IpAddr::V4(b)) if bits <= 32 => {
                    let differ = u32::from(a) ^ u32::from(b);
                    differ.checked_shr(32 - bits).unwrap_or(0) == 0
                }
                (IpAddr::V6(a), IpAddr::V6(b)) if bits <= 128 => {
                    let differ = u128::from(a) ^ u128::from(b);
                    differ.checked_shr(128 - bits).unwrap_or(0) == 0
                }
                _ => return None,
            };
            same.then_some(bits.into())
        }
        LookupBy::NumberRange => {
            let digits = value.trim_start_matches(|c: char| c.is_ascii_alphabetic());
            let n: u64 = digits.parse().ok()?;
            let (low, high) = key.split_once('-').unwrap_or((key, key));
            let (low, high): (u64, u64) = (low.trim().parse().ok()?, high.trim().parse().ok()?);
            (low..=high)
                .contains(&n)
                .then(|| u128::from(u64::MAX - (high - low)))
        }
    }
}

pub(crate) fn best_server(l: &ServerLookup, list: &Value, value: &str) -> Option<String> {
    let (rows, keys, server) = (path(&l.rows)?, path(&l.keys)?, path(&l.server)?);
    let best = rows
        .query(list)
        .all()
        .into_iter()
        .filter_map(|row| {
            let score = texts(&keys, row)
                .iter()
                .filter_map(|k| fits(l.by, k, value))
                .max()?;
            Some((score, row))
        })
        .max_by_key(|(score, _)| *score)?;
    texts(&server, best.1).into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_closest_entry_wins() {
        use LookupBy::{DomainSuffix as D, IpRange as I, NumberRange as N};
        assert!(fits(D, "co.uk", "a.co.uk") > fits(D, "uk", "a.co.uk"));
        assert!(fits(D, "com", "com").is_some());
        assert_eq!(fits(D, "ample.com", "example.com"), None);
        assert!(fits(I, "192.0.2.0/24", "192.0.2.9") > fits(I, "192.0.0.0/8", "192.0.2.9"));
        assert!(fits(I, "0.0.0.0/0", "192.0.2.9").is_some());
        assert!(fits(I, "2001:db8::/32", "2001:db8::1").is_some());
        for (key, value) in [
            ("192.0.2.0/24", "192.0.3.1"),
            ("192.0.2.0/33", "192.0.2.1"),
            ("::/0", "192.0.2.1"),
            ("x/8", "1.1.1.1"),
        ] {
            assert_eq!(fits(I, key, value), None, "{key}");
        }
        assert!(fits(N, "64496-64511", "AS64500").is_some());
        assert!(fits(N, "64500", "64500") > fits(N, "1-70000", "64500"));
        assert_eq!(fits(N, "9-1", "5"), None);
    }
}
