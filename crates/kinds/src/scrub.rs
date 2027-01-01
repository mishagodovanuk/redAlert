//! Redacts keys echoed back by a source.

use base64::{Engine, engine::general_purpose::STANDARD};
use osint_engine::Secret;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use regex::bytes::{NoExpand, Regex};

/// Matches a key in all its encodings.
#[derive(Debug, Default)]
pub(crate) struct Scrub(Option<Regex>);

/// Shortest part of `name:password` that is searched on its own.
const SHORTEST: usize = 8;

impl Scrub {
    pub fn new(secret: &Secret) -> Self {
        let whole = secret.reveal();
        let password = whole
            .split_once(':')
            .map(|(_, p)| p)
            .filter(|p| p.len() >= SHORTEST);
        let mut forms: Vec<String> = Vec::new();
        for s in std::iter::once(whole).chain(password) {
            let json = serde_json::to_string(s).unwrap_or_default();
            let query: String = url::form_urlencoded::byte_serialize(s.as_bytes()).collect();
            forms.extend([
                s.to_owned(),
                json.trim_matches('"').to_owned(),
                query,
                utf8_percent_encode(s, NON_ALPHANUMERIC).to_string(),
                STANDARD.encode(s),
                // Basic auth user name without a password.
                STANDARD.encode(format!("{s}:")),
            ]);
        }
        // Longest first, so no remainder of a longer form is left.
        forms.sort_by_key(|f| std::cmp::Reverse(f.len()));
        forms.dedup();
        let any: Vec<String> = forms
            .iter()
            .filter(|f| !f.is_empty())
            .map(|f| regex::escape(f))
            .collect();
        // Case insensitive because of percent encoding, and some APIs change the case.
        let any = Regex::new(&format!("(?i){}", any.join("|")));
        // Escaped text should always compile. If not, redact everything.
        Self(any.or_else(|_| Regex::new("(?s-u).")).ok())
    }

    pub fn bytes(&self, body: Vec<u8>) -> Vec<u8> {
        match &self.0 {
            Some(r) if r.is_match(&body) => r.replace_all(&body, NoExpand(b"***")).into_owned(),
            _ => body,
        }
    }

    pub fn finds(&self, s: &str) -> bool {
        self.0.as_ref().is_some_and(|r| r.is_match(s.as_bytes()))
    }

    pub fn text(&self, s: &str) -> String {
        String::from_utf8_lossy(&self.bytes(s.as_bytes().to_vec())).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn no_form_of_a_key_survives(key in "[!-~]{8,40}|[a-z]{2,6}:[!-~]{8,20}|\\PC{8,20}") {
            let secret = Secret::new(key.clone());
            let echo = serde_json::json!({ "you sent": key }).to_string()
                + &format!(" {key} {} {} ", STANDARD.encode(&key), STANDARD.encode(format!("{key}:")))
                + url::form_urlencoded::Serializer::new(String::new()).append_pair("k", &key).finish().as_str();
            let clean = Scrub::new(&secret).text(&echo);
            prop_assert!(!clean.contains(&key));
            prop_assert!(!clean.contains(&STANDARD.encode(&key)));
            let as_name = STANDARD.encode(format!("{key}:"));
            prop_assert!(!clean.contains(&as_name));
        }
    }

    #[test]
    fn without_a_key_nothing_changes() {
        assert_eq!(Scrub::default().bytes(b"a\xffb".to_vec()), b"a\xffb");
    }
}
