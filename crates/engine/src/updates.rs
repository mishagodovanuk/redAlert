//! Updates of the default sources, recipes and rules.
//!
//! Three-way comparison between the entry as shipped, as it is now, and as it is in the new pack. This
//! separates user edits from changes in the pack.

use crate::{Engine, Http, HttpRequest, LibraryError, SourceError};
use osint_model::{
    Flaw, LocalText, Problem, Recipe, RequestMethod, Rule, SourceKind, SourceRecord, find_secrets,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// The current pack is a bit over 1 MB.
pub const LARGEST_PACK: usize = 16 << 20;
const MOST_REDIRECTS: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pack {
    /// Increases with every pack.
    pub number: u32,
    /// Date, e.g. `2026-12-29`.
    pub made: String,
    pub sources: Vec<(String, String)>,
    pub recipes: Vec<(String, String)>,
    pub rules: Vec<(String, String)>,
    /// Ids of sources that are added disabled.
    pub off: HashSet<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HandedOut<T = SourceRecord> {
    pub id: String,
    /// As shipped, including updates applied since. `None` if unknown.
    pub given: Option<T>,
    /// Current revision and record, `None` if deleted.
    pub now: Option<(i64, T)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Taken<T = SourceRecord> {
    pub id: String,
    pub base: Option<i64>,
    pub record: T,
    pub given: T,
    /// Only for new sources. Existing ones keep their state.
    pub enabled: bool,
}

/// Chosen changes of a pack.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Picks {
    pub sources: Vec<Taken>,
    pub recipes: Vec<Taken<Recipe>>,
    pub rules: Vec<Taken<Rule>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum OfferOf {
    Source,
    Recipe,
    Rule,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum OfferKind {
    /// Never in this library before.
    New,
    Changed,
    Edited,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FieldChange {
    pub field: String,
    /// Current value as JSON, `None` if unset.
    pub before: Option<String>,
    pub after: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Offer {
    pub of: OfferOf,
    /// Unique together with `of`.
    pub id: String,
    pub name: LocalText,
    /// Only for sources.
    pub does: Option<SourceKind>,
    pub kind: OfferKind,
    pub base: Option<i64>,
    pub off: bool,
    /// Empty for a new entry.
    pub fields: Vec<FieldChange>,
    /// Hosts it doesn't contact yet. Empty for a new source.
    pub new_hosts: Vec<String>,
    /// Sources of a recipe that are not in the library.
    pub missing: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Updates {
    pub number: u32,
    pub made: String,
    /// Whether a download address is configured. Packs can always be read from a file.
    pub can_download: bool,
    pub offers: Vec<Offer>,
    /// Entries this version can't use.
    pub skipped: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct Take {
    pub of: OfferOf,
    pub id: String,
    /// Revision the change was offered for. Rejected if the entry was edited since.
    #[serde(default)]
    pub base: Option<i64>,
    /// Fields to apply, all if `None`. Edited entries need an explicit list.
    #[serde(default)]
    pub fields: Option<Vec<String>>,
}

type Fields = Map<String, Value>;

fn fields(record: &impl Serialize) -> Result<Fields, LibraryError> {
    match serde_json::to_value(record) {
        Ok(Value::Object(o)) => Ok(o),
        Ok(_) => Err(LibraryError::Damaged),
        Err(e) => Err(LibraryError::Storage(Box::new(e))),
    }
}

fn with_fields<T: Serialize + DeserializeOwned>(
    record: &T,
    from: &T,
    names: &[String],
) -> Result<T, LibraryError> {
    let (mut to, mut from) = (fields(record)?, fields(from)?);
    for name in names {
        match from.remove(name) {
            Some(v) => to.insert(name.clone(), v),
            None => to.remove(name),
        };
    }
    serde_json::from_value(Value::Object(to)).map_err(|_| LibraryError::NotAllowed)
}

/// Fields changed by the pack that don't already have the new value.
fn changes<T: Serialize>(given: &T, now: &T, next: &T) -> Result<Vec<FieldChange>, LibraryError> {
    let (given, now, next) = (fields(given)?, fields(now)?, fields(next)?);
    let mut names: Vec<&String> = given.keys().chain(next.keys()).collect();
    names.sort();
    names.dedup();
    let differs = |n: &&String| next.get(*n) != given.get(*n) && next.get(*n) != now.get(*n);
    let text = |all: &Fields, n: &String| all.get(n).map(Value::to_string);
    Ok(names
        .into_iter()
        .filter(differs)
        .map(|n| FieldChange {
            field: n.clone(),
            before: text(&now, n),
            after: text(&next, n),
        })
        .collect())
}

/// Offer for an entry, `None` if there is nothing to take.
fn offer<T: Serialize + PartialEq>(
    of: OfferOf,
    id: &str,
    next: &T,
    had: Option<&HandedOut<T>>,
    name: impl Fn(&T) -> LocalText,
) -> Result<Option<Offer>, LibraryError> {
    let mut offer = Offer {
        of,
        id: id.to_owned(),
        name: name(next),
        does: None,
        kind: OfferKind::New,
        base: None,
        off: false,
        fields: Vec::new(),
        new_hosts: Vec::new(),
        missing: Vec::new(),
    };
    if let Some(h) = had {
        // Deleted entries stay deleted.
        let Some((revision, now)) = &h.now else {
            return Ok(None);
        };
        let given = h.given.as_ref().unwrap_or(now);
        offer.fields = changes(given, now, next)?;
        if offer.fields.is_empty() {
            return Ok(None);
        }
        offer.kind = if given == now {
            OfferKind::Changed
        } else {
            OfferKind::Edited
        };
        offer.base = Some(*revision);
        offer.name = name(now);
    }
    Ok(Some(offer))
}

/// Entry after the chosen change. `check` gets the current and the combined record of a partial update.
fn taken<T: Serialize + DeserializeOwned + Clone + PartialEq>(
    take: &Take,
    next: &T,
    had: Option<&HandedOut<T>>,
    check: impl FnOnce(&T, &T) -> Result<(), LibraryError>,
) -> Result<Taken<T>, LibraryError> {
    let mut taken = Taken {
        id: take.id.clone(),
        base: take.base,
        record: next.clone(),
        given: next.clone(),
        enabled: true,
    };
    let Some(h) = had else {
        return match take.base {
            None => Ok(taken),
            Some(_) => Err(LibraryError::NotFound),
        };
    };
    let (revision, now) = h.now.as_ref().ok_or(LibraryError::Changed)?;
    if take.base != Some(*revision) {
        return Err(LibraryError::Changed);
    }
    let given = h.given.as_ref().unwrap_or(now);
    match &take.fields {
        None if given == now => {}
        None => return Err(LibraryError::NotAllowed),
        Some(names) => {
            let offered = changes(given, now, next)?;
            if !names.iter().all(|n| offered.iter().any(|c| c.field == *n)) {
                return Err(LibraryError::NotAllowed);
            }
            taken.record = with_fields(now, next, names)?;
            taken.given = with_fields(given, next, names)?;
            // Partial updates can be inconsistent.
            check(now, &taken.record)?;
        }
    }
    Ok(taken)
}

fn by_id<T>(all: &[HandedOut<T>]) -> HashMap<&str, &HandedOut<T>> {
    all.iter().map(|h| (&*h.id, h)).collect()
}

fn sound(flaws: Vec<Flaw>) -> Result<(), LibraryError> {
    if flaws.is_empty() {
        Ok(())
    } else {
        Err(LibraryError::Flawed(flaws))
    }
}

/// Parsed pack.
struct Read {
    number: u32,
    made: String,
    off: HashSet<String>,
    sources: BTreeMap<String, SourceRecord>,
    recipes: BTreeMap<String, Recipe>,
    rules: BTreeMap<String, Rule>,
    /// Ids this version can't use.
    skipped: Vec<String>,
}

impl Engine {
    fn newest_pack(&self) -> Result<Read, LibraryError> {
        fn sort<T>(
            texts: Vec<(String, String)>,
            skipped: &mut Vec<String>,
            read: impl Fn(&str) -> Result<T, LibraryError>,
        ) -> BTreeMap<String, T> {
            let mut good = BTreeMap::new();
            for (id, text) in texts {
                match read(&text) {
                    Ok(r) => drop(good.insert(id, r)),
                    Err(_) => skipped.push(id),
                }
            }
            good
        }
        let library = self.library()?;
        let pack = library.pack()?;
        let mut skipped = Vec::new();
        // The signature proves the author, not that this version can read the record.
        let sources = sort(pack.sources, &mut skipped, |text| {
            let r = library.read_yaml(text)?;
            // Packs must never deliver scripts, signed or not.
            if r.kind == SourceKind::Script {
                return Err(LibraryError::NotAllowed);
            }
            self.check_source(&r, false).map(|_| r)
        });
        let recipes = sort(pack.recipes, &mut skipped, |text| self.parse_recipe(text));
        let rules = sort(pack.rules, &mut skipped, |text| self.parse_rule(text));
        Ok(Read {
            number: pack.number,
            made: pack.made,
            off: pack.off,
            sources,
            recipes,
            rules,
            skipped,
        })
    }

    /// Changes offered by the newest known pack. Offline.
    pub fn updates(&self) -> Result<Updates, LibraryError> {
        let library = self.library()?;
        let pack = self.newest_pack()?;
        let mut offers = Vec::new();

        let had = library.handed_out()?;
        let had = by_id(&had);
        for (id, next) in &pack.sources {
            let had = had.get(&**id).copied();
            let name = |r: &SourceRecord| LocalText::One(r.name.clone());
            let Some(mut offer) = offer(OfferOf::Source, id, next, had, name)? else {
                continue;
            };
            offer.does = Some(next.kind);
            match had.and_then(|h| h.now.as_ref()) {
                None => offer.off = pack.off.contains(id),
                Some((_, now)) => {
                    let old = self.preview_source(now)?.hosts;
                    offer.new_hosts = self.preview_source(next)?.hosts;
                    offer.new_hosts.retain(|a| !old.contains(a));
                }
            }
            offers.push(offer);
        }

        let here: HashSet<String> = library.list(false)?.into_iter().map(|s| s.id).collect();
        let had = library.handed_out_recipes()?;
        let had = by_id(&had);
        for (id, next) in &pack.recipes {
            let name = |r: &Recipe| LocalText::One(r.name.clone());
            if let Some(mut offer) = offer(OfferOf::Recipe, id, next, had.get(&**id).copied(), name)? {
                let asked: BTreeSet<&String> = next.steps.iter().flat_map(|s| &s.sources).collect();
                offer.missing = asked
                    .into_iter()
                    .filter(|s| !here.contains(*s))
                    .cloned()
                    .collect();
                offers.push(offer);
            }
        }

        let had = library.handed_out_rules()?;
        let had = by_id(&had);
        for (id, next) in &pack.rules {
            let name = |r: &Rule| r.name.clone();
            offers.extend(offer(OfferOf::Rule, id, next, had.get(&**id).copied(), name)?);
        }
        Ok(Updates {
            number: pack.number,
            made: pack.made,
            can_download: self.http.is_some() && library.pack_address().is_some(),
            offers,
            skipped: pack.skipped,
        })
    }

    /// Reads a pack from a file.
    pub fn read_updates(&self, text: &str) -> Result<Updates, LibraryError> {
        self.library()?.keep_pack(text)?;
        self.updates()
    }

    /// Downloads the newest pack.
    pub async fn download_updates(&self) -> Result<Updates, LibraryError> {
        let address = self.library()?.pack_address().ok_or(LibraryError::NotAllowed)?;
        let http = self.http.as_deref().ok_or(LibraryError::Missing)?;
        let body = download(http, address, LARGEST_PACK)
            .await
            .map_err(LibraryError::Download)?;
        let text = String::from_utf8(body).map_err(|_| LibraryError::BadSignature)?;
        self.read_updates(&text)
    }

    /// Applies the chosen changes of a pack, all or nothing.
    pub fn take_updates(&self, number: u32, takes: &[Take]) -> Result<u32, LibraryError> {
        let library = self.library()?;
        let pack = self.newest_pack()?;
        if pack.number != number {
            return Err(LibraryError::Changed);
        }
        let (sources, recipes, rules) = (
            library.handed_out()?,
            library.handed_out_recipes()?,
            library.handed_out_rules()?,
        );
        let (sources, recipes, rules) = (by_id(&sources), by_id(&recipes), by_id(&rules));
        let mut seen = HashSet::new();
        let mut picks = Picks::default();
        for take in takes {
            let id = &*take.id;
            if !seen.insert((take.of, id)) {
                return Err(LibraryError::NotAllowed);
            }
            let none = || LibraryError::NotFound;
            match take.of {
                OfferOf::Source => {
                    let next = pack.sources.get(id).ok_or_else(none)?;
                    // Keys in user fields were confirmed before.
                    let check = |now: &SourceRecord, r: &SourceRecord| {
                        self.check_source(r, !find_secrets(now).is_empty()).map(|_| ())
                    };
                    let mut one = taken(take, next, sources.get(id).copied(), check)?;
                    one.enabled = !pack.off.contains(id);
                    picks.sources.push(one);
                }
                OfferOf::Recipe => {
                    let next = pack.recipes.get(id).ok_or_else(none)?;
                    let had = recipes.get(id).copied();
                    picks
                        .recipes
                        .push(taken(take, next, had, |_, r| sound(r.check()))?);
                }
                OfferOf::Rule => {
                    let next = pack.rules.get(id).ok_or_else(none)?;
                    let had = rules.get(id).copied();
                    picks.rules.push(taken(take, next, had, |_, r| sound(r.check()))?);
                }
            }
        }
        library.take(&picks)?;
        Ok(u32::try_from(takes.len()).unwrap_or(u32::MAX))
    }
}

/// Fetches a file of the project. Follows redirects, but never to plain HTTP.
pub(crate) async fn download(http: &dyn Http, address: &str, largest: usize) -> Result<Vec<u8>, SourceError> {
    let mut url = address.to_owned();
    for _ in 0..=MOST_REDIRECTS {
        if !url.starts_with("https://") {
            return Err(Problem::Unavailable.into());
        }
        let reply = http
            .send(HttpRequest {
                method: RequestMethod::Get,
                url: url.clone(),
                headers: Vec::new(),
                body: None,
                allow_local: false,
                largest,
            })
            .await?;
        match (reply.status, reply.location) {
            (200, _) => return Ok(reply.body),
            (301 | 302 | 303 | 307 | 308, Some(to)) => {
                let next = url::Url::parse(&url).and_then(|u| u.join(&to));
                url = next.map_err(|_| Problem::Unavailable)?.into();
            }
            _ => break,
        }
    }
    Err(Problem::Unavailable.into())
}
