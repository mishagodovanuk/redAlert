//! Parses `curl` commands as found in API docs or copied from a browser. Nothing is executed.

use crate::{
    check::{RESERVED, asks_the_target},
    template::IN_ADDRESS,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use osint_engine::Draft;
use osint_model::{Contact, EntityType, SourceRecord, detect};
use percent_encoding::utf8_percent_encode;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use url::Url;

const LARGEST: usize = 256 << 10;
const PLACE: &str = "{{input.value}}";
/// Options without an effect here.
const SILENT: &[&str] = &[
    "-s",
    "-S",
    "-L",
    "-v",
    "-i",
    "-f",
    "-N",
    "-#",
    "--silent",
    "--show-error",
    "--location",
    "--verbose",
    "--include",
    "--fail",
    "--compressed",
    "--no-buffer",
    "--progress-bar",
    "--globoff",
    "-g",
    "--http1.1",
    "--http2",
];
/// Options with an argument that we ignore.
const WITH_VALUE: &[&str] = &[
    "-c",
    "-C",
    "-D",
    "-E",
    "-F",
    "-K",
    "-m",
    "-o",
    "-P",
    "-Q",
    "-r",
    "-t",
    "-T",
    "-U",
    "-w",
    "-x",
    "-y",
    "-Y",
    "-z",
    "--cookie-jar",
    "--cert",
    "--form",
    "--config",
    "--max-time",
    "--connect-timeout",
    "--output",
    "--range",
    "--upload-file",
    "--proxy",
    "--proxy-user",
    "--write-out",
    "--retry",
    "--retry-delay",
    "--cacert",
    "--key",
    "--resolve",
    "--interface",
    "--limit-rate",
    "--max-redirs",
    "--form-string",
    "--ciphers",
    "--dump-header",
];

/// Shell-like word splitting. `None` for an unclosed quote.
fn words(text: &str) -> Option<Vec<String>> {
    // `cmd.exe` escapes with "^".
    let windows = text.contains("^\"") || text.lines().any(|l| l.trim_end().ends_with(" ^"));
    let mut plain = String::with_capacity(text.len());
    if windows {
        let mut all = text.chars().peekable();
        while let Some(c) = all.next() {
            match c {
                '^' => match all.next() {
                    Some('\r') => {
                        all.next_if_eq(&'\n');
                        plain.push(' ');
                    }
                    Some('\n') => plain.push(' '),
                    Some(c) => plain.push(c),
                    None => {}
                },
                c => plain.push(c),
            }
        }
    }
    let mut all = if windows { plain.as_str() } else { text }.chars().peekable();
    let mut out = Vec::new();
    let mut word: Option<String> = None;
    while let Some(c) = all.next() {
        match c {
            c if c.is_whitespace() => out.extend(word.take()),
            '\'' if !windows => {
                let w = word.get_or_insert_default();
                loop {
                    match all.next()? {
                        '\'' => break,
                        c => w.push(c),
                    }
                }
            }
            '$' if !windows && all.peek() == Some(&'\'') => {
                all.next();
                let w = word.get_or_insert_default();
                loop {
                    match all.next()? {
                        '\'' => break,
                        '\\' => w.push(match all.next()? {
                            'n' => '\n',
                            'r' => '\r',
                            't' => '\t',
                            'u' => number(&mut all, 4)?,
                            'x' => number(&mut all, 2)?,
                            c => c,
                        }),
                        c => w.push(c),
                    }
                }
            }
            '"' => {
                let w = word.get_or_insert_default();
                loop {
                    match all.next()? {
                        '"' => break,
                        '\\' => match all.next()? {
                            '\n' if !windows => {}
                            c @ ('"' | '\\') => w.push(c),
                            c @ ('$' | '`') if !windows => w.push(c),
                            c => w.extend(['\\', c]),
                        },
                        c => w.push(c),
                    }
                }
            }
            '\\' if !windows => match all.next() {
                Some('\r') => {
                    all.next_if_eq(&'\n');
                }
                Some('\n') | None => {}
                Some(c) => word.get_or_insert_default().push(c),
            },
            c => word.get_or_insert_default().push(c),
        }
    }
    out.extend(word);
    Some(out)
}

fn number(all: &mut impl Iterator<Item = char>, digits: usize) -> Option<char> {
    let hex: String = all.take(digits).collect();
    // Lone surrogate.
    Some(char::from_u32(u32::from_str_radix(&hex, 16).ok()?).unwrap_or('\u{fffd}'))
}

#[derive(Default)]
struct Command {
    url: Option<String>,
    method: Option<String>,
    headers: BTreeMap<String, String>,
    data: Vec<String>,
    in_address: bool,
    left_out: Vec<String>,
}

impl Command {
    /// Header names are case insensitive, last one wins.
    fn header(&mut self, name: &str, value: &str) {
        self.headers.retain(|n, _| !n.eq_ignore_ascii_case(name));
        self.headers.insert(name.to_owned(), value.trim().to_owned());
    }

    fn sign_in(&mut self, who: &str) {
        self.header("Authorization", &format!("Basic {}", STANDARD.encode(who)));
    }

    fn option(&mut self, name: &str, value: &str) {
        match name {
            "-X" | "--request" => self.method = Some(value.to_ascii_uppercase()),
            "-H" | "--header" => match value.split_once(':') {
                Some((n, v)) if !n.trim().is_empty() => self.header(n.trim(), v),
                _ => self.left_out.push(format!("{name} {value}")),
            },
            "-A" | "--user-agent" => self.header("User-Agent", value),
            "-e" | "--referer" => self.header("Referer", value),
            "-b" | "--cookie" => self.header("Cookie", value),
            "-u" | "--user" => self.sign_in(value),
            "--url" => self.url = Some(value.to_owned()),
            // Would read a file.
            "-d" | "--data" | "--data-ascii" | "--data-binary" | "--data-urlencode" | "--json"
                if value.starts_with('@') =>
            {
                self.left_out.push(format!("{name} {value}"));
            }
            "--data-urlencode" => {
                let (n, v) = value.split_once('=').unwrap_or(("", value));
                let coded: String = url::form_urlencoded::byte_serialize(v.as_bytes()).collect();
                self.data.push(if n.is_empty() {
                    coded
                } else {
                    format!("{n}={coded}")
                });
            }
            "--json" => {
                self.header("Content-Type", "application/json");
                self.header("Accept", "application/json");
                self.data.push(value.to_owned());
            }
            _ => self.data.push(value.to_owned()),
        }
    }
}

const READ: &[&str] = &[
    "-X",
    "-H",
    "-A",
    "-e",
    "-b",
    "-u",
    "-d",
    "--request",
    "--header",
    "--user-agent",
    "--referer",
    "--cookie",
    "--user",
    "--url",
    "--data",
    "--data-ascii",
    "--data-binary",
    "--data-raw",
    "--data-urlencode",
    "--json",
];

fn command(text: &str) -> Option<Command> {
    let words = words(text)?;
    let mut words = words.into_iter().skip_while(|w| w == "$");
    let program = words.next()?;
    let program = program.rsplit(['/', '\\']).next()?.to_ascii_lowercase();
    if program != "curl" && program != "curl.exe" {
        return None;
    }
    let mut out = Command::default();
    while let Some(word) = words.next() {
        if word.starts_with("--") {
            let (name, given) = match word.split_once('=') {
                Some((n, v)) => (n.to_owned(), Some(v.to_owned())),
                None => (word, None),
            };
            if READ.contains(&name.as_str()) {
                let value = given.or_else(|| words.next())?;
                out.option(&name, &value);
            } else if name == "--get" {
                out.in_address = true;
            } else if WITH_VALUE.contains(&name.as_str()) {
                let value = given.or_else(|| words.next())?;
                out.left_out.push(format!("{name} {value}"));
            } else if !SILENT.contains(&name.as_str()) {
                out.left_out.push(name);
            }
        } else if word.starts_with('-') && word.len() > 1 {
            // Combined short options, the last one may have its value attached.
            let mut letters = word.chars().skip(1);
            while let Some(c) = letters.next() {
                let name = format!("-{c}");
                let read = READ.contains(&name.as_str());
                if read || WITH_VALUE.contains(&name.as_str()) {
                    let rest: String = letters.by_ref().collect();
                    let value = if rest.is_empty() { words.next()? } else { rest };
                    if read {
                        out.option(&name, &value);
                    } else {
                        out.left_out.push(format!("{name} {value}"));
                    }
                } else if c == 'G' {
                    out.in_address = true;
                } else if !SILENT.contains(&name.as_str()) {
                    out.left_out.push(name);
                }
            }
        } else if out.url.is_none() {
            out.url = Some(word);
        } else {
            out.left_out.push(word);
        }
    }
    Some(out)
}

/// Query or form pairs. `None` for duplicate names, which a record can't represent.
fn pairs(text: &str) -> Option<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for (k, v) in url::form_urlencoded::parse(text.as_bytes()) {
        if k.is_empty() || out.insert(k.into_owned(), v.into_owned()).is_some() {
            return None;
        }
    }
    Some(out)
}

