//! Adapters for HTTP, DNS and the OS keychain.

mod dns;
mod http;
mod keys;

pub use http::Web;
#[cfg(fuzzing)]
#[doc(hidden)]
pub use http::fuzz_retry_after;
pub use keys::{Keychain, SessionKeys, keys};
