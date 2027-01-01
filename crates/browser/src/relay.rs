//! Native messaging host: forwards one message and returns the answer.

use crate::{ADDON, door, frame};
use std::{ffi::OsStr, io, path::Path, time::Duration};
use tokio::time::timeout;

const LONGEST_ANSWER: usize = 64 << 10;

/// Whether this process was started by a browser for an add-on, and whether it is ours.
///
/// The first argument is the origin. The browser already checks it against the manifest, but that could have
/// been edited.
#[must_use]
pub fn asked_by(first: Option<&OsStr>) -> Option<bool> {
    let origin = first?.to_str()?.strip_prefix("chrome-extension://")?;
    Some(origin.trim_end_matches('/') == ADDON)
}

/// Forwards a message from stdin to the app using this data folder. `closed` is the answer if the app isn't
/// running, `too_large` if the message exceeds `most` bytes.
pub fn relay(folder: Option<&Path>, most: usize, closed: &[u8], too_large: &[u8]) -> io::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let done = runtime.block_on(async {
        let message = match frame::read(&mut tokio::io::stdin(), most).await {
            Ok(message) => Some(message),
            Err(e) if e.kind() == io::ErrorKind::FileTooLarge => None,
            Err(e) => return Err(e),
        };
        let answer = match (&message, folder) {
            (None, _) => too_large.to_vec(),
            (Some(_), None) => closed.to_vec(),
            (Some(message), Some(folder)) => {
                let answer = timeout(
                    door::PATIENCE + Duration::from_secs(5),
                    door::knock(folder, message, LONGEST_ANSWER),
                );
                answer
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .unwrap_or_else(|| closed.to_vec())
            }
        };
        frame::write(&mut tokio::io::stdout(), &answer).await
    });
    // The stdin thread would block forever.
    runtime.shutdown_background();
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_add_on_is_let_in() {
        let by = |a: &str| asked_by(Some(OsStr::new(a)));
        assert_eq!(by(&format!("chrome-extension://{ADDON}/")), Some(true));
        assert_eq!(
            by("chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/"),
            Some(false)
        );
        assert_eq!(by(&format!("chrome-extension://{ADDON}.example/")), Some(false));
        assert_eq!(by("--read-file"), None);
        assert_eq!(asked_by(None), None);
    }
}
