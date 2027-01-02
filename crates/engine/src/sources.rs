//! Library operations: editing, testing, sharing and credentials.

use crate::{
    Credential, Draft, Engine, Kinds, Library, LibraryError, Preview, Route, RunOptions, Secret, SecretStore,
    SourceEntry, TestReport, library::ready, origin, origin_for_key,
};
use osint_model::{
    Entity, EntityType, Flaw, FlawKind, Identity, InvalidValue, Outcome, SourcePage, SourceRecord,
    find_secrets, tidy,
};

const TEST_RESULTS: u32 = 200;
/// Redacting shorter keys would garble ordinary text.
const SHORTEST_KEY: usize = 8;

impl Engine {
    pub fn library(&self) -> Result<&dyn Library, LibraryError> {
        self.library.as_deref().ok_or(LibraryError::Missing)
    }

    pub(crate) fn library_shared(&self) -> Result<std::sync::Arc<dyn Library>, LibraryError> {
        self.library.clone().ok_or(LibraryError::Missing)
    }

    pub(crate) fn kinds(&self) -> Result<&dyn Kinds, LibraryError> {
        self.kinds.as_deref().ok_or(LibraryError::Missing)
    }

    fn secrets(&self) -> Result<&dyn SecretStore, LibraryError> {
        self.secrets.as_deref().ok_or(LibraryError::Missing)
    }

    /// Validates a record. Possible keys in it need an explicit confirmation.
    pub fn check_source(&self, record: &SourceRecord, no_secret: bool) -> Result<(), LibraryError> {
        let flaws = self.kinds()?.check(record);
        if !flaws.is_empty() {
            return Err(LibraryError::Flawed(flaws));
        }
        let found = if no_secret {
            Vec::new()
        } else {
            find_secrets(record)
        };
        if found.is_empty() {
            Ok(())
        } else {
            Err(LibraryError::HoldsSecret(found))
        }
    }

    /// Adds a source. Shared ones should be added disabled.
    pub fn add_source(
        &self,
        record: &SourceRecord,
        enabled: bool,
        no_secret: bool,
    ) -> Result<SourceEntry, LibraryError> {
        self.check_source(record, no_secret)?;
        let id = self.library()?.add(record, enabled)?;
        self.library()?.get(&id)
    }

    /// `base` is the revision that was edited. Fails if it is outdated.
    pub fn update_source(
        &self,
        id: &str,
        base: i64,
        record: &SourceRecord,
        no_secret: bool,
    ) -> Result<SourceEntry, LibraryError> {
        self.check_source(record, no_secret)?;
        self.library()?.update(id, base, record)?;
        self.library()?.get(id)
    }

    /// Saves an old revision as the newest one.
    pub fn roll_back_source(&self, id: &str, revision: i64) -> Result<SourceEntry, LibraryError> {
        let library = self.library()?;
        let record = library.revision(id, revision)?;
        library.update(id, library.get(id)?.row.revision, &record)?;
        library.get(id)
    }

    /// Copies a source. The copy starts disabled.
    pub fn duplicate_source(&self, id: &str, name: &str) -> Result<SourceEntry, LibraryError> {
        let library = self.library()?;
        let mut record = library.get(id)?.record;
        record.name = tidy(name);
        if record.name.is_empty() {
            return Err(InvalidValue.into());
        }
        library.get(&library.add(&record, false)?)
    }

    /// Exports a source as YAML. Fails if it seems to contain a key.
    pub fn export_source(&self, id: &str, no_secret: bool) -> Result<String, LibraryError> {
        let library = self.library()?;
        let mut record = library.get(id)?.record;
        if let Some(s) = &mut record.script {
            // Local path: useless elsewhere and may contain the user name.
            s.folder = None;
        }
        let found = if no_secret {
            Vec::new()
        } else {
            find_secrets(&record)
        };
        if !found.is_empty() {
            return Err(LibraryError::HoldsSecret(found));
        }
        library.write_yaml(&record)
    }

    pub fn preview_source(&self, record: &SourceRecord) -> Result<Preview, LibraryError> {
        Ok(self.kinds()?.preview(record))
    }

    /// Converts a `curl` command into a draft. `value` is the sample value in it.
    pub fn draft_from_curl(&self, text: &str, value: &str) -> Result<Draft, LibraryError> {
        let draft = self.kinds()?.read_curl(text, value);
        draft.ok_or_else(|| LibraryError::Flawed(vec![Flaw::new("text", FlawKind::Unreadable)]))
    }

