//! Receives pages from the browser add-on without opening a network port.
//!
//! The browser starts a second instance of the app as its native messaging host ([`relay`]). It forwards one
//! message to the running app over a local pipe or socket ([`Door`]). [`Links`] registers the host with the
//! browsers, on request only.

mod door;
mod frame;
mod links;
mod relay;

pub use door::Door;
pub use links::Links;
pub use relay::{asked_by, relay};
use std::path::PathBuf;

/// Id of our add-on, derived from the key in `addon/manifest.json`.
pub const ADDON: &str = "cdajfioagpbiojfdhfppbhdmhamkonng";
/// Native messaging host name.
pub const HOST: &str = "app.osintgraph.capture";

/// Data folder of the app. Must be the same for the instance started by the browser.
#[must_use]
pub fn home(app: &str) -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join(app))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed test should stop")]

    use super::*;
    use base64::{Engine, prelude::BASE64_STANDARD};
    use sha2::{Digest, Sha256};

    /// Extension id: first 16 bytes of SHA-256 over the public key, written with a-p.
    #[test]
    fn the_id_is_the_one_of_the_add_on() {
        let about: serde_json::Value =
            serde_json::from_str(include_str!("../../../addon/manifest.json")).unwrap();
        let key = BASE64_STANDARD.decode(about["key"].as_str().unwrap()).unwrap();
        let half = |b: u8| char::from(b'a' + b);
        let id: String = Sha256::digest(key)
            .iter()
            .take(16)
            .flat_map(|b| [half(b >> 4), half(b & 15)])
            .collect();
        assert_eq!(id, ADDON);
    }
}
