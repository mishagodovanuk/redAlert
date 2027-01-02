use super::{
    CacheKey, Reply, ReplyCache, Source, SourceError, TestReply,
    gate::{Gate, MAX_WAIT},
    sink::{Sink, TestSink},
};
use crate::{AllowedScript, Clock, ScriptEnd, ScriptJob, Secret, library::Access};
use osint_model::{Confidence, Entity, EntityType, Finding, Found, Problem, SourceRecord, with_derived};
use std::{
    collections::{BTreeMap, HashSet},
    fmt,
    future::Future,
    hash::{BuildHasher, RandomState},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};
use tokio::{
    task::spawn_blocking,
    time::{sleep, timeout},
};

/// Bytes per reply shown in a test.
const SHOWN: usize = 256 << 10;
const BATCH: usize = 50;

#[derive(Debug, Default)]
pub(super) struct Progress {
    /// Set when the run ends. Anything still in flight is dropped.
    pub closed: bool,
    pub results: HashSet<Entity>,
}

/// Handle given to a running source: requests, caching, limits and results.
pub struct Context {
    pub(super) source: Arc<Source>,
    pub(super) gate: Arc<Gate>,
    pub(super) cache: Option<Arc<dyn ReplyCache>>,
    pub(super) clock: Arc<dyn Clock>,
    pub(super) access: Arc<Access>,
    pub(super) sink: Arc<dyn Sink>,
    /// Set for test runs: replies are shown and not cached.
    pub(super) test: Option<Arc<TestSink>>,
    pub(super) choosing: bool,
    pub(super) input: Entity,
    /// Number used in place of the one of the input, and how sure it is.
    pub(super) asked: Option<(Entity, Confidence)>,
    pub(super) params: BTreeMap<String, String>,
    pub(super) said: Vec<(String, String, Confidence)>,
    /// Bypass the cache.
    pub(super) fresh: bool,
    pub(super) limit: usize,
    pub(super) progress: Arc<Mutex<Progress>>,
    pub(super) saved: Box<dyn Fn(usize, u32) + Send + Sync>,
}

impl fmt::Debug for Context {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Context")
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

pub(super) fn lock(p: &Mutex<Progress>) -> MutexGuard<'_, Progress> {
    p.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Exponential back-off (1, 2, 4 s ...) with up to 50 % jitter.
fn backoff(tries: u8) -> Duration {
    let full = Duration::from_secs(1 << tries.min(5));
    let random = u32::try_from(RandomState::new().hash_one(tries) % 1000).unwrap_or(0);
    full - full / 2000 * random
}

const fn may_pass(p: Problem) -> bool {
    matches!(p, Problem::RateLimited | Problem::Unavailable | Problem::TimedOut)
}

impl Context {
    /// Runs a request within the limits of the source, or returns a cached reply.
    ///
    /// `key` identifies the request within the lookup. `request` is retried on transient errors. It must fail
    /// for unusable replies, as anything it returns is cached.
    pub async fn fetch<F>(&self, key: &str, request: impl Fn() -> F) -> Result<Reply, SourceError>
    where
        F: Future<Output = Result<Vec<u8>, SourceError>>,
    {
        // A draft can differ from the revision the cached replies belong to.
        let keep = Some(self.source.limits.keep_replies).filter(|k| !k.is_zero() && self.test.is_none());
        let key = CacheKey {
            source: self.source.id.clone(),
            revision: self.source.revision,
            kind: self.input.kind().clone(),
            value: self.official().value().to_owned(),
            request: key.to_owned(),
        };
        self.ask(key, keep, self.fresh, request).await
    }

    /// Like [`Context::fetch`], for public lists shared by all lookups and sources.
    pub async fn fetch_list<F>(
        &self,
        address: &str,
        keep: Duration,
        request: impl Fn() -> F,
    ) -> Result<Reply, SourceError>
    where
        F: Future<Output = Result<Vec<u8>, SourceError>>,
    {
        let key = CacheKey {
            source: String::new(), // no source has an empty id
            revision: 0,
            kind: EntityType::URL,
            value: address.to_owned(),
            request: String::new(),
        };
        self.ask(key, Some(keep), false, request).await
    }

