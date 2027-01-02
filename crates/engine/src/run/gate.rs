use super::{Limits, SourceError};
use crate::{Clock, Credential, Library, LogOf, PastRequests};
use osint_model::Problem;
use serde::Serialize;
use std::{
    collections::{HashMap, VecDeque},
    num::NonZeroU32,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};
use tokio::{
    sync::{OnceCell, OwnedSemaphorePermit, Semaphore},
    task::spawn_blocking,
    time::{Instant, sleep},
};

/// Longest wait before a lookup gives up as rate limited.
pub(super) const MAX_WAIT: Duration = Duration::from_secs(120);
/// Cap for `Retry-After`.
const MAX_PAUSE: Duration = Duration::from_secs(24 * 3600);
const REQUESTS: usize = 16;
/// Older requests don't count for any limit.
const DAY: Duration = Duration::from_secs(86_400);

/// Time since 24 h before start, so that earlier requests can be represented. `Instant` can't go back beyond
/// boot on some platforms.
type Moment = Duration;

fn wall(d: Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Span {
    /// Sliding 60 s.
    Minute,
    /// Sliding 60 min.
    Hour,
    /// Sliding 24 h.
    Day,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Allowance {
    pub span: Span,
    pub limit: u32,
    pub left: u32,
}

/// Remaining quota. Counts requests of this app only, without queued lookups.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Quota {
    pub source: String,
    /// Shortest window first.
    pub allowances: Vec<Allowance>,
    /// Back-off requested by the source, Unix ms.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub paused_until: Option<i64>,
    /// Name of the key whose requests are counted together.
    pub key: Option<String>,
    /// Names of the other enabled sources with this key.
    pub shared_with: Vec<String>,
}

#[derive(Debug, Default)]
struct Window {
    times: VecDeque<Moment>,
    paused_until: Option<Moment>,
}

/// Requests to remember for these limits.
fn kept(limits: &Limits) -> usize {
    let all = [
        limits.per_second,
        limits.per_minute,
        limits.per_hour,
        limits.per_day,
    ];
    let most = all.into_iter().flatten().max();
    most.map_or(0, |n| usize::try_from(n.get()).unwrap_or(usize::MAX))
}

impl Window {
    /// Restores the log of an earlier session. `at` is the wall clock time at `now`.
    fn from_past(past: &PastRequests, now: Moment, at: i64) -> Self {
        // In the future after a clock change. Count as now.
        let ago = |t: i64| Duration::from_millis(u64::try_from(at.saturating_sub(t)).unwrap_or(0));
        let ahead = |t: i64| Duration::from_millis(u64::try_from(t.saturating_sub(at)).unwrap_or(0));
        let mut times: Vec<Moment> = past
            .times
            .iter()
            .filter_map(|t| now.checked_sub(ago(*t)))
            .collect();
        times.sort_unstable();
        Self {
            times: times.into(),
            paused_until: past.paused_until.map(|t| now + ahead(t).min(MAX_PAUSE)),
        }
    }

    /// Registers a request, or returns when to retry.
    fn take(&mut self, limits: &Limits, now: Moment) -> Result<(), Moment> {
        let mut at = self.paused_until.unwrap_or(now);
        for (n, span) in [
            (limits.per_second, 1),
            (limits.per_minute, 60),
            (limits.per_hour, 3600),
            (limits.per_day, 86_400),
        ] {
            let Some(n) = n.and_then(|n| usize::try_from(n.get()).ok()) else {
                continue;
            };
            if let Some(oldest) = self.times.len().checked_sub(n).and_then(|i| self.times.get(i)) {
                at = at.max(*oldest + Duration::from_secs(span));
            }
        }
        if at > now {
            return Err(at);
        }
        self.times.push_back(now);
        Ok(())
    }

    /// Drops what no limit needs. A key has sources with different limits, so its log is only trimmed by age.
    fn trim(&mut self, keep: Option<usize>, now: Moment) {
        let old = |w: &Self| match keep {
            Some(keep) => w.times.len() > keep,
            None => w.times.front().is_some_and(|t| *t + DAY <= now),
        };
        while old(self) {
            self.times.pop_front();
        }
    }

    /// Quota of the longer windows. Per-second limits are not worth showing.
    fn left(&self, limits: &Limits, now: Moment) -> Vec<Allowance> {
        let all = [
            (Span::Minute, limits.per_minute, 60),
            (Span::Hour, limits.per_hour, 3600),
            (Span::Day, limits.per_day, 86_400),
        ];
        let left = |(span, limit, seconds): (Span, Option<NonZeroU32>, u64)| {
            let limit = limit?.get();
            let counts = |t: &&Moment| **t + Duration::from_secs(seconds) > now;
            let used = self.times.iter().rev().take_while(counts).count();
            Some(Allowance {
                span,
                limit,
                left: limit.saturating_sub(u32::try_from(used).unwrap_or(u32::MAX)),
            })
        };
        all.into_iter().filter_map(left).collect()
    }
}

/// Rate limiter of one source.
#[derive(Debug)]
pub(super) struct Gate {
    limits: Limits,
    /// Separate from the request limit, otherwise a lookup could deadlock on itself.
    pub lookups: Arc<Semaphore>,
    requests: Arc<Semaphore>,
    source: String,
    own: Arc<Past>,
    key: Option<KeyLog>,
    all: Arc<Semaphore>,
}

#[derive(Debug, Clone)]
struct KeyLog {
    id: String,
    name: String,
    together: bool,
    past: Arc<Past>,
}

/// Request log, in memory and in the library.
struct Past {
    of: LogOf,
    window: Mutex<Window>,
    read: OnceCell<()>,
    line: Line,
}

impl std::fmt::Debug for Past {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Past")
            .field("of", &self.of)
            .finish_non_exhaustive()
    }
}

