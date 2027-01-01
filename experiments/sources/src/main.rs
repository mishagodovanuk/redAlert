//! Prototype: can real sources be described by data records only? Not used by the app.
//!
//! Usage: sources-experiment <record.yaml> <value> [saved-reply.json]

use hickory_resolver::{Resolver, proto::rr::RecordType};
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};
use serde_json_path::JsonPath;
use std::collections::{BTreeMap, HashMap, HashSet};

type Res<T> = Result<T, Box<dyn std::error::Error>>;
const LARGEST_REPLY: usize = 10 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    name: String,
    kind: Kind,
    accepts: Vec<String>,
    origin: Option<String>,
    #[serde(default)]
    records: Vec<String>,
    request: Option<Request>,
    #[serde(default)]
    response: Response,
    mapping: Vec<Rule>,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Dns,
    Http,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    url: String,
    #[serde(default)]
    query: BTreeMap<String, String>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default = "thirty")]
    timeout_seconds: u64,
    server_lookup: Option<Lookup>,
}
fn thirty() -> u64 {
    30
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lookup {
    url: String,
    rows: String,
    keys: String,
    server: String,
    #[serde(rename = "match")]
    how: Match,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Match {
    DomainSuffix,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
struct Response {
    nothing_found: Vec<u16>,
    too_many: Vec<u16>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    id: Option<String>,
    each: String,
    value: String,
    #[serde(default)]
    change: Vec<Change>,
    keep_matching: Option<String>,
    skip_matching: Option<String>,
    property: Option<String>,
    #[serde(rename = "type")]
    entity: Option<String>,
    relation: Option<String>,
    from: Option<String>,
    confidence: Option<String>,
    #[serde(default)]
    unique: bool,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Change {
    Lowercase,
    TrimDot,
    SplitLines,
    StripWildcard,
}

impl Change {
    fn apply(self, v: Vec<String>) -> Vec<String> {
        match self {
            Self::Lowercase => v.iter().map(|s| s.to_lowercase()).collect(),
            Self::TrimDot => v.iter().map(|s| s.trim_end_matches('.').to_owned()).collect(),
            Self::SplitLines => v.iter().flat_map(|s| s.lines().map(|l| l.trim().to_owned())).collect(),
            Self::StripWildcard => v.iter().map(|s| s.strip_prefix("*.").unwrap_or(s).to_owned()).collect(),
        }
    }
}

fn text(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), ToOwned::to_owned)
}

fn path(p: &str) -> Res<JsonPath> {
    JsonPath::parse(p).map_err(|e| format!("path {p}: {e}").into())
}

/// Maps a reply to findings.
fn map(rules: &[Rule], input: &str, reply: &Value) -> Res<Vec<String>> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut made: HashMap<(&str, usize), Vec<String>> = HashMap::new();
    for r in rules {
        let (each, value) = (path(&r.each)?, path(&r.value)?);
        // Escape the input, it is data.
        let pattern = |p: &Option<String>| p.as_ref().map(|p| Regex::new(&p.replace("{{input.value}}", &regex::escape(input)))).transpose();
        let (keep, skip) = (pattern(&r.keep_matching)?, pattern(&r.skip_matching)?);
        for (row, item) in each.query(reply).all().into_iter().enumerate() {
            let mut vals: Vec<String> = value.query(item).all().into_iter().map(text).collect();
            for c in &r.change {
                vals = c.apply(vals);
            }
            for v in vals {
                if v.is_empty() || keep.as_ref().is_some_and(|k| !k.is_match(&v)) || skip.as_ref().is_some_and(|k| k.is_match(&v)) {
                    continue;
                }
                if let Some(id) = &r.id {
                    made.entry((id, row)).or_default().push(v.clone());
                }
                let sure = r.confidence.as_deref().unwrap_or("confirmed");
                let parents = match &r.from {
                    Some(f) => made.get(&(f.as_str(), row)).cloned().unwrap_or_default(),
                    None => vec![input.to_owned()],
                };
                for from in parents {
                    if from == v {
                        continue;
                    }
                    let line = match (&r.property, &r.entity) {
                        (Some(p), _) => format!("{from} . {p} = {v}  ({sure})"),
                        (None, Some(t)) => format!("{from} --{}--> [{t}] {v}  ({sure})", r.relation.as_deref().unwrap_or("related to")),
                        (None, None) => return Err("a rule needs a type or a property".into()),
                    };
                    if !r.unique || seen.insert(line.clone()) {
                        out.push(line);
                    }
                }
            }
        }
    }
    Ok(out)
}

/// `Ok(None)`: the source has no data.
async fn fetch(client: &reqwest::Client, q: &Request, codes: &Response, input: &str) -> Res<Option<Value>> {
    let mut url = q.url.clone();
    if let Some(l) = &q.server_lookup {
        let table = get(client.get(&l.url)).await?.1;
        let keys = path(&l.keys)?;
        let server = path(&l.server)?;
        let Match::DomainSuffix = l.how;
        let best = path(&l.rows)?.query(&table).all().into_iter()
            .flat_map(|row| keys.query(row).all().into_iter().map(move |k| (text(k), row)).collect::<Vec<_>>())
            .filter(|(k, _)| input == k || input.ends_with(&format!(".{k}")))
            .max_by_key(|(k, _)| k.len())
            .and_then(|(_, row)| server.query(row).first().map(text));
        let Some(s) = best else { return Err("could not check: no server handles this ending".into()) };
        url = url.replace("{{server}}", &s);
    }
    let fill = |s: &str| s.replace("{{input.value}}", input);
    let mut r = client.get(fill(&url)).timeout(std::time::Duration::from_secs(q.timeout_seconds));
    for (k, v) in &q.headers {
        r = r.header(k, fill(v));
    }
    let query: Vec<_> = q.query.iter().map(|(k, v)| (k, fill(v))).collect();
    if !query.is_empty() {
        r = r.query(&query);
    }
    let (status, body) = get(r).await?;
    if codes.nothing_found.contains(&status) {
        return Ok(None);
    }
    if codes.too_many.contains(&status) {
        return Err("could not check: too many requests".into());
    }
    if !(200..300).contains(&status) {
        return Err(format!("could not check: status {status}").into());
    }
    Ok(Some(body))
}

async fn get(r: reqwest::RequestBuilder) -> Res<(u16, Value)> {
    let mut resp = r.send().await?;
    let status = resp.status().as_u16();
    // Only the status matters. Some servers reset the connection while sending an error page.
    if !(200..300).contains(&status) {
        return Ok((status, Value::Null));
    }
    let mut body = Vec::new();
    while let Some(c) = resp.chunk().await? {
        if body.len() + c.len() > LARGEST_REPLY {
            return Err("could not check: reply too large".into());
        }
        body.extend_from_slice(&c);
    }
    Ok((status, serde_json::from_slice(&body)?))
}

/// DNS answers become rows, so the same mapping applies.
async fn dns(records: &[String], input: &str) -> Res<Option<Value>> {
    let resolver = Resolver::builder_tokio()?.build()?;
    let mut rows = Vec::new();
    for kind in records {
        match resolver.lookup(format!("{input}."), kind.parse::<RecordType>()?).await {
            Ok(l) => {
                for a in l.answers() {
                    let s = a.data.to_string();
                    let (priority, value) = match (kind.as_str(), s.split_once(' ')) {
                        ("MX", Some((p, v))) => (p.parse::<u16>().ok(), v.to_owned()),
                        _ => (None, s),
                    };
                    rows.push(json!({ "type": a.record_type().to_string(), "value": value, "priority": priority }));
                }
            }
            Err(e) if e.is_no_records_found() => {}
            Err(e) => return Err(format!("could not check {kind}: {e}").into()),
        }
    }
    Ok((!rows.is_empty()).then(|| Value::Array(rows)))
}

#[tokio::main]
async fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().collect();
    let [_, file, input, rest @ ..] = args.as_slice() else { return Err("give a record and a value".into()) };
    let rec: Record = serde_saphyr::from_str(&std::fs::read_to_string(file)?)?;
    println!("{} accepts {:?}, origin {:?}", rec.name, rec.accepts, rec.origin);
    let reply = match (rest.first(), rec.kind, &rec.request) {
        (Some(saved), ..) => Some(serde_json::from_str(&std::fs::read_to_string(saved)?)?),
        (None, Kind::Dns, _) => dns(&rec.records, input).await?,
        (None, Kind::Http, Some(q)) => {
            let client = reqwest::Client::builder().user_agent("osint-graph-experiment").build()?;
            fetch(&client, q, &rec.response, input).await?
        }
        (None, Kind::Http, None) => return Err("request is missing".into()),
    };
    let Some(reply) = reply else {
        println!("nothing found");
        return Ok(());
    };
    let found = map(&rec.mapping, input, &reply)?;
    println!("{} findings", found.len());
    for f in found.iter().take(25) {
        println!("  {f}");
    }
    Ok(())
}
