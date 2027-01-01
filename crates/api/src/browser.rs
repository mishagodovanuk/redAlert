//! Messages between the browser add-on and the app.
//!
//! Kept separate from the API on purpose: the add-on can submit a page and check that the app is running, but
//! learns nothing about cases.

use crate::Api;
use osint_engine::{NewCapture, NotTaken};
use serde::{Deserialize, Serialize};

pub const BROWSER_PROTOCOL: u32 = 1;

/// 20 MB picture as Base64 plus text.
pub const LARGEST_BROWSER_MESSAGE: usize = 40 << 20;

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Said {
    Hello,
    Page {
        page: String,
        title: String,
        picture: Option<String>,
        text: Option<String>,
        selected: bool,
    },
}

#[derive(Debug, Deserialize)]
struct Message {
    protocol: u32,
    said: serde_json::Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum BrowserReply {
    Ready,
    Waiting,
    Closed,
    Refused,
    TooLarge,
    Full,
    OtherVersion,
}

impl BrowserReply {
    #[must_use]
    pub fn write(self) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({ "protocol": BROWSER_PROTOCOL, "reply": self }))
            .unwrap_or_default()
    }
}

impl From<NotTaken> for BrowserReply {
    fn from(why: NotTaken) -> Self {
        match why {
            NotTaken::Refused => Self::Refused,
            NotTaken::TooLarge => Self::TooLarge,
            NotTaken::Full => Self::Full,
        }
    }
}

impl Api {
    /// Handles a message. Never fails, and never reveals anything about a case.
    #[must_use]
    pub fn from_browser(&self, message: &[u8]) -> BrowserReply {
        if message.len() > LARGEST_BROWSER_MESSAGE {
            return BrowserReply::TooLarge;
        }
        let Ok(message) = serde_json::from_slice::<Message>(message) else {
            return BrowserReply::Refused;
        };
        if message.protocol != BROWSER_PROTOCOL {
            return BrowserReply::OtherVersion;
        }
        match serde_json::from_value(message.said) {
            Err(_) => BrowserReply::Refused,
            Ok(Said::Hello) => BrowserReply::Ready,
            Ok(Said::Page {
                page,
                title,
                picture,
                text,
                selected,
            }) => {
                let page = NewCapture {
                    page,
                    title,
                    picture,
                    text,
                };
                match self.engine.page_arrived(page, selected) {
                    Ok(_) => BrowserReply::Waiting,
                    Err(why) => why.into(),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use osint_engine::Engine;
    use serde_json::json;

    fn hear(api: &Api, message: &serde_json::Value) -> BrowserReply {
        api.from_browser(message.to_string().as_bytes())
    }

    #[test]
    fn the_add_on_can_only_hand_over_a_page() {
        let api = Api::new(Engine::default());
        let page = json!({ "op": "page", "page": "https://a.example/", "title": "A", "picture": null, "text": "x", "selected": false });
        assert_eq!(
            hear(&api, &json!({ "protocol": 1, "said": { "op": "hello" } })),
            BrowserReply::Ready
        );
        assert_eq!(
            hear(&api, &json!({ "protocol": 1, "said": page })),
            BrowserReply::Waiting
        );
        assert_eq!(
            hear(&api, &json!({ "protocol": 2, "said": { "op": "other" } })),
            BrowserReply::OtherVersion
        );
        let mut more = page;
        if let Some(m) = more.as_object_mut() {
            m.insert("entity".to_owned(), json!(1));
        }
        for bad in [
            json!({ "protocol": 1, "said": more }),
            json!({ "protocol": 1, "said": { "op": "case.list" } }),
            json!({ "op": "case.list" }),
            json!([]),
        ] {
            assert_eq!(hear(&api, &bad), BrowserReply::Refused, "{bad}");
        }
        assert_eq!(api.from_browser(b"\xff{"), BrowserReply::Refused);
        assert_eq!(api.engine.waiting_pages().len(), 1);
    }

    #[test]
    fn a_reply_reads_the_same_forever() {
        assert_eq!(
            BrowserReply::OtherVersion.write(),
            br#"{"protocol":1,"reply":"other_version"}"#
        );
    }
}
