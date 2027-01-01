//! Pages received from the browser add-on, waiting to be assigned (ADR 0047).
//!
//! Memory only: they belong to no case yet, so no password would protect them on disk.

use crate::{CaptureKept, CapturePicture, CaseError, Engine, NewCapture, picture_to_show};
use osint_model::{CaptureId, CaptureWay, EntityId};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{MutexGuard, PoisonError},
};

const MOST_WAITING: usize = 20;
const MOST_BYTES: usize = 100 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Browser {
    Chrome,
    Edge,
}

impl Browser {
    pub const ALL: [Self; 2] = [Self::Chrome, Self::Edge];
}

/// Registers the native messaging host with the browsers.
pub trait BrowserLinks: Send + Sync {
    /// Whether the browser points to this copy of the app.
    fn is_connected(&self, browser: Browser) -> bool;
    fn connect(&self, browser: Browser, on: bool) -> std::io::Result<()>;
    /// Folder of the bundled add-on.
    fn addon(&self) -> Option<PathBuf>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct BrowserRow {
    pub browser: Browser,
    pub connected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct BrowserState {
    /// `None` if the add-on isn't bundled.
    pub addon: Option<String>,
    pub browsers: Vec<BrowserRow>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, type = "number"))]
pub struct WaitingId(pub u64);

/// Waiting page, without picture and text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct WaitingPage {
    pub id: WaitingId,
    pub page: String,
    pub title: String,
    /// Unix ms.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub at: i64,
}

/// Waiting page with its content. All of it is untrusted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct WaitingContent {
    pub row: WaitingPage,
    pub picture: Option<CapturePicture>,
    /// Full text or the selection. Render as text, never as HTML.
    pub text: Option<String>,
    pub selected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NotTaken {
    Refused,
    TooLarge,
    Full,
}

struct Waiting {
    row: WaitingPage,
    kept: CaptureKept,
    selected: bool,
}

#[derive(Default)]
pub(crate) struct Inbox(Vec<Waiting>);

fn size(kept: &CaptureKept) -> usize {
    kept.picture.as_ref().map_or(0, Vec::len) + kept.text.as_ref().map_or(0, String::len)
}

