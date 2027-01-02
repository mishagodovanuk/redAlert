//! Optional online map tiles.
//!
//! The tile server learns which area is viewed. Tiles are therefore opt-in, limited to the visible area, and
//! purged when the option is turned off.

use crate::{
    CacheKey, CaseError, Engine, HttpReply, HttpRequest, LibraryError, Problem, Reply, ReplyCache,
    SourceError, is_local_name, is_public, origin,
};
use osint_model::{EntityType, InvalidValue, RequestMethod, holds_key};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicI64, AtomicU64, Ordering::Relaxed},
    },
    time::Duration,
};
use tokio::{
    sync::{Semaphore, SemaphorePermit},
    task::spawn_blocking,
};
use url::Host;

const LARGEST: usize = 2 << 20;
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// Limits for the lifetime named by the provider. Free ones ask for at least a week.
const SHORTEST: Duration = DAY.saturating_mul(7);
const LONGEST: Duration = DAY.saturating_mul(30);
/// Tiles are deleted this long after the provider last confirmed them.
const KEEP: Duration = DAY.saturating_mul(60);
/// An ETag is sent back, so it could identify the user. Real ones are short.
const LONGEST_MARK: usize = 128;
const AT_ONCE: usize = 6;
const PATIENCE: Duration = Duration::from_secs(20);
/// Back-off after a refusal without `Retry-After`.
const REST: Duration = Duration::from_secs(30);
const LONGEST_REST: Duration = Duration::from_secs(60 * 60);
const HELD: usize = 32 << 20;
/// Deepest zoom level.
const DEEPEST: u8 = 22;

/// Tile provider, off by default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct OnlineMap {
    #[serde(default)]
    pub on: bool,
    /// URL template with `{z}`, `{x}` and `{y}`.
    #[serde(default)]
    pub address: String,
    /// Attribution, always visible on the map.
    #[serde(default)]
    pub credit: String,
    #[serde(default)]
    pub credit_page: Option<String>,
    #[serde(default)]
    pub deepest: u8,
}

/// Tile coordinates, 2^z by 2^z per level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TileAt {
    pub z: u8,
    pub x: u32,
    pub y: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tile {
    pub body: Arc<[u8]>,
    /// Due for [`Engine::renew_tile`].
    pub old: bool,
}

fn millis(d: Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX)
}

/// Validity of a tile, stored in front of its body. So both are always deleted together.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Head {
    /// Unix ms.
    ask_at: i64,
    etag: Option<String>,
    modified: Option<String>,
}

fn is_etag(text: &str) -> bool {
    let quoted = text.strip_prefix("W/").unwrap_or(text);
    text.len() <= LONGEST_MARK
        && quoted.len() >= 2
        && quoted.starts_with('"')
        && quoted.ends_with('"')
        && text.bytes().all(|b| b.is_ascii_graphic())
}

impl Head {
    fn of(reply: &HttpReply, now: i64) -> Self {
        let fresh = reply.fresh_for.unwrap_or_default().clamp(SHORTEST, LONGEST);
        Self {
            ask_at: now.saturating_add(millis(fresh)),
            etag: reply.etag.clone().filter(|e| is_etag(e)),
            modified: reply.last_modified.clone().filter(|m| m.len() <= LONGEST_MARK),
        }
    }