    /// Drops incomplete mapping rules, so a draft can be tested before it is finished.
    fn without_broken_rules(&self, record: &SourceRecord) -> Result<SourceRecord, LibraryError> {
        let mut left = record.clone();
        loop {
            let mut flaws = self.kinds()?.check(&left);
            flaws.retain(|f| !(left.mapping.is_empty() && f.field == "mapping"));
            let broken = |i: usize| {
                flaws
                    .iter()
                    .any(|f| f.field.starts_with(&format!("mapping[{i}].")))
            };
            let good: Vec<_> = (0..left.mapping.len()).filter(|i| !broken(*i)).collect();
            if flaws.is_empty() {
                return Ok(left);
            }
            // Each round removes a rule, otherwise the flaw is elsewhere.
            if good.len() == left.mapping.len() || flaws.iter().any(|f| !f.field.starts_with("mapping[")) {
                return Err(LibraryError::Flawed(flaws));
            }
            left.mapping = good.into_iter().map(|i| left.mapping[i].clone()).collect();
        }
    }

    /// Page to open for a source: the link itself, filled in if possible, or its website, docs or terms.
    pub fn source_link(
        &self,
        id: &str,
        page: SourcePage,
        input: Option<(EntityType, &str)>,
    ) -> Result<String, LibraryError> {
        let record = self.library()?.get(id)?.record;
        let about = match page {
            SourcePage::Link => None,
            SourcePage::SignUp => Some(record.auth.as_ref().and_then(|a| a.sign_up.clone())),
            SourcePage::Terms => Some(record.terms.clone()),
        };
        if let Some(about) = about {
            // Validate again: the library file may have been edited by hand.
            return about
                .filter(|u| url::Url::parse(u).is_ok_and(|u| matches!(u.scheme(), "http" | "https")))
                .ok_or(LibraryError::NotAllowed);
        }
        let input = input.map(|(kind, value)| sample(kind, value)).transpose()?;
        let link = self.kinds()?.link(&record, input.as_ref());
        link.map_err(|_| LibraryError::NotAllowed)
    }

    /// Runs a saved or unsaved record without writing to a case.
    ///
    /// `id` is the source it belongs to, for its limits and approvals.
    pub async fn test_source(
        &self,
        id: Option<&str>,
        record: SourceRecord,
        kind: EntityType,
        value: &str,
        options: RunOptions,
    ) -> Result<TestReport, LibraryError> {
        let input = sample(kind, value)?;
        let record = self.without_broken_rules(&record)?;
        if !record.input.types.contains(input.kind()) {
            return Err(LibraryError::NotAllowed);
        }
        let library = self.library()?;
        let saved = id.map(|id| library.get(id)).transpose()?;
        // The result is stored per revision, so unsaved edits don't count.
        let same = saved.filter(|s| s.record == record).map(|s| s.row);
        // Can't clash with a real id. All unsaved drafts share one limiter.
        let source = ready(self.kinds()?, id.unwrap_or("a new one"), 0, record);
        let source = source.ok_or(LibraryError::NotAllowed)?;
        let options = RunOptions {
            limit: Some(options.limit.unwrap_or(TEST_RESULTS).min(TEST_RESULTS)),
            ..options
        };
        let quiet = self.case().is_ok_and(|c| c.is_protected());
        let report = self.runs.test(source, input, options, quiet).await;
        let passed = match report.outcome {
            Outcome::Found | Outcome::PartlyDone => Some(true),
            Outcome::NothingFound => None, // proves nothing either way
            Outcome::CouldNotCheck => Some(false),
        };
        if let Some((row, passed)) = same.zip(passed) {
            library.tested(&row.id, row.revision, passed)?;
        }
        Ok(report)
    }

    pub fn allow_local(&self, id: &str, addresses: &[String]) -> Result<SourceEntry, LibraryError> {
        let addresses = each_origin(addresses, origin)?;
        self.library()?.allow_local(id, &addresses)?;
        self.library()?.get(id)
    }

    pub fn route(&self) -> Result<Route, LibraryError> {
        self.library()?.route()
    }

    /// Changes the network route for all further requests.
    pub fn set_route(&self, route: &Route) -> Result<Route, LibraryError> {
        let route = route.checked()?;
        let library = self.library()?;
        let network = self.network.as_deref().ok_or(LibraryError::Missing)?;
        let before = library.route();
        let same = before.as_ref().is_ok_and(|b| *b == route);
        // ETags would let the map service recognise the user behind a new proxy.
        let forget = || {
            let done = if same { Ok(()) } else { self.tiles.forget() };
            done.map_err(|e| LibraryError::Storage(Box::new(e)))
        };
        forget()?;
        network.follow(&route)?;
        if let Err(e) = library.set_route(&route) {
            // Save first, so the running state matches the next start.
            if before.and_then(|b| network.follow(&b)).is_err() {
                network.stop();
            }
            return Err(e);
        }
        // Tiles that were requested on the old route in the meantime.
        forget()?;
        Ok(route)
    }

