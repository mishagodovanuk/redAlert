//! Ports for the source library, credentials and source kinds.

use crate::{
    HandedOut, Limits, OnlineMap, Pack, Picks, RecipeRow, RecipeVersion, Releases, Route, RuleRow,
    RuleVersion, Runner, ScriptFacts, ScriptHost, Secret, Source, SourceError, Sources, scripts,
};
use osint_model::{
    Contact, Entity, EntityType, Flaw, InvalidValue, LimitRules, LocalText, Problem, Recipe, Rule,
    SourceKind, SourceRecord,
};
use serde::Serialize;
use std::{fmt, num::NonZeroU32, sync::Arc, time::Duration};

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum LibraryError {
    #[error("not found")]
    NotFound,
    #[error("the source was changed in the meantime")]
    Changed,
    #[error("the name is taken")]
    Exists,
    /// Invalid operation, e.g. purging a source that is not in the trash.
    #[error("not allowed")]
    NotAllowed,
    #[error(transparent)]
    InvalidValue(#[from] InvalidValue),
    #[error("the source has {} flaws", .0.len())]
    Flawed(Vec<Flaw>),
    #[error("the source seems to contain a key")]
    HoldsSecret(Vec<Flaw>),
    #[error("made by a newer version")]
    NewerVersion,
    #[error("the library is damaged")]
    Damaged,
    /// Missing or invalid signature.
    #[error("the signature is wrong")]
    BadSignature,
    #[error("the pack is older")]
    OldPack,
    #[error("the download failed")]
    Download(#[source] SourceError),
    /// No library configured.
    #[error("there is no library")]
    Missing,
    #[error("storage failed")]
    Storage(#[source] Box<dyn std::error::Error + Send + Sync>),
}

/// Source in a list. Default and user sources are not distinguished.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SourceRow {
    pub id: String,
    pub name: String,
    pub description: LocalText,
    pub icon: Option<String>,
    pub kind: SourceKind,
    pub inputs: Vec<EntityType>,
    /// Whether a link source takes the value in its URL. Otherwise the user has to enter it on the page.
    pub fills_in: bool,
    /// Nested with slashes, e.g. `Domains/Certificates`.
    pub categories: Vec<String>,
    pub tags: Vec<String>,
    pub contact: Contact,
    pub shares: Vec<EntityType>,
    pub non_commercial: bool,
    pub credential: Option<String>,
    pub key_optional: bool,
    pub enabled: bool,
    /// Favourite. Stored beside the record, so it is never exported.
    pub favourite: bool,
    pub deleted: bool,
    /// Result of the last test of this revision, `None` if untested.
    pub test_passed: Option<bool>,
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SourceEntry {
    pub row: SourceRow,
    pub record: SourceRecord,
    /// Approved local addresses as `https://host:port`.
    pub local_addresses: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RevisionRow {
    pub revision: i64,
    /// Unix ms.
    pub saved_at: i64,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Credential {
    /// Also the key's name in the keychain.
    pub id: String,
    /// Referenced by sources.
    pub name: String,
    /// Origins (`https://host:port`) the key may be sent to.
    pub hosts: Vec<String>,
    /// Whether requests of all sources with this key count against their limits together.
    pub together: bool,
}

/// What a request log belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogOf {
    Source(String),
    /// Credential by id.
    Key(String),
}

/// Recent requests of a source or key, without what was looked up.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PastRequests {
    /// Unix ms.
    pub times: Vec<i64>,
    pub paused_until: Option<i64>,
}

pub trait Library: Send + Sync {
    fn list(&self, deleted: bool) -> Result<Vec<SourceRow>, LibraryError>;
    fn get(&self, id: &str) -> Result<SourceEntry, LibraryError>;
    fn revision(&self, id: &str, revision: i64) -> Result<SourceRecord, LibraryError>;
    fn history(&self, id: &str) -> Result<Vec<RevisionRow>, LibraryError>;
    fn add(&self, record: &SourceRecord, enabled: bool) -> Result<String, LibraryError>;
    /// `base` is the revision that was edited. Fails if it is outdated.
    fn update(&self, id: &str, base: i64, record: &SourceRecord) -> Result<(), LibraryError>;
    fn enable(&self, id: &str, on: bool) -> Result<(), LibraryError>;
    fn set_favourite(&self, id: &str, on: bool) -> Result<(), LibraryError>;
    /// Moves a source to or from the trash. Restored sources are disabled.
    fn trash(&self, id: &str, deleted: bool) -> Result<(), LibraryError>;
    fn purge(&self, id: &str) -> Result<(), LibraryError>;
    fn tested(&self, id: &str, revision: i64, passed: bool) -> Result<(), LibraryError>;
    /// Restores missing or trashed defaults. Returns how many.
    fn load_defaults(&self) -> Result<u32, LibraryError>;
    /// Newest known pack: a downloaded one or the bundled one.
    fn pack(&self) -> Result<Pack, LibraryError>;
    /// Stores a pack after checking its signature and version. Doesn't touch any source.
    fn keep_pack(&self, text: &str) -> Result<(), LibraryError>;
    /// Download address of the packs, if there is one.
    fn pack_address(&self) -> Option<&str>;
    /// Where the app itself is published.
    fn releases(&self) -> Option<&Releases>;
    /// Every default source ever added to this library, including deleted ones.
    fn handed_out(&self) -> Result<Vec<HandedOut>, LibraryError>;
    /// The same for recipes.
    fn handed_out_recipes(&self) -> Result<Vec<HandedOut<Recipe>>, LibraryError>;
    /// The same for rules.
    fn handed_out_rules(&self) -> Result<Vec<HandedOut<Rule>>, LibraryError>;
    /// Applies pack changes atomically.
    fn take(&self, all: &Picks) -> Result<(), LibraryError>;
    fn allow_local(&self, id: &str, addresses: &[String]) -> Result<(), LibraryError>;

    /// Fingerprint of the script at the time it was approved, `None` if not approved.
    fn script_mark(&self, id: &str) -> Result<Option<String>, LibraryError>;
    /// Approves the script with this fingerprint, or revokes the approval.
    fn allow_script(&self, id: &str, mark: Option<&str>) -> Result<(), LibraryError>;

    /// Requests of the last 24 hours. Times after `now` are corrected permanently, otherwise a wrong clock
    /// could block the source forever.
    fn past_requests(&self, of: &LogOf, now: i64) -> Result<PastRequests, LibraryError>;
    /// Logs a request. Trims the log of the source to `keep` entries, and that of the key to 24 hours.
    fn save_request(
        &self,
        source: &str,
        key: Option<&str>,
        now: i64,
        keep: usize,
    ) -> Result<(), LibraryError>;
    /// Saves a back-off. Never shortens an existing one.
    fn save_pause(&self, source: &str, key: Option<&str>, until: i64) -> Result<(), LibraryError>;

    fn recipes(&self) -> Result<Vec<RecipeRow>, LibraryError>;
    fn recipe(&self, id: &str) -> Result<RecipeRow, LibraryError>;
    fn add_recipe(&self, recipe: &Recipe) -> Result<RecipeRow, LibraryError>;
    /// `base` is the revision that was edited. Fails if it is outdated.
    fn update_recipe(&self, id: &str, base: i64, recipe: &Recipe) -> Result<RecipeRow, LibraryError>;
    /// Restores missing or deleted defaults. Returns how many.
    fn load_default_recipes(&self) -> Result<u32, LibraryError>;
    fn delete_recipe(&self, id: &str, deleted: bool) -> Result<(), LibraryError>;
    fn deleted_recipes(&self) -> Result<Vec<RecipeRow>, LibraryError>;
    /// Deletes it for good. Only from the trash.
    fn purge_recipe(&self, id: &str) -> Result<(), LibraryError>;
    /// Newest first, including the current revision.
    fn recipe_history(&self, id: &str) -> Result<Vec<RecipeVersion>, LibraryError>;
    fn write_recipe(&self, recipe: &Recipe) -> Result<String, LibraryError>;
    fn read_recipe(&self, text: &str) -> Result<Recipe, LibraryError>;

    fn rules(&self) -> Result<Vec<RuleRow>, LibraryError>;
    fn add_rule(&self, rule: &Rule) -> Result<RuleRow, LibraryError>;
    /// `base` is the revision that was edited. Fails if it is outdated.
    fn update_rule(&self, id: &str, base: i64, rule: &Rule) -> Result<RuleRow, LibraryError>;
    /// Restores missing or deleted defaults. Returns how many.
    fn load_default_rules(&self) -> Result<u32, LibraryError>;
    fn delete_rule(&self, id: &str, deleted: bool) -> Result<(), LibraryError>;
    fn deleted_rules(&self) -> Result<Vec<RuleRow>, LibraryError>;
    /// Deletes it for good. Only from the trash.
    fn purge_rule(&self, id: &str) -> Result<(), LibraryError>;
    /// Newest first, including the current revision.
    fn rule_history(&self, id: &str) -> Result<Vec<RuleVersion>, LibraryError>;
    fn write_rule(&self, rule: &Rule) -> Result<String, LibraryError>;
    fn read_rule(&self, text: &str) -> Result<Rule, LibraryError>;

    fn route(&self) -> Result<Route, LibraryError>;
    fn set_route(&self, route: &Route) -> Result<(), LibraryError>;
    fn online_map(&self) -> Result<OnlineMap, LibraryError>;
    fn set_online_map(&self, map: &OnlineMap) -> Result<(), LibraryError>;

    fn write_yaml(&self, record: &SourceRecord) -> Result<String, LibraryError>;
    /// Parses a YAML record. Errors carry the position ([`LibraryError::Flawed`]).
    fn read_yaml(&self, text: &str) -> Result<SourceRecord, LibraryError>;

    fn credentials(&self) -> Result<Vec<Credential>, LibraryError>;
    fn add_credential(&self, name: &str, hosts: &[String]) -> Result<String, LibraryError>;
    /// Changes the name (also in the sources that use it) or the allowed origins.
    fn update_credential(
        &self,
        id: &str,
        name: Option<&str>,
        hosts: Option<&[String]>,
        together: Option<bool>,
    ) -> Result<(), LibraryError>;
    fn delete_credential(&self, id: &str) -> Result<(), LibraryError>;
}

pub trait SecretStore: Send + Sync {
    fn get(&self, credential: &str) -> Result<Option<Secret>, LibraryError>;
    fn set(&self, credential: &str, secret: &Secret) -> Result<(), LibraryError>;
    /// Succeeds if there is no key.
    fn delete(&self, credential: &str) -> Result<(), LibraryError>;
    fn is_lasting(&self) -> bool;
}

/// Dry run of a source.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Preview {
    /// Upper limit, without retries.
    pub requests: u32,
    /// Hosts as `https://host`. Parts that depend on the value stay as placeholders.
    pub hosts: Vec<String>,
    pub credential: Option<String>,
}

/// Draft source converted from something else.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Draft {
    /// Has no mapping yet and may contain a key.
    pub record: SourceRecord,
    /// Options that could not be converted.
    pub left_out: Vec<String>,
}

/// Builds runners from records. Knows source kinds, not providers.
pub trait Kinds: Send + Sync {
    fn check(&self, record: &SourceRecord) -> Vec<Flaw>;
    /// Runner for a record, `None` for link sources.
    fn runner(&self, record: Arc<SourceRecord>) -> Option<Arc<dyn Runner>>;
    /// Drops cached data of a purged source.
    fn forget(&self, _source: &str) {}
    fn preview(&self, record: &SourceRecord) -> Preview;
    /// Converts a `curl` command. `value` is the sample value in it, replaced by a placeholder.
    fn read_curl(&self, text: &str, value: &str) -> Option<Draft>;
    /// Page of a link source, filled in with the value if there is one.
    fn link(&self, record: &SourceRecord, input: Option<&Entity>) -> Result<String, SourceError>;
}

/// Scheme, host and port in canonical form. Keys and approvals are bound to it.
#[must_use]
pub fn origin(address: &str) -> Option<String> {
    let url = url::Url::parse(address).ok()?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none_or(str::is_empty) {
        return None;
    }
    Some(url.origin().ascii_serialization())
}

/// Plain HTTP would expose the key, so it is only allowed for localhost.
#[must_use]
pub fn origin_for_key(address: &str) -> Option<String> {
    let url = url::Url::parse(address).ok()?;
    let here = match url.host() {
        Some(url::Host::Ipv4(a)) => a.is_loopback(),
        Some(url::Host::Ipv6(a)) => a.is_loopback(),
        _ => false,
    };
    origin(address).filter(|_| url.scheme() == "https" || here)
}

#[derive(Debug)]
pub struct AllowedScript {
    pub facts: ScriptFacts,
    pub key: Option<Secret>,
}

/// Enforces what a running source may access. Runners have to ask.
pub(crate) struct Access {
    pub library: Option<Arc<dyn Library>>,
    pub secrets: Option<Arc<dyn SecretStore>>,
    pub scripts: Option<Arc<dyn ScriptHost>>,
}

impl fmt::Debug for Access {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Access").finish_non_exhaustive()
    }
}

