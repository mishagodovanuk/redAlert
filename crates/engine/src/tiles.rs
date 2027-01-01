//! Optional online map tiles.
//!
//! The tile server learns which area is viewed. Tiles are therefore opt-in, limited to the visible area, and
//! purged when the option is turned off.

use crate::{
    CacheKey, CaseError, Engine, HttpRequest, LibraryError, Problem, Reply, ReplyCache, SourceError,
    is_local_name, is_public, origin,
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
use tokio::{sync::Semaphore, task::spawn_blocking};
use url::Host;

const LARGEST: usize = 2 << 20;
/// Tile lifetime. Free providers ask for at least a week.
const KEEP: Duration = Duration::from_secs(7 * 24 * 60 * 60);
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
    all: HashMap<String, Reply>,
    order: VecDeque<String>,
    size: usize,
}

impl Held {
    fn put(&mut self, url: &str, reply: Reply) {
        self.size += reply.body.len();
        match self.all.insert(url.to_owned(), reply) {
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
        revision: 0,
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

    fn find(&self, url: &str, now: i64) -> Option<Reply> {
        let keep = i64::try_from(KEEP.as_millis()).unwrap_or(i64::MAX);
        let good = |r: &Reply| (0..keep).contains(&now.saturating_sub(r.fetched_at));
        if let Some(r) = self.held().all.get(url).filter(|r| good(r)) {
            return Some(r.clone());
        }
        let reply = self.disk.as_ref()?.get(&key(url), now)?;
        self.held().put(url, reply.clone());
        Some(reply)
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
    fn keep(&self, url: &str, reply: Reply, round: u64, quiet: bool) {
        let _keeping = self.keeping.lock().unwrap_or_else(PoisonError::into_inner);
        if self.round.load(Relaxed) != round {
            return;
        }
        if let Some(disk) = self.disk.as_ref().filter(|_| !quiet) {
            disk.put(&key(url), &reply, KEEP);
        }
        self.held().put(url, reply);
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

    /// Returns a map tile.
    ///
    /// Fails unless the option is on. Providers that refuse are left alone for a while.
    pub async fn tile(&self, at: TileAt) -> Result<Arc<[u8]>, LibraryError> {
        let round = self.tiles.round.load(Relaxed);
        let map = self.online_map()?;
        if !map.on {
            return Err(LibraryError::NotAllowed);
        }
        let side = 1_u32.checked_shl(at.z.into()).unwrap_or(0);
        if at.z > map.deepest || at.x >= side || at.y >= side {
            return Err(InvalidValue.into());
        }
        let (url, allow_local) = map.url(at)?;
        let (tiles, wanted, now) = (Arc::clone(&self.tiles), url.clone(), self.clock.now());
        if let Ok(Some(reply)) = spawn_blocking(move || tiles.find(&wanted, now)).await {
            return Ok(reply.body);
        }
        let failed = |p: Problem| LibraryError::Download(p.into());
        let _turn = self
            .tiles
            .at_once
            .acquire()
            .await
            .map_err(|_| failed(Problem::Cancelled))?;
        // Check again, as the state may have changed while queued.
        if self.online_map()? != map {
            return Err(LibraryError::NotAllowed);
        }
        if self.clock.now() < self.tiles.rest_until.load(Relaxed) {
            return Err(failed(Problem::RateLimited));
        }
        let body = self
            .fetch(&url, allow_local)
            .await
            .map_err(LibraryError::Download)?;
        let reply = Reply {
            body: body.into(),
            fetched_at: self.clock.now(),
        };
        // Protected case: don't write tiles to disk, they would reveal the location.
        let quiet = self.case().is_ok_and(|c| c.is_protected());
        let (tiles, kept) = (Arc::clone(&self.tiles), reply.clone());
        // Cache errors are not fatal.
        drop(spawn_blocking(move || tiles.keep(&url, kept, round, quiet)).await);
        Ok(reply.body)
    }

    async fn fetch(&self, url: &str, allow_local: bool) -> Result<Vec<u8>, SourceError> {
        let http = self.http.as_deref().ok_or(Problem::Unavailable)?;
        let request = HttpRequest {
            method: RequestMethod::Get,
            url: url.to_owned(),
            headers: Vec::new(),
            body: None,
            allow_local,
            largest: LARGEST,
        };
        let reply = tokio::time::timeout(PATIENCE, http.send(request)).await;
        let reply = reply.unwrap_or_else(|_| Err(Problem::TimedOut.into()));
        let (problem, wait) = match reply {
            Ok(r) if r.status == 200 && is_picture(&r.body) => return Ok(r.body),
            // Many providers return 404 for empty areas.
            Ok(r) if matches!(r.status, 200 | 204 | 404) => return Err(Problem::BadReply.into()),
            Ok(r) => (Problem::Refused.into(), r.retry_after),
            Err(e) => (e, None),
        };
        let wait = wait.unwrap_or(REST).min(LONGEST_REST).as_millis();
        let until = self.clock.now().saturating_add(i64::try_from(wait).unwrap_or(0));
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
        let reply = || Reply {
            body: vec![0; HELD / 4].into(),
            fetched_at: 0,
        };
        for url in ["a", "b", "b", "c", "d", "e"] {
            held.put(url, reply());
        }
        assert!(!held.all.contains_key("a"));
        assert_eq!((held.all.len(), held.order.len(), held.size), (4, 4, HELD));
    }

    proptest! {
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