    /// Makes the request conditional.
    fn headers(&self) -> Vec<(String, String)> {
        let header = |name: &str, value: &String| vec![(name.to_owned(), value.clone())];
        match (&self.etag, &self.modified) {
            (Some(e), _) => header("If-None-Match", e),
            (None, Some(m)) => header("If-Modified-Since", m),
            (None, None) => Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Kept {
    head: Head,
    body: Arc<[u8]>,
    /// Last confirmed by the provider, Unix ms.
    fetched_at: i64,
}

impl Kept {
    fn pack(&self) -> Option<Reply> {
        let mut all = serde_json::to_vec(&self.head).ok()?;
        all.push(b'\n');
        all.extend_from_slice(&self.body);
        Some(Reply {
            body: all.into(),
            fetched_at: self.fetched_at,
        })
    }

    fn unpack(reply: &Reply) -> Option<Self> {
        let end = reply.body.iter().position(|b| *b == b'\n')?;
        let (head, body) = reply.body.split_at(end);
        Some(Self {
            head: serde_json::from_slice(head).ok()?,
            body: body.get(1..)?.into(),
            fetched_at: reply.fetched_at,
        })
    }
}

enum Answer {
    Same(HttpReply),
    Picture(HttpReply),
}

fn is_local(url: &url::Url) -> bool {
    match url.host() {
        Some(Host::Domain(n)) => is_local_name(n),
        Some(Host::Ipv4(a)) => !is_public(a.into()),
        Some(Host::Ipv6(a)) => !is_public(a.into()),
        None => false,
    }
}

impl OnlineMap {
    fn fill(&self, at: TileAt) -> String {
        self.address
            .replace("{z}", &at.z.to_string())
            .replace("{x}", &at.x.to_string())
            .replace("{y}", &at.y.to_string())
    }

    /// Tile URL and whether it is a local address.
    fn url(&self, at: TileAt) -> Result<(String, bool), InvalidValue> {
        let text = self.fill(at);
        let url = url::Url::parse(&text).map_err(|_| InvalidValue)?;
        Ok((text, is_local(&url)))
    }

    pub fn checked(&self) -> Result<Self, LibraryError> {
        let page = self
            .credit_page
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty());
        let map = Self {
            on: self.on,
            address: self.address.trim().to_owned(),
            credit: self.credit.trim().to_owned(),
            credit_page: page.map(str::to_owned),
            deepest: self.deepest,
        };
        if holds_key(&map.address) || page.is_some_and(holds_key) {
            return Err(LibraryError::NotAllowed);
        }
        let page_works = page.is_none_or(|p| origin(p).is_some());
        let complete = !map.address.is_empty() && !map.credit.is_empty() && map.deepest > 0;
        let fits = map.credit.chars().count() <= 200 && map.deepest <= DEEPEST && page_works;
        if !fits || (map.on && !complete) || (!map.address.is_empty() && !map.leads_somewhere()) {
            return Err(InvalidValue.into());
        }
        Ok(map)
    }

    /// The template has to contain all placeholders and a fixed host.
    fn leads_somewhere(&self) -> bool {
        let each_once = ["{z}", "{x}", "{y}"]
            .iter()
            .all(|p| self.address.matches(p).count() == 1);
        let url = |n: u8| {
            url::Url::parse(&self.fill(TileAt {
                z: n,
                x: n.into(),
                y: n.into(),
            }))
            .ok()
        };
        let (Some(one), Some(two)) = (url(1), url(2)) else {
            return false;
        };
        each_once
            && self.address.matches(['{', '}']).count() == 6
            && one.host_str().is_some_and(|h| !h.is_empty())
            && one.origin() == two.origin()
            && one.username().is_empty()
            && one.password().is_none()
            && one.fragment().is_none()
            // Plain HTTP would expose the viewed area.
            && (one.scheme() == "https" || (one.scheme() == "http" && is_local(&one)))
    }
}

/// LRU cache in memory.
#[derive(Default)]
struct Held {
    all: HashMap<String, Kept>,
    order: VecDeque<String>,
    size: usize,
}

impl Held {
    fn put(&mut self, url: &str, tile: Kept) {
        self.size += tile.body.len();
        match self.all.insert(url.to_owned(), tile) {
            Some(old) => self.size -= old.body.len(),
            None => self.order.push_back(url.to_owned()),
        }
        while self.size > HELD
            && let Some(first) = self.order.pop_front()
        {
            self.size -= self.all.remove(&first).map_or(0, |r| r.body.len());
        }
    }
}

pub(crate) struct Tiles {
    disk: Option<Arc<dyn ReplyCache>>,
    held: Mutex<Held>,
    at_once: Semaphore,
    rest_until: AtomicI64,
    /// Generation counter. Requests from before a purge are not cached.
    round: AtomicU64,
    keeping: Mutex<()>,
}

fn key(url: &str) -> CacheKey {
    CacheKey {
        source: "map".to_owned(),
        // Format of the entry. 0 had no head.
        revision: 1,
        kind: EntityType::LOCATION,
        value: url.to_owned(),
        request: String::new(),
    }
}

/// Only accept images, whatever the server sends.
fn is_picture(body: &[u8]) -> bool {
    body.starts_with(b"\x89PNG\r\n\x1a\n")
        || body.starts_with(b"\xff\xd8\xff")
        || (body.starts_with(b"RIFF") && body.get(8..12) == Some(b"WEBP"))
}

impl Tiles {
    pub fn new(disk: Option<Arc<dyn ReplyCache>>) -> Self {
        Self {
            disk,
            held: Mutex::default(),
            at_once: Semaphore::new(AT_ONCE),
            rest_until: AtomicI64::new(0),
            round: AtomicU64::new(0),
            keeping: Mutex::default(),
        }
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn find(&self, url: &str, now: i64) -> Option<Kept> {
        let good = |t: &Kept| (0..millis(KEEP)).contains(&now.saturating_sub(t.fetched_at));
        if let Some(t) = self.held().all.get(url).filter(|t| good(t)) {
            return Some(t.clone());
        }
        let tile = Kept::unpack(&self.disk.as_ref()?.get(&key(url), now)?)?;
        self.held().put(url, tile.clone());
        Some(tile)
    }

    fn next_round(&self) -> MutexGuard<'_, ()> {
        self.round.fetch_add(1, Relaxed);
        let keeping = self.keeping.lock().unwrap_or_else(PoisonError::into_inner);
        *self.held() = Held::default();
        keeping
    }

    pub fn close(&self) {
        drop(self.next_round());
    }

    pub fn forget(&self) -> Result<(), CaseError> {
        let _keeping = self.next_round();
        self.disk.as_ref().map_or(Ok(()), |d| d.clear())
    }

    /// Caches a tile of the current generation. Memory only if `quiet`.
    fn keep(&self, url: &str, tile: Kept, round: u64, quiet: bool) {
        let _keeping = self.keeping.lock().unwrap_or_else(PoisonError::into_inner);
        if self.round.load(Relaxed) != round {
            return;
        }
        if let Some((disk, packed)) = self.disk.as_ref().filter(|_| !quiet).zip(tile.pack()) {
            disk.put(&key(url), &packed, KEEP);
        }
        self.held().put(url, tile);
    }
}

impl Engine {
    pub fn online_map(&self) -> Result<OnlineMap, LibraryError> {
        self.library()?.online_map()
    }

    /// Changes the provider and purges the cache.
    pub async fn set_online_map(&self, map: &OnlineMap) -> Result<OnlineMap, LibraryError> {
        let map = map.checked()?;
        let library = self.library_shared()?;
        let (tiles, next) = (Arc::clone(&self.tiles), map.clone());
        let done = spawn_blocking(move || {
            // An unreadable setting counts as changed.
            let same = library.online_map().is_ok_and(|b| b.address == next.address);
            library.set_online_map(&next)?;
            tiles.rest_until.store(0, Relaxed);
            if next.on && same {
                return Ok(());
            }
            tiles.forget().map_err(|e| LibraryError::Storage(Box::new(e)))
        });
        done.await.map_err(|e| LibraryError::Storage(Box::new(e)))??;
        Ok(map)
    }

    /// Returns a map tile. One that is due for renewal is returned as it is.
    ///
    /// Fails unless the option is on. Providers that refuse are left alone for a while.
    pub async fn tile(&self, at: TileAt) -> Result<Tile, LibraryError> {
        let round = self.tiles.round.load(Relaxed);
        let (map, url, allow_local) = self.place(at)?;
        if let Some(kept) = self.kept_tile(&url).await {
            let old = kept.head.ask_at <= self.clock.now();
            return Ok(Tile { body: kept.body, old });
        }
        let _turn = self.turn(&map).await?;
        let answer = self.fetch(&url, allow_local, &Head::default()).await;
        let reply = match answer.map_err(LibraryError::Download)? {
            Answer::Picture(r) => r,
            Answer::Same(_) => return Err(LibraryError::Download(Problem::BadReply.into())),
        };
        let now = self.clock.now();
        let tile = Kept {
            head: Head::of(&reply, now),
            body: reply.body.into(),
            fetched_at: now,
        };
        let body = Arc::clone(&tile.body);
        self.keep_tile(url, tile, round).await;
        Ok(Tile { body, old: false })
    }

    /// Asks the provider whether an old tile changed. Returns whether there is a new one.
    ///
    /// Does nothing if the tile isn't due.
    pub async fn renew_tile(&self, at: TileAt) -> Result<bool, LibraryError> {
        let round = self.tiles.round.load(Relaxed);
        let (map, url, allow_local) = self.place(at)?;
        let due = |t: &Kept| t.head.ask_at <= self.clock.now();
        if !self.kept_tile(&url).await.is_some_and(|t| due(&t)) {
            return Ok(false);
        }
        let _turn = self.turn(&map).await?;
        // May have been renewed while queued.
        let Some(mut tile) = self.kept_tile(&url).await.filter(due) else {
            return Ok(false);
        };
        let answer = self.fetch(&url, allow_local, &tile.head).await;
        let now = self.clock.now();
        let (changed, done) = match answer {
            Ok(Answer::Same(reply)) => {
                let head = Head::of(&reply, now);
                tile.head = Head {
                    ask_at: head.ask_at,
                    etag: head.etag.or(tile.head.etag),
                    modified: head.modified.or(tile.head.modified),
                };
                tile.fetched_at = now;
                (false, Ok(()))
            }
            Ok(Answer::Picture(reply)) => {
                tile.head = Head::of(&reply, now);
                let changed = reply.body != *tile.body;
                tile.body = reply.body.into();
                tile.fetched_at = now;
                (changed, Ok(()))
            }
            Err(e) => {
                // The provider works but has no usable tile. Don't ask on every view.
                if e.problem == Problem::BadReply {
                    tile.head.ask_at = now.saturating_add(millis(DAY));
                }
                (false, Err(LibraryError::Download(e)))
            }
        };
        self.keep_tile(url, tile, round).await;
        done.map(|()| changed)
    }

    /// Checks the setting and the coordinates. Returns the URL and whether it is a local address.
    fn place(&self, at: TileAt) -> Result<(OnlineMap, String, bool), LibraryError> {
        let map = self.online_map()?;
        if !map.on {
            return Err(LibraryError::NotAllowed);
        }
        let side = 1_u32.checked_shl(at.z.into()).unwrap_or(0);
        if at.z > map.deepest || at.x >= side || at.y >= side {
            return Err(InvalidValue.into());
        }
        let (url, allow_local) = map.url(at)?;
        Ok((map, url, allow_local))
    }

    async fn kept_tile(&self, url: &str) -> Option<Kept> {
        let (tiles, url, now) = (Arc::clone(&self.tiles), url.to_owned(), self.clock.now());
        spawn_blocking(move || tiles.find(&url, now)).await.ok().flatten()
    }

    async fn keep_tile(&self, url: String, tile: Kept, round: u64) {
        // Protected case: don't write tiles to disk, they would reveal the location.
        let quiet = self.case().is_ok_and(|c| c.is_protected());
        let tiles = Arc::clone(&self.tiles);
        // Cache errors are not fatal.
        drop(spawn_blocking(move || tiles.keep(&url, tile, round, quiet)).await);
    }

    /// Waits for a free slot.
    async fn turn(&self, map: &OnlineMap) -> Result<SemaphorePermit<'_>, LibraryError> {
        let failed = |p: Problem| LibraryError::Download(p.into());
        let turn = self.tiles.at_once.acquire().await;
        let turn = turn.map_err(|_| failed(Problem::Cancelled))?;
        // Check again, as the state may have changed while queued.
        if self.online_map()? != *map {
            return Err(LibraryError::NotAllowed);
        }
        if self.clock.now() < self.tiles.rest_until.load(Relaxed) {
            return Err(failed(Problem::RateLimited));
        }
        Ok(turn)
    }

    async fn fetch(&self, url: &str, allow_local: bool, head: &Head) -> Result<Answer, SourceError> {
        let http = self.http.as_deref().ok_or(Problem::Unavailable)?;
        let headers = head.headers();
        let conditional = !headers.is_empty();
        let request = HttpRequest {
            method: RequestMethod::Get,
            url: url.to_owned(),
            headers,
            body: None,
            allow_local,
            largest: LARGEST,
        };
        let reply = tokio::time::timeout(PATIENCE, http.send(request)).await;
        let reply = reply.unwrap_or_else(|_| Err(Problem::TimedOut.into()));
        let (problem, wait) = match reply {
            Ok(r) if r.status == 200 && is_picture(&r.body) => return Ok(Answer::Picture(r)),
            Ok(r) if r.status == 304 && conditional => return Ok(Answer::Same(r)),
            // Many providers return 404 for empty areas.
            Ok(r) if matches!(r.status, 200 | 204 | 404) => return Err(Problem::BadReply.into()),
            Ok(r) => (Problem::Refused.into(), r.retry_after),
            Err(e) => (e, None),
        };
        let wait = millis(wait.unwrap_or(REST).min(LONGEST_REST));
        let until = self.clock.now().saturating_add(wait);
        self.tiles.rest_until.fetch_max(until, Relaxed);
        Err(problem)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed test should stop")]

    use super::*;
    use proptest::prelude::*;

    fn map(address: &str) -> OnlineMap {
        OnlineMap {
            on: true,
            address: address.to_owned(),
            credit: "Somebody".to_owned(),
            credit_page: None,
            deepest: 19,
        }
    }

    #[test]
    fn an_address_is_checked_before_it_counts() {
        for good in [
            "https://tiles.example/{z}/{x}/{y}.png",
            "https://tiles.example/?l={z}&c={x}&r={y}",
            "http://localhost:8080/{z}/{x}/{y}.png",
            "http://192.168.1.5/{z}/{x}/{y}.png",
        ] {
            assert!(map(good).checked().is_ok(), "{good}");
        }
        for bad in [
            "",
            "tiles.example/{z}/{x}/{y}.png",
            "http://tiles.example/{z}/{x}/{y}.png",
            "file:///{z}/{x}/{y}.png",
            "https://tiles.example/{z}/{x}.png",
            "https://tiles.example/{z}/{x}/{y}/{y}.png",
            "https://{s}.tiles.example/{z}/{x}/{y}.png",
            "https://{x}.tiles.example/{z}/{y}.png",
            "https://tiles.example/{z}/{x}/{y}.png#a",
        ] {
            let e = map(bad).checked().unwrap_err();
            assert!(matches!(e, LibraryError::InvalidValue(_)), "{bad}");
        }
        for key in [
            "https://me:pass@tiles.example/{z}/{x}/{y}.png",
            "https://tiles.example/{z}/{x}/{y}.png?access_token=abc",
        ] {
            let e = map(key).checked().unwrap_err();
            assert!(matches!(e, LibraryError::NotAllowed), "{key}");
        }
    }

    #[test]
    fn it_can_be_off_and_empty_but_not_on_without_a_credit() {
        assert_eq!(OnlineMap::default().checked().unwrap(), OnlineMap::default());
        let mut m = map("https://tiles.example/{z}/{x}/{y}.png");
        m.credit = " ".to_owned();
        assert!(m.checked().is_err());
        m.on = false;
        assert!(m.checked().is_ok());
        m.credit_page = Some("javascript:alert(1)".to_owned());
        assert!(m.checked().is_err());
    }

    #[test]
    fn memory_has_an_end() {
        let mut held = Held::default();
        let tile = || Kept {
            head: Head::default(),
            body: vec![0; HELD / 4].into(),
            fetched_at: 0,
        };
        for url in ["a", "b", "b", "c", "d", "e"] {
            held.put(url, tile());
        }
        assert!(!held.all.contains_key("a"));
        assert_eq!((held.all.len(), held.order.len(), held.size), (4, 4, HELD));
    }

    #[test]
    fn only_short_and_regular_marks_are_kept() {
        for good in ["\"5f-a1\"", "W/\"5f\"", "\"\""] {
            assert!(is_etag(good), "{good}");
        }
        let long = format!("\"{}\"", "x".repeat(LONGEST_MARK));
        for bad in ["", "\"", "5f", "w/\"5f\"", "\"a\u{e9}\"", "\"a\r\nX: y\"", &long] {
            assert!(!is_etag(bad), "{bad}");
        }
    }

    proptest! {
        #[test]
        fn a_tile_is_read_back_as_it_was(
            body: Vec<u8>, ask_at: i64, fetched_at: i64, etag: Option<String>, modified: Option<String>,
        ) {
            let tile = Kept { head: Head { ask_at, etag, modified }, body: body.into(), fetched_at };
            prop_assert_eq!(Kept::unpack(&tile.pack().unwrap()), Some(tile));
        }

        #[test]
        fn what_is_accepted_always_asks_the_same_place(
            address in "(https|http)://[a-z{}.@:0-9]{1,14}/[a-z{}/?=&#]{0,12}(\\{z\\}/\\{x\\}/\\{y\\})?[a-z{}.?#]{0,6}",
            (z, x, y) in (0_u8..=22, any::<u32>(), any::<u32>()),
        ) {
            if let Ok(m) = map(&address).checked() {
                let at = |at| url::Url::parse(&m.url(at).unwrap().0).unwrap().origin();
                prop_assert_eq!(at(TileAt { z, x, y }), at(TileAt { z: 0, x: 0, y: 0 }));
                prop_assert_eq!(m.checked().unwrap(), m);
            }
        }
    }
}