impl Engine {
    fn inbox(&self) -> MutexGuard<'_, Inbox> {
        self.inbox.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Queues a page from the add-on. Write-only: the add-on can't read or change a case.
    pub fn page_arrived(&self, page: NewCapture, selected: bool) -> Result<WaitingId, NotTaken> {
        let mut kept = page.check(CaptureWay::Browser).map_err(|e| match e {
            CaseError::TooLarge => NotTaken::TooLarge,
            _ => NotTaken::Refused,
        })?;
        let at = self.clock.now();
        // Use the time of arrival, not of saving.
        kept.at = Some(at);
        let id = WaitingId(self.counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        {
            let Inbox(all) = &mut *self.inbox();
            let bytes: usize = all.iter().map(|w| size(&w.kept)).sum();
            if all.len() >= MOST_WAITING || bytes + size(&kept) > MOST_BYTES {
                return Err(NotTaken::Full);
            }
            let row = WaitingPage {
                id,
                page: kept.page.clone(),
                title: kept.title.clone(),
                at,
            };
            all.push(Waiting { row, kept, selected });
        }
        self.runs.wake();
        Ok(id)
    }

    #[must_use]
    pub fn waiting_pages(&self) -> Vec<WaitingPage> {
        self.inbox().0.iter().map(|w| w.row.clone()).collect()
    }

    pub fn waiting_page(&self, id: WaitingId) -> Result<WaitingContent, CaseError> {
        let inbox = self.inbox();
        let w = inbox
            .0
            .iter()
            .find(|w| w.row.id == id)
            .ok_or(CaseError::NotFound)?;
        Ok(WaitingContent {
            row: w.row.clone(),
            picture: w.kept.picture.as_deref().and_then(picture_to_show),
            text: w.kept.text.clone(),
            selected: w.selected,
        })
    }

    /// Saves a waiting page as a capture of an entity.
    pub fn keep_waiting_page(&self, id: WaitingId, entity: EntityId) -> Result<CaptureId, CaseError> {
        let case = self.case()?;
        // Held across the save, so a double click can't store it twice.
        let Inbox(all) = &mut *self.inbox();
        let at = all
            .iter()
            .position(|w| w.row.id == id)
            .ok_or(CaseError::NotFound)?;
        let w = all.get(at).ok_or(CaseError::NotFound)?;
        let saved = case.add_capture(entity, &w.kept)?;
        all.remove(at);
        Ok(saved)
    }

    pub fn drop_waiting_page(&self, id: WaitingId) -> Result<(), CaseError> {
        let Inbox(all) = &mut *self.inbox();
        let at = all
            .iter()
            .position(|w| w.row.id == id)
            .ok_or(CaseError::NotFound)?;
        all.remove(at);
        Ok(())
    }

    pub fn browsers(&self) -> Result<BrowserState, CaseError> {
        let links = self.browsers.as_ref().ok_or(CaseError::NotAllowed)?;
        Ok(BrowserState {
            addon: links.addon().map(|p| p.display().to_string()),
            browsers: Browser::ALL
                .map(|browser| BrowserRow {
                    browser,
                    connected: links.is_connected(browser),
                })
                .into(),
        })
    }

    pub fn connect_browser(&self, browser: Browser, on: bool) -> Result<BrowserState, CaseError> {
        let links = self.browsers.as_ref().ok_or(CaseError::NotAllowed)?;
        links
            .connect(browser, on)
            .map_err(|e| CaseError::Storage(Box::new(e)))?;
        self.browsers()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed test should stop")]

    use super::*;

    fn new(page: &str, text: &str) -> NewCapture {
        NewCapture {
            page: page.to_owned(),
            title: "T".to_owned(),
            picture: None,
            text: Some(text.to_owned()),
        }
    }

    #[test]
    fn a_page_waits_without_a_case_until_it_is_let_go() {
        let e = Engine::default();
        let id = e.page_arrived(new("https://a.example/", "one"), true).unwrap();
        assert_eq!(e.waiting_pages().len(), 1);
        let all = e.waiting_page(id).unwrap();
        assert_eq!((all.text.as_deref(), all.selected), (Some("one"), true));
        assert!(matches!(
            e.keep_waiting_page(id, EntityId(1)),
            Err(CaseError::NoneOpen)
        ));
        assert_eq!(e.waiting_pages().len(), 1, "it is not lost");
        e.drop_waiting_page(id).unwrap();
        assert!(matches!(e.waiting_page(id), Err(CaseError::NotFound)));
        assert!(matches!(e.drop_waiting_page(id), Err(CaseError::NotFound)));
    }

    #[test]
    fn what_is_no_page_or_too_much_is_not_taken() {
        let e = Engine::default();
        for page in ["file:///c:/a", "chrome://settings", "javascript:1", ""] {
            assert_eq!(e.page_arrived(new(page, "x"), false), Err(NotTaken::Refused));
        }
        let long = "x".repeat((2 << 20) + 1);
        assert_eq!(
            e.page_arrived(new("https://a.example/", &long), false),
            Err(NotTaken::TooLarge)
        );
        for _ in 0..MOST_WAITING {
            e.page_arrived(new("https://a.example/", "x"), false).unwrap();
        }
        assert_eq!(
            e.page_arrived(new("https://a.example/", "x"), false),
            Err(NotTaken::Full)
        );
        assert_eq!(e.waiting_pages().len(), MOST_WAITING);
    }

    #[tokio::test]
    async fn whoever_follows_the_jobs_hears_of_it() {
        let e = Engine::default();
        let before = e.jobs(0, std::time::Duration::ZERO).await;
        assert_eq!(before.waiting_pages, 0);
        e.page_arrived(new("https://a.example/", "x"), false).unwrap();
        let after = e.jobs(before.version, std::time::Duration::from_secs(5)).await;
        assert!(after.version > before.version);
        assert_eq!(after.waiting_pages, 1);
    }
}
