//! Messages from the browser add-on.
#![no_main]

use libfuzzer_sys::{Corpus, fuzz_target};
use osint_api::{Api, BrowserReply, Response};
use osint_engine::Engine;
use serde_json::json;

fuzz_target!(init: osint_fuzz::keep_crashes(), |message: &[u8]| -> Corpus {
    let api = Api::new(Engine::default());
    let reply = api.from_browser(message);
    // Answers must always be valid JSON.
    serde_json::from_slice::<serde_json::Value>(&reply.write()).unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let ask = |request| runtime.block_on(api.call(request)).unwrap();
    let Response::InboxList(waiting) = ask(json!({ "op": "inbox.list" })) else { panic!("another answer") };
    assert_eq!(waiting.len(), usize::from(reply == BrowserReply::Waiting));
    let Some(page) = waiting.first() else {
        return if serde_json::from_slice::<serde_json::Value>(message).is_ok() { Corpus::Keep } else { Corpus::Reject };
    };
    assert!(page.page.starts_with("http://") || page.page.starts_with("https://"));
    let Response::InboxGet(_) = ask(json!({ "op": "inbox.get", "args": { "page": page.id } })) else { panic!("another answer") };
    Corpus::Keep
});