impl Access {
    /// Command and key of a script, if exactly this version was approved.
    pub fn script(&self, id: &str, record: &SourceRecord) -> Result<AllowedScript, SourceError> {
        let no = || SourceError::from(Problem::ScriptNotAllowed);
        let (library, host) = self.library.as_ref().zip(self.scripts.as_ref()).ok_or_else(no)?;
        let looked = scripts::look(&**host, &**library, id, record).map_err(|_| no())?;
        let facts = looked.1.filter(|_| looked.0.allowed).ok_or_else(no)?;
        let key = match &record.auth {
            None => None,
            Some(a) => match self.any_key(&a.credential) {
                Err(e) if e.problem == Problem::NeedsKey && a.optional => None,
                k => Some(k?),
            },
        };
        Ok(AllowedScript { facts, key })
    }

    /// Credential a source sends, `None` if it runs without a key.
    pub fn sent(&self, source: &Source) -> Option<Credential> {
        let (name, optional) = source.credential.as_ref()?;
        let all = self.library.as_ref()?.credentials().ok()?;
        let found = all.into_iter().find(|c| c.name == *name)?;
        // Without an optional key the service counts by address.
        let missing = *optional && !matches!(self.secrets.as_ref()?.get(&found.id), Ok(Some(_)));
        (!missing).then_some(found)
    }