    /// Like [`Context::fetch_list`], for lists with their own storage. Cached for an hour, so testing the
    /// rules doesn't download the list every time.
    pub async fn download<F>(
        &self,
        mark: &str,
        fresh: bool,
        request: impl Fn() -> F,
    ) -> Result<Reply, SourceError>
    where
        F: Future<Output = Result<Vec<u8>, SourceError>>,
    {
        let key = CacheKey {
            source: String::new(),
            revision: 1, // apart from the lists above
            kind: EntityType::URL,
            value: mark.to_owned(),
            request: String::new(),
        };
        self.ask(key, Some(Duration::from_secs(3600)), fresh, request)
            .await
    }

    async fn ask<F>(
        &self,
        key: CacheKey,
        keep: Option<Duration>,
        fresh: bool,
        request: impl Fn() -> F,
    ) -> Result<Reply, SourceError>
    where
        F: Future<Output = Result<Vec<u8>, SourceError>>,
    {
        let limits = &self.source.limits;
        let cache = self.cache.clone().zip(keep);
        if let Some((cache, _)) = cache.clone().filter(|_| !fresh) {
            let key = key.clone();
            let now = self.clock.now();
            if let Ok(Some(reply)) = spawn_blocking(move || cache.get(&key, now)).await {
                return Ok(reply);
            }
        }
        let mut tries = 0;
        let body = loop {
            let pass = self.gate.enter().await?;
            let result = timeout(limits.timeout, request()).await;
            drop(pass);
            let e = match result {
                Ok(Ok(body)) => break body,
                Ok(Err(e)) => e,
                Err(_) => Problem::TimedOut.into(),
            };
            let wait = e.retry_after.unwrap_or_else(|| backoff(tries));
            if e.problem == Problem::RateLimited {
                self.gate.pause(wait).await; // for the other lookups too
            }
            if !may_pass(e.problem) || tries >= limits.retries || wait > MAX_WAIT {
                return Err(e);
            }
            tries += 1;
            sleep(wait).await;
        };
        let reply = Reply {
            body: body.into(),
            fetched_at: self.clock.now(),
        };
        if let Some((cache, keep)) = cache {
            let reply = reply.clone();
            // Fire and forget: a failed cache write only costs another request.
            drop(spawn_blocking(move || cache.put(&key, &reply, keep)));
        }
        Ok(reply)
    }

    /// Saves findings with their reply. Derived findings are added here.
    pub async fn found(&self, mut findings: Vec<Finding>, reply: Option<&Reply>) -> Result<(), SourceError> {
        if let Some((_, most)) = &self.asked {
            for f in &mut findings {
                f.confidence = f.confidence.min(*most);
            }
        }
        let stated = findings.len();
        findings.truncate(self.within_limit(&findings));
        let cut = findings.len() < stated;
        let findings = with_derived(findings);
        for batch in findings.chunks(BATCH) {
            let batch = batch.to_vec();
            let (sink, progress) = (Arc::clone(&self.sink), Arc::clone(&self.progress));
            let fetched_at = reply.map_or_else(|| self.clock.now(), |r| r.fetched_at);
            let body = reply.map(|r| Arc::clone(&r.body));
            // Cancelling can't interrupt the thread. The lock and the flag prevent writes after the run has
            // ended.
            let saved = spawn_blocking(move || {
                let progress = lock(&progress);
                if progress.closed {
                    return Err(Problem::Cancelled);
                }
                let new = sink.save(&batch, body.as_deref(), fetched_at)?;
                Ok((progress.results.len(), new))
            });
            let (count, new) = saved.await.map_err(|_| Problem::NotSaved)??;
            (self.saved)(count, new);
        }
        if cut {
            return Err(Problem::ResultLimit.into());
        }
        Ok(())
    }

    /// The entity whose number is looked up. Results are about the input.
    #[must_use]
    pub fn official(&self) -> &Entity {
        self.asked.as_ref().map_or(&self.input, |(e, _)| e)
    }

    /// Name search: return candidates instead of saving.
    #[must_use]
    pub const fn is_choosing(&self) -> bool {
        self.choosing
    }

    /// Test run.
    #[must_use]
    pub const fn is_test(&self) -> bool {
        self.test.is_some()
    }

    /// Cache disabled by the user.
    #[must_use]
    pub const fn is_fresh(&self) -> bool {
        self.fresh
    }

    /// Unix ms.
    #[must_use]
    pub fn now(&self) -> i64 {
        self.clock.now()
    }