/// Clock and storage of the gates.
#[derive(Clone)]
struct Line {
    start: Instant,
    clock: Arc<dyn Clock>,
    library: Option<Arc<dyn Library>>,
}

impl Line {
    fn now(&self) -> Moment {
        DAY + self.start.elapsed()
    }

    /// Runs a blocking library call. On failure the limits still hold for this session.
    async fn ask<T: Send + 'static>(
        &self,
        f: impl FnOnce(&dyn Library, i64) -> T + Send + 'static,
    ) -> Option<T> {
        let library = self.library.clone()?;
        let now = self.clock.now();
        spawn_blocking(move || f(&*library, now)).await.ok()
    }
}

impl Past {
    fn window(&self) -> std::sync::MutexGuard<'_, Window> {
        self.window.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn read(&self) {
        let read = async {
            let of = self.of.clone();
            let past = self
                .line
                .ask(move |l, now| Some((l.past_requests(&of, now).ok()?, now)))
                .await;
            if let Some((past, now)) = past.flatten() {
                *self.window() = Window::from_past(&past, self.line.now(), now);
            }
        };
        self.read.get_or_init(|| read).await;
    }
}

pub(super) struct Pass {
    _own: OwnedSemaphorePermit,
    _all: OwnedSemaphorePermit,
}

async fn permit(s: &Arc<Semaphore>) -> Result<OwnedSemaphorePermit, SourceError> {
    // Never closed.
    let permit = Arc::clone(s).acquire_owned().await;
    permit.map_err(|_| Problem::Interrupted.into())
}

impl Gate {
    fn key_id(&self) -> Option<String> {
        self.key.as_ref().map(|k| k.id.clone())
    }

    /// Log the limits are checked against, and the other one.
    fn logs(&self) -> (&Past, Option<&Past>) {
        match &self.key {
            Some(k) if k.together => (&k.past, Some(&self.own)),
            k => (&self.own, k.as_ref().map(|k| &*k.past)),
        }
    }

