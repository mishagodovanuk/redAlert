use crate::{CaseError, Context, names::Known};
use osint_model::{Entity, EntityType, Problem};
use std::{fmt, future::Future, num::NonZeroU32, pin::Pin, sync::Arc, time::Duration};

/// Boxed future, keeps the traits dyn-compatible.
pub type Pending<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Clone)]
pub struct Source {
    /// Stable across edits.
    pub id: String,
    pub name: String,
    pub revision: i64,
    pub origin: Option<String>,
    pub inputs: Vec<EntityType>,
    pub active: bool,
    pub shares: Vec<EntityType>,
    pub limits: Limits,
    pub fallback: Option<String>,
    /// Name of the credential, and whether it is optional.
    pub credential: Option<(String, bool)>,
    pub runner: Arc<dyn Runner>,
}

impl Source {
    /// Whether using this source exposes the lookup to nobody new compared with the other one.
    pub(super) fn as_quiet_as(&self, other: &Self, kind: &EntityType) -> bool {
        (!self.active || other.active) && (!self.shares.contains(kind) || other.shares.contains(kind))
    }
}

impl fmt::Debug for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Source")
            .field("id", &self.id)
            .field("revision", &self.revision)
            .finish_non_exhaustive()
    }
}

/// Limits count requests. A lookup may need several.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    /// `None` for unlimited.
    pub per_second: Option<NonZeroU32>,
    pub per_minute: Option<NonZeroU32>,
    /// Including earlier sessions.
    pub per_hour: Option<NonZeroU32>,
    /// Including earlier sessions.
    pub per_day: Option<NonZeroU32>,
    pub parallel: NonZeroU32,
    pub retries: u8,
    pub results: NonZeroU32,
    pub timeout: Duration,
    /// Cache time. Zero disables the cache.
    pub keep_replies: Duration,
}

impl Default for Limits {
    /// Conservative defaults for new sources.
    fn default() -> Self {
        const ONE: NonZeroU32 = NonZeroU32::MIN;
        Self {
            per_second: Some(ONE),
            per_minute: None,
            per_hour: None,
            per_day: None,
            parallel: ONE,
            retries: 3,
            results: ONE.saturating_add(499),
            timeout: Duration::from_secs(30),
            keep_replies: Duration::from_secs(24 * 3600),
        }
    }
}

/// Failed request or lookup. "Nothing found" is not an error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the source failed: {problem:?}")]
pub struct SourceError {
    pub problem: Problem,
    pub retry_after: Option<Duration>,
    /// Host, status code, credential or field name. Shown to the user, so it must never contain a key.
    pub detail: Option<String>,
}

impl SourceError {
    #[must_use]
    pub fn with(problem: Problem, detail: impl Into<String>) -> Self {
        Self {
            problem,
            retry_after: None,
            detail: Some(detail.into()),
        }
    }
}

impl From<Problem> for SourceError {
    fn from(problem: Problem) -> Self {
        Self {
            problem,
            retry_after: None,
            detail: None,
        }
    }
}

/// Runs one source.
///
/// All requests have to go through [`Context::fetch`], which handles limits, retries, caching and
/// cancellation. Cancelling drops the future at its next `.await`.
pub trait Runner: Send + Sync {
    fn run<'a>(&'a self, input: &'a Entity, context: &'a Context) -> Pending<'a, Result<(), SourceError>>;

    /// Supports name search.
    fn finds_candidates(&self) -> bool {
        false
    }

    /// Registers whose numbers this source can look up.
    fn registers(&self, _: &EntityType) -> Vec<String> {
        Vec::new()
    }

    /// Whether a number has the form of its register.
    fn fits(&self, _register: &str, _number: &str) -> bool {
        true
    }

    /// State of the downloaded list. `None` if the source has no list, `Some(None)` if it wasn't downloaded
    /// yet.
    fn list(&self) -> Result<Option<Option<ListInfo>>, SourceError> {
        Ok(None)
    }

    /// Updates the list. Keeps the old one if the new one is unusable.
    fn update_list<'a>(&'a self, _: &'a Context) -> Pending<'a, Result<(), SourceError>> {
        Box::pin(async { Err(Problem::NotAccepted.into()) })
    }
}

pub trait Sources: Send + Sync {
    /// Current revision of an enabled source.
    fn source(&self, id: &str) -> Option<Source>;
}

/// Raw reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub body: Arc<[u8]>,
    /// Unix ms. Cached replies keep their original time.
    pub fetched_at: i64,
}

/// Cache key. Includes the revision, so editing a source invalidates its replies.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CacheKey {
    pub source: String,
    pub revision: i64,
    pub kind: EntityType,
    pub value: String,
    pub request: String,
}

/// Reply cache. Entries may disappear at any time, and errors count as misses.
pub trait ReplyCache: Send + Sync {
    fn get(&self, key: &CacheKey, now: i64) -> Option<Reply>;
    fn put(&self, key: &CacheKey, reply: &Reply, keep: Duration);
    fn clear(&self) -> Result<(), CaseError>;
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ListInfo {
    pub dated: Option<String>,
    /// Unix ms.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub fetched_at: i64,
    pub entries: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ListEntry {
    pub known: Known,
    pub body: String,
}

pub type TakeEntry<'a> = dyn FnMut(ListEntry) -> Result<(), SourceError> + 'a;

/// Storage for downloaded lists. Disposable, and never contains what was looked up.
///
/// Lists are identified by a mark derived from their address and parsing rules.
pub trait ListStore: Send + Sync {
    fn info(&self, mark: &str) -> Result<Option<ListInfo>, SourceError>;
    /// Replaces the list of an owner. `fill` writes the entries and returns the date of the list. Atomic.
    fn replace(
        &self,
        mark: &str,
        owner: &str,
        fetched_at: i64,
        fill: &mut dyn FnMut(&mut TakeEntry<'_>) -> Result<Option<String>, SourceError>,
    ) -> Result<ListInfo, SourceError>;
    /// Searchable names in entry order, with the version of the list.
    fn known(&self, mark: &str) -> Result<Option<(ListInfo, Vec<Known>)>, SourceError>;
    fn bodies(&self, mark: &str, fetched_at: i64, at: &[usize]) -> Result<Vec<String>, SourceError>;
    fn forget(&self, owner: &str) -> Result<(), SourceError>;
}