    /// Key for a script. Not bound to an origin: the user approved the script together with the key.
    fn any_key(&self, credential: &str) -> Result<Secret, SourceError> {
        let missing = || SourceError::with(Problem::NeedsKey, credential);
        let (library, secrets) = self
            .library
            .as_ref()
            .zip(self.secrets.as_ref())
            .ok_or_else(missing)?;
        let all = library.credentials().map_err(|_| missing())?;
        let found = all.into_iter().find(|c| c.name == credential);
        let found = found.ok_or_else(missing)?;
        secrets.get(&found.id).ok().flatten().ok_or_else(missing)
    }

    /// Key of a credential if this origin is allowed.
    pub fn key(&self, credential: &str, address: &str) -> Result<Secret, SourceError> {
        let missing = || SourceError::with(Problem::NeedsKey, credential);
        let (library, secrets) = self
            .library
            .as_ref()
            .zip(self.secrets.as_ref())
            .ok_or_else(missing)?;
        let all = library.credentials().map_err(|_| missing())?;
        let found = all
            .into_iter()
            .find(|c| c.name == credential)
            .ok_or_else(missing)?;
        // Load the key last, so a refused origin never touches the keychain.
        let secret = |id: &str| secrets.get(id).ok().flatten().ok_or_else(missing);
        match origin_for_key(address) {
            Some(o) if found.hosts.contains(&o) => secret(&found.id),
            Some(o) => Err(SourceError::with(Problem::KeyNotApproved, o)),
            None => Err(SourceError::with(
                Problem::KeyNotApproved,
                origin(address).unwrap_or_default(),
            )),
        }
    }