    fn trim(&self, now: Moment) {
        self.own.window().trim(Some(kept(&self.limits)), now);
        if let Some(k) = &self.key {
            k.past.window().trim(None, now);
        }
    }

    async fn read(&self) {
        self.own.read().await;
        if let Some(k) = &self.key {
            k.past.read().await;
        }
    }

    pub async fn enter(&self) -> Result<Pass, SourceError> {
        let own = permit(&self.requests).await?;
        self.read().await;
        let (counted, other) = self.logs();
        let line = &self.own.line;
        loop {
            // Register only after acquiring the permits, otherwise queued requests would all fire at once.
            let all = permit(&self.all).await?;
            let now = line.now();
            // One step under the lock of the shared log, so two sources never both get the last request.
            let taken = counted.window().take(&self.limits, now);
            let Err(at) = taken else {
                if let Some(other) = other {
                    other.window().times.push_back(now);
                }
                self.trim(now);
                // Persist before sending, so a crash can't lose it.
                let (id, key, keep) = (self.source.clone(), self.key_id(), kept(&self.limits));
                if keep > 0 || key.is_some() {
                    line.ask(move |l, now| l.save_request(&id, key.as_deref(), now, keep).ok())
                        .await;
                }
                return Ok(Pass { _own: own, _all: all });
            };
            drop(all);
            if at - now > MAX_WAIT {
                return Err(SourceError {
                    problem: Problem::RateLimited,
                    retry_after: Some(at - now),
                    detail: None,
                });
            }
            sleep(at - now).await;
        }
    }

    /// Peeks without counting.
    pub async fn quota(&self) -> Quota {
        self.read().await;
        let line = &self.own.line;
        let now = line.now();
        let window = self.logs().0.window();
        let pause = window.paused_until.and_then(|t| t.checked_sub(now));
        Quota {
            source: self.source.clone(),
            allowances: window.left(&self.limits, now),
            paused_until: pause
                .filter(|p| !p.is_zero())
                .map(|p| line.clock.now().saturating_add(wall(p))),
            key: self.key.as_ref().filter(|k| k.together).map(|k| k.name.clone()),
            shared_with: Vec::new(),
        }
    }

    pub async fn pause(&self, wait: Duration) {
        let wait = wait.min(MAX_PAUSE);
        let line = &self.own.line;
        let until = line.now() + wait;
        let (counted, other) = self.logs();
        for log in std::iter::once(counted).chain(other) {
            let mut w = log.window();
            w.paused_until = w.paused_until.max(Some(until));
        }
        let (id, key) = (self.source.clone(), self.key_id());
        let until = move |now: i64| now.saturating_add(wall(wait));
        line.ask(move |l, now| l.save_pause(&id, key.as_deref(), until(now)).ok())
            .await;
    }
}

pub(super) struct Gates {
    by_source: Mutex<HashMap<String, Arc<Gate>>>,
    /// Logs by credential id.
    by_key: Mutex<HashMap<String, Arc<Past>>>,
    all: Arc<Semaphore>,
    line: Line,
}

impl Gates {
    /// Without a library the log is in memory only.
    pub fn new(clock: Arc<dyn Clock>, library: Option<Arc<dyn Library>>) -> Self {
        Self {
            by_source: Mutex::default(),
            by_key: Mutex::default(),
            all: Arc::new(Semaphore::new(REQUESTS)),
            line: Line {
                start: Instant::now(),
                clock,
                library,
            },
        }
    }