fn place(text: &str, value: &str) -> String {
    if value.is_empty() {
        text.to_owned()
    } else {
        text.replace(value, PLACE)
    }
}

fn place_all(v: &mut Value, value: &str) {
    match v {
        Value::String(s) => *s = place(s, value),
        Value::Array(a) => a.iter_mut().for_each(|v| place_all(v, value)),
        Value::Object(o) => o.values_mut().for_each(|v| place_all(v, value)),
        _ => {}
    }
}

/// Converts a command into a draft. `value` is the sample value to replace. `None` if it can't be parsed.
pub(crate) fn draft(text: &str, value: &str) -> Option<Draft> {
    if text.len() > LARGEST {
        return None;
    }
    let value = value.trim();
    let mut c = command(text.trim())?;
    let address = c.url.take()?;
    let address = if address.contains("://") {
        address
    } else {
        format!("https://{address}")
    };
    let mut url = Url::parse(&address).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?.to_owned();
    if !url.username().is_empty() || url.password().is_some() {
        let raw = format!("{}:{}", url.username(), url.password().unwrap_or_default());
        let who = percent_encoding::percent_decode_str(&raw)
            .decode_utf8_lossy()
            .into_owned();
        c.sign_in(&who);
        url.set_username("").ok()?;
        url.set_password(None).ok()?;
    }
    url.set_fragment(None);
    let mut data = c.data.join("&");
    if c.in_address && !data.is_empty() {
        let all = url
            .query()
            .map_or_else(|| data.clone(), |q| format!("{q}&{data}"));
        url.set_query(Some(&all));
        data.clear();
    }
    let mut query = Map::new();
    if let Some(all) = url.query().and_then(pairs) {
        query = all
            .into_iter()
            .map(|(k, v)| (k, place(&v, value).into()))
            .collect();
        url.set_query(None);
    }
    let coded = utf8_percent_encode(value, IN_ADDRESS).to_string();
    // URLs may encode the value, so search for both forms.
    let (server, rest) = url.as_str().split_at(url[..url::Position::BeforePath].len());
    let mut rest = place(rest, &coded);
    if !rest.contains(PLACE) {
        rest = place(&rest, value);
    }

    let mut request = json!({"id": "main", "query": query});
    let kind = |c: &Command| {
        let found = c
            .headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case("content-type"));
        found.map(|(_, v)| v.to_ascii_lowercase()).unwrap_or_default()
    };
    if !data.is_empty() {
        let kind = kind(&c);
        let json: Option<Value> = serde_json::from_str(&data)
            .ok()
            .filter(|v: &Value| v.is_object() || v.is_array());
        let form = if kind.is_empty() || kind.contains("form-urlencoded") {
            pairs(&data)
        } else {
            None
        };
        let known = if let Some(mut v) = json {
            place_all(&mut v, value);
            request["body"] = json!({"json": v});
            kind.starts_with("application/json")
        } else if let Some(form) = form {
            let form: Map<String, Value> = form
                .into_iter()
                .map(|(k, v)| (k, place(&v, value).into()))
                .collect();
            request["body"] = json!({"form": form});
            true
        } else {
            request["body"] = json!({"raw": place(&data, value)});
            if kind.is_empty() {
                c.header("Content-Type", "application/x-www-form-urlencoded");
            }
            false
        };
        if known {
            c.headers.retain(|n, _| !n.eq_ignore_ascii_case("content-type")); // sent by default
        }
    }
    match c.method.as_deref() {
        Some("GET") => {}
        Some("POST") => request["method"] = "post".into(),
        Some(other) => {
            c.left_out.push(format!("-X {other}"));
            if !data.is_empty() {
                request["method"] = "post".into();
            }
        }
        None if !data.is_empty() => request["method"] = "post".into(),
        None => {}
    }
    let mut headers = Map::new();
    for (name, v) in std::mem::take(&mut c.headers) {
        let low = name.to_ascii_lowercase();
        // Connection and browser headers.
        let foreign = RESERVED.contains(&low.as_str())
            || low.starts_with("sec-")
            || matches!(
                low.as_str(),
                "user-agent" | "accept-encoding" | "priority" | "dnt" | "upgrade-insecure-requests"
            );
        if foreign || v.contains(char::is_control) {
            c.left_out.push(name);
        } else {
            headers.insert(name, place(&v, value).into());
        }
    }
    request["headers"] = headers.into();
    // API docs often use their own domain as the sample value. Only treat the host as the value if it occurs
    // nowhere else.
    let found = rest.contains(PLACE) || request.to_string().contains(PLACE);
    let server = if found {
        server.to_owned()
    } else {
        place(server, value)
    };
    let address = server + &rest;
    let active = asks_the_target(&address);
    request["url"] = address.into();
    let kind = detect(value).into_iter().next().unwrap_or(EntityType::DOMAIN);
    let record: SourceRecord = serde_json::from_value(json!({
        "name": host,
        "kind": "http",
        "input": {"types": [kind]},
        "requests": [request],
    }))
    .ok()?;
    let contact = if active { Contact::Active } else { Contact::Passive };
    Some(Draft {
        record: SourceRecord { contact, ..record },
        left_out: c.left_out,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed test should stop")]

    use super::*;
    use proptest::prelude::*;

    fn request(text: &str, value: &str) -> (Value, Vec<String>) {
        let d = draft(text, value).unwrap();
        (serde_json::to_value(&d.record.requests[0]).unwrap(), d.left_out)
    }

    #[test]
    fn a_command_from_a_guide_becomes_a_request() {
        let text = "curl -sS --request GET \\\n  --url 'https://api.source.example/v1/example.com/hosts?limit=5&q=a%20example.com' \\\n  -H 'X-Api-Key: abc' -H \"Accept: application/json\" --insecure -o out.json";
        let (q, left_out) = request(text, " example.com ");
        assert_eq!(
            q,
            json!({
                "id": "main", "url": "https://api.source.example/v1/{{input.value}}/hosts",
                "query": {"limit": "5", "q": "a {{input.value}}"},
                "headers": {"X-Api-Key": "abc", "Accept": "application/json"},
            })
        );
        assert_eq!(left_out, ["--insecure", "-o out.json"]);
        let d = draft(text, "example.com").unwrap();
        assert_eq!(
            (d.record.name.as_str(), d.record.contact),
            ("api.source.example", Contact::Passive)
        );
        assert_eq!(d.record.input.types, [EntityType::DOMAIN]);
    }

    #[test]
    fn commands_copied_from_browsers_work() {
        let bash = "curl 'https://a.example/find' -H 'sec-ch-ua: \"x\"' -H 'user-agent: Mozilla' -b 'sid=1' --data-raw $'{\"q\":\"it\\'s \\u0031\",\"n\":[1]}' --compressed";
        let (q, left_out) = request(bash, "it's 1");
        assert_eq!(q["method"], "post");
        assert_eq!(q["body"], json!({"json": {"q": "{{input.value}}", "n": [1]}}));
        assert_eq!(q["headers"], json!({"Cookie": "sid=1"}));
        assert_eq!(left_out, ["sec-ch-ua", "user-agent"]);
        let windows = "curl ^\"https://a.example/find?a=1^&b=2^\" ^\r\n  -H ^\"accept: */*^\" ^\r\n  --data-raw ^\"^{^\\^\"q^\\^\":^\\^\"x^\\^\"^}^\"";
        let (q, _) = request(windows, "x");
        assert_eq!(q["query"], json!({"a": "1", "b": "2"}));
        assert_eq!(q["headers"], json!({"accept": "*/*"}));
        assert_eq!(q["body"], json!({"json": {"q": "{{input.value}}"}}));
    }

    #[test]
    fn data_goes_where_curl_puts_it() {
        let (q, _) = request("curl a.example/x -d a=1 -d 'b=x y' --data-urlencode 'c=x&y'", "");
        assert_eq!(q["body"], json!({"form": {"a": "1", "b": "x y", "c": "x&y"}}));
        let (q, _) = request("curl -G a.example/x?z=0 -d a=1", "");
        assert_eq!(q["query"], json!({"z": "0", "a": "1"}));
        assert!(q.get("method").is_none());
        assert!(q.get("body").is_none());
        let (q, _) = request("curl -XPOST a.example -H 'Content-Type: text/plain' -d 'a b'", "");
        assert_eq!(q["body"], json!({"raw": "a b"}));
        assert_eq!(q["headers"], json!({"Content-Type": "text/plain"}));
        let (q, left_out) = request("curl a.example?a=1&a=2 -d @file -X PUT", "");
        assert_eq!(q["url"], "https://a.example/?a=1&a=2");
        assert_eq!(left_out, ["-d @file", "-X PUT"]);
        let (q, _) = request("curl -u me:pw a.example", "");
        assert_eq!(q["headers"], json!({"Authorization": "Basic bWU6cHc="}));
        assert_eq!(
            request("curl https://me:pw@a.example", "").0["headers"],
            q["headers"]
        );
    }

    #[test]
    fn a_command_that_asks_the_target_says_so() {
        let d = draft("curl https://example.com/.well-known/security.txt", "example.com").unwrap();
        assert_eq!(
            d.record.requests[0].url,
            "https://{{input.value}}/.well-known/security.txt"
        );
        assert_eq!(d.record.contact, Contact::Active);
    }

    #[test]
    fn an_api_below_the_value_keeps_its_name() {
        for text in [
            "curl https://api.example.com/hosts?domain=example.com",
            "curl https://api.example.com/hosts/example.com",
            "curl https://api.example.com/hosts -d domain=example.com",
            "curl https://api.example.com/hosts -H 'X-Domain: example.com'",
        ] {
            let d = draft(text, "example.com").unwrap();
            let url = &d.record.requests[0].url;
            assert!(url.starts_with("https://api.example.com/hosts"), "{text}");
            assert_eq!(d.record.contact, Contact::Passive, "{text}");
        }
    }

    #[test]
    fn other_text_is_no_command() {
        for text in [
            "",
            "wget https://a.example",
            "curl",
            "curl 'https://a.example",
            "curl ftp://a.example",
            "curl -H",
        ] {
            assert!(draft(text, "x").is_none(), "{text}");
        }
    }

    proptest! {
        #[test]
        fn quoted_words_stay_whole(all in proptest::collection::vec("[^^\r]{0,12}", 1..5)) {
            let quoted: Vec<String> = all.iter().map(|w| format!("'{}'", w.replace('\'', "'\\''"))).collect();
            prop_assert_eq!(words(&quoted.join(" \\\n ")), Some(all));
        }

        #[test]
        fn no_text_stops_the_app(text in "curl( |-[a-zA-Z]|--data|--url|['\"^\\\\$]|https://a\\.example/|[ -~]){0,20}", value in ".{0,5}") {
            let _ = draft(&text, &value);
        }
    }
}