    pub fn local(&self, source: &str) -> Vec<String> {
        let entry = self.library.as_ref().and_then(|l| l.get(source).ok());
        entry.map(|e| e.local_addresses).unwrap_or_default()
    }
}

/// Zero is treated as the minimum, never as "unlimited".
impl From<&LimitRules> for Limits {
    fn from(r: &LimitRules) -> Self {
        let least_one = |n: u32| NonZeroU32::new(n).unwrap_or(NonZeroU32::MIN);
        Self {
            per_second: r.per_second.map(least_one),
            per_minute: r.per_minute.map(least_one),
            per_hour: r.per_hour.map(least_one),
            per_day: r.per_day.map(least_one),
            parallel: least_one(r.parallel),
            retries: r.retries,
            results: least_one(r.results),
            timeout: Duration::from_secs(r.timeout_seconds.max(1).into()),
            keep_replies: Duration::from_secs(u64::from(r.keep_hours) * 3600),
        }
    }
}

/// `None` if the kind can't run.
pub(crate) fn ready(kinds: &dyn Kinds, id: &str, revision: i64, record: SourceRecord) -> Option<Source> {
    let record = Arc::new(record);
    Some(Source {
        id: id.to_owned(),
        name: record.name.clone(),
        revision,
        origin: record.origin.clone(),
        inputs: record.input.types.clone(),
        active: record.contact == Contact::Active,
        shares: record.shares.clone(),
        limits: Limits::from(&record.limits),
        fallback: record.fallback.clone(),
        credential: record.auth.as_ref().map(|a| (a.credential.clone(), a.optional)),
        runner: kinds.runner(record)?,
    })
}

pub(crate) struct LibrarySources {
    pub library: Arc<dyn Library>,
    pub kinds: Arc<dyn Kinds>,
}

impl Sources for LibrarySources {
    fn source(&self, id: &str) -> Option<Source> {
        let SourceEntry { row, record, .. } = self.library.get(id).ok()?;
        // Validate before every run: the library file may have been edited by hand.
        if !row.enabled || row.deleted || !self.kinds.check(&record).is_empty() {
            return None;
        }
        ready(&*self.kinds, id, row.revision, record)
    }
}