    /// All values of a property the case has for the input, from any source.
    #[must_use]
    pub fn said(&self, property: &str) -> Vec<String> {
        self.said_surely(property).into_iter().map(|(v, _)| v).collect()
    }

    /// The same with the confidence of each statement.
    #[must_use]
    pub fn said_surely(&self, property: &str) -> Vec<(String, Confidence)> {
        let mine = self.said.iter().filter(|(p, ..)| p == property);
        mine.map(|(_, v, sure)| (v.clone(), *sure)).collect()
    }

    #[must_use]
    pub fn source_id(&self) -> &str {
        &self.source.id
    }

    /// User parameters that override the defaults of the record.
    #[must_use]
    pub const fn params(&self) -> &BTreeMap<String, String> {
        &self.params
    }

    /// Key of a credential for this origin. Ask again after every redirect.
    pub async fn key(&self, credential: &str, address: &str) -> Result<Secret, SourceError> {
        let access = Arc::clone(&self.access);
        let (credential, address) = (credential.to_owned(), address.to_owned());
        // The keychain may block or prompt the user.
        spawn_blocking(move || access.key(&credential, &address))
            .await
            .map_err(|_| Problem::NeedsKey)?
    }

    /// Script command, if exactly this version was approved.
    pub async fn script(&self, record: &Arc<SourceRecord>) -> Result<AllowedScript, SourceError> {
        let (access, id, record) = (
            Arc::clone(&self.access),
            self.source.id.clone(),
            Arc::clone(record),
        );
        spawn_blocking(move || access.script(&id, &record))
            .await
            .map_err(|_| Problem::ScriptNotAllowed)?
    }

    /// Runs a script. Call [`Context::script`] immediately before, since the approval can change.
    pub async fn run_script(&self, job: ScriptJob) -> ScriptEnd {
        match &self.access.scripts {
            Some(host) => host.run(job).await,
            None => ScriptEnd {
                problem: Some(Problem::ScriptFailed.into()),
                ..ScriptEnd::default()
            },
        }
    }

    #[must_use]
    pub fn patience(&self) -> Duration {
        self.source.limits.timeout
    }

    #[must_use]
    pub const fn limit(&self) -> usize {
        self.limit
    }

    /// Approved local origins, in the form of [`crate::origin`].
    pub async fn local_addresses(&self) -> Vec<String> {
        let (access, id) = (Arc::clone(&self.access), self.source.id.clone());
        spawn_blocking(move || access.local(&id))
            .await
            .unwrap_or_default()
    }

    /// Records a reply in test runs. Keys must be redacted by the caller.
    pub fn show(&self, request: &str, address: &str, status: Option<u16>, body: &[u8]) {
        let Some(test) = &self.test else { return };
        let shown = body.get(..SHOWN).unwrap_or(body);
        let mut replies = test.replies.lock().unwrap_or_else(PoisonError::into_inner);
        replies.push(TestReply {
            request: request.to_owned(),
            address: address.to_owned(),
            status,
            text: String::from_utf8_lossy(shown).into_owned(),
            size: body.len(),
            data: None,
        });
    }

    /// Test runs only: the parsed reply, used for picking values by clicking.
    pub fn show_data(&self, request: &str, data: impl FnOnce() -> serde_json::Value) {
        let Some(test) = &self.test else { return };
        let mut replies = test.replies.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(r) = replies.iter_mut().rfind(|r| r.request == request) {
            r.data = Some(data());
        }
    }

    /// Number of findings within the result limit. Counts entities other than the input.
    fn within_limit(&self, findings: &[Finding]) -> usize {
        let mut progress = lock(&self.progress);
        for (i, f) in findings.iter().enumerate() {
            let named = match &f.found {
                Found::Entity(e) | Found::Property(e, _) => [Some(e), None],
                Found::Link { from, to, .. } => [Some(from), Some(to)],
            };
            let new: HashSet<&Entity> = named
                .into_iter()
                .flatten()
                .filter(|e| !self.is_input(e) && !progress.results.contains(*e))
                .collect();
            if progress.results.len() + new.len() > self.limit {
                return i;
            }
            let new: Vec<Entity> = new.into_iter().cloned().collect();
            progress.results.extend(new);
        }
        findings.len()
    }

    fn is_input(&self, e: &Entity) -> bool {
        e.kind() == self.input.kind() && e.value() == self.input.value()
    }
}