    /// Credentials and whether their key exists.
    pub fn credentials(&self) -> Result<Vec<(Credential, bool)>, LibraryError> {
        let (library, secrets) = (self.library()?, self.secrets()?);
        library
            .credentials()?
            .into_iter()
            .map(|c| secrets.get(&c.id).map(|s| (c, s.is_some())))
            .collect()
    }

    pub fn keys_last(&self) -> Result<bool, LibraryError> {
        Ok(self.secrets()?.is_lasting())
    }

    pub fn add_credential(
        &self,
        name: &str,
        secret: &Secret,
        hosts: &[String],
    ) -> Result<String, LibraryError> {
        let (library, secrets) = (self.library()?, self.secrets()?);
        let hosts = each_origin(hosts, origin_for_key)?;
        checked_key(secret)?;
        let id = library.add_credential(&label(name)?, &hosts)?;
        if let Err(e) = secrets.set(&id, secret) {
            // Don't leave a credential behind that looks usable.
            let _ = library.delete_credential(&id);
            return Err(e);
        }
        Ok(id)
    }

    /// `None` leaves a field unchanged.
    pub fn update_credential(
        &self,
        id: &str,
        name: Option<&str>,
        secret: Option<&Secret>,
        hosts: Option<&[String]>,
        together: Option<bool>,
    ) -> Result<(), LibraryError> {
        let (library, secrets) = (self.library()?, self.secrets()?);
        let name = name.map(label).transpose()?;
        let hosts = hosts.map(|h| each_origin(h, origin_for_key)).transpose()?;
        secret.map(checked_key).transpose()?;
        let before = library.credentials()?.into_iter().find(|c| c.id == id);
        let before = before.ok_or(LibraryError::NotFound)?;
        library.update_credential(id, name.as_deref(), hosts.as_deref(), together)?;
        let Some(Err(e)) = secret.map(|s| secrets.set(id, s)) else {
            return Ok(());
        };
        // The old key was not meant for the new addresses.
        library.update_credential(id, Some(&before.name), Some(&before.hosts), Some(before.together))?;
        Err(e)
    }

    /// Deletes a credential and its key. Sources keep the reference and report a missing key.
    pub fn delete_credential(&self, id: &str) -> Result<(), LibraryError> {
        let (library, secrets) = (self.library()?, self.secrets()?);
        if !library.credentials()?.iter().any(|c| c.id == id) {
            return Err(LibraryError::NotFound);
        }
        // Key first, so a failure leaves the credential for another attempt.
        secrets.delete(id)?;
        library.delete_credential(id)
    }
}

fn label(name: &str) -> Result<String, InvalidValue> {
    let name = tidy(name);
    let ok = !name.is_empty() && name.len() <= 100;
    ok.then_some(name).ok_or(InvalidValue)
}

fn checked_key(s: &Secret) -> Result<(), InvalidValue> {
    let s = s.reveal();
    let ok = s.len() >= SHORTEST_KEY && s.trim() == s && !s.contains(char::is_control);
    ok.then_some(()).ok_or(InvalidValue)
}

/// Normalises origins. Invalid ones are an error, not skipped.
fn each_origin(
    addresses: &[String],
    form: impl Fn(&str) -> Option<String>,
) -> Result<Vec<String>, InvalidValue> {
    let mut all: Vec<String> = addresses
        .iter()
        .map(|a| form(a).ok_or(InvalidValue))
        .collect::<Result<_, _>>()?;
    all.sort();
    all.dedup();
    Ok(all)
}

/// Sample value for a test.
fn sample(kind: EntityType, value: &str) -> Result<Entity, InvalidValue> {
    if kind.needs_identity() {
        // `lei:` plus number addresses an entity by its official number.
        let known = value.trim().split_once(':').filter(|(register, number)| {
            let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_');
            !register.is_empty() && register.chars().all(plain) && !number.contains(char::is_whitespace)
        });
        let identity = known.map_or(Identity::Within("test"), |(register, number)| {
            Identity::Official { register, number }
        });
        Entity::named(kind, value, identity)
    } else {
        Entity::new(kind, value)
    }
}