    /// Returns the gate of a source with the key it sends. Changing limits or the key keeps the logs.
    pub fn of(&self, source: &str, limits: &Limits, key: Option<&Credential>) -> Arc<Gate> {
        let same = |g: &Gate| {
            let of = g.key.as_ref().map(|k| (&k.id, &k.name, k.together));
            g.limits == *limits && of == key.map(|c| (&c.id, &c.name, c.together))
        };
        let mut gates = self.by_source.lock().unwrap_or_else(PoisonError::into_inner);
        let old = gates.get(source);
        if let Some(gate) = old.filter(|g| same(g)) {
            return Arc::clone(gate);
        }
        let parallel = limits.parallel.get().min(64) as usize;
        let gate = Arc::new(Gate {
            limits: limits.clone(),
            lookups: Arc::new(Semaphore::new(parallel)),
            requests: Arc::new(Semaphore::new(parallel)),
            source: source.to_owned(),
            own: old.map_or_else(
                || self.past(LogOf::Source(source.to_owned())),
                |g| Arc::clone(&g.own),
            ),
            key: key.map(|c| KeyLog {
                id: c.id.clone(),
                name: c.name.clone(),
                together: c.together,
                past: self.key_log(&c.id),
            }),
            all: Arc::clone(&self.all),
        });
        gates.insert(source.to_owned(), Arc::clone(&gate));
        gate
    }

    fn key_log(&self, id: &str) -> Arc<Past> {
        let mut logs = self.by_key.lock().unwrap_or_else(PoisonError::into_inner);
        let log = logs
            .entry(id.to_owned())
            .or_insert_with(|| self.past(LogOf::Key(id.to_owned())));
        Arc::clone(log)
    }

    fn past(&self, of: LogOf) -> Arc<Past> {
        Arc::new(Past {
            of,
            window: Mutex::default(),
            read: OnceCell::new(),
            line: self.line.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000_000;
    const START: Moment = DAY;

    fn window(times: &[i64], paused_until: Option<i64>) -> Window {
        let past = PastRequests {
            times: times.to_vec(),
            paused_until,
        };
        Window::from_past(&past, START, NOW)
    }

    #[test]
    fn requests_from_before_the_start_count() {
        let limits = Limits {
            per_second: None,
            per_day: NonZeroU32::new(2),
            ..Limits::default()
        };
        let hours = |n: i64| NOW - n * 3_600_000;
        // One has expired, the other two fill the day.
        let mut w = window(&[hours(30), hours(20), hours(1)], None);
        assert_eq!(w.take(&limits, START), Err(START + DAY / 6));
        assert_eq!(w.take(&limits, START + DAY / 6), Ok(()));
        assert!(w.take(&limits, START + DAY / 6).is_err());
    }

    #[test]
    fn what_is_left_agrees_with_what_is_let_through() {
        let limits = Limits {
            per_second: None,
            per_minute: NonZeroU32::new(3),
            per_day: NonZeroU32::new(5),
            ..Limits::default()
        };
        let left = |w: &Window, now| -> Vec<_> { w.left(&limits, now).iter().map(|a| a.left).collect() };
        // One expired, one in the daily window only, one in both.
        let mut w = window(&[NOW - 86_400_000, NOW - 60_000, NOW - 59_999], None);
        assert_eq!(left(&w, START), [2, 3]);
        assert!(w.take(&limits, START).is_ok() && w.take(&limits, START).is_ok());
        assert_eq!(left(&w, START), [0, 1]);
        assert!(w.take(&limits, START).is_err());
        let later = START + Duration::from_secs(60);
        assert_eq!(left(&w, later), [3, 1]);
        assert!(w.take(&limits, later).is_ok());
        assert_eq!(left(&w, later), [2, 0]);
        assert!(w.take(&limits, later).is_err());
    }

    #[test]
    fn a_wrong_clock_never_locks_a_source_for_longer_than_a_day() {
        let limits = Limits {
            per_day: NonZeroU32::new(1),
            ..Limits::default()
        };
        for far in [NOW + 1, NOW * 2, i64::MAX] {
            let mut w = window(&[far], Some(far));
            assert!(w.take(&limits, START + DAY).is_ok(), "{far}");
        }
        for old in [i64::MIN, -1, 0] {
            assert!(window(&[old], Some(old)).take(&limits, START).is_ok(), "{old}");
        }
    }
}
