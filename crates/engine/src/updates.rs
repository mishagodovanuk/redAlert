//! Updates of the default sources.
//!
//! Three-way comparison between the source as shipped, as it is now, and as it is in the new pack. This
//! separates user edits from changes in the pack.

use crate::{Engine, Http, HttpRequest, LibraryError, SourceError};
use osint_model::{Problem, RequestMethod, SourceKind, SourceRecord, find_secrets};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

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
    /// Ids that are added disabled.
    pub off: HashSet<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HandedOut {
    pub id: String,
    /// As shipped, including updates applied since. `None` if unknown.
    pub given: Option<SourceRecord>,
    /// Current revision and record, `None` if deleted.
    pub now: Option<(i64, SourceRecord)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Taken {
    pub id: String,
    pub base: Option<i64>,
    pub record: SourceRecord,
    pub given: SourceRecord,
    /// Only for new sources. Existing ones keep their state.
    pub enabled: bool,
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
    pub source: String,
    pub name: String,
    pub does: SourceKind,
    pub kind: OfferKind,
    pub base: Option<i64>,
    pub off: bool,
    /// Empty for a new source.
    pub fields: Vec<FieldChange>,
    /// Hosts it doesn't contact yet. Empty for a new source.
    pub new_hosts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Updates {
    pub number: u32,
    pub made: String,
    /// Whether a download address is configured. Packs can always be read from a file.
    pub can_download: bool,
    pub offers: Vec<Offer>,
    /// Sources this version can't use.
    pub skipped: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct Take {
    pub source: String,
    /// Revision the change was offered for. Rejected if the source was edited since.
    #[serde(default)]
    pub base: Option<i64>,
    /// Fields to apply, all if `None`. Edited sources need an explicit list.
    #[serde(default)]
    pub fields: Option<Vec<String>>,
}

type Fields = Map<String, Value>;

fn fields(record: &SourceRecord) -> Result<Fields, LibraryError> {
    match serde_json::to_value(record) {
        Ok(Value::Object(o)) => Ok(o),
        Ok(_) => Err(LibraryError::Damaged),
        Err(e) => Err(LibraryError::Storage(Box::new(e))),
    }
}

fn with_fields(
    record: &SourceRecord,
    from: &SourceRecord,
    names: &[String],
) -> Result<SourceRecord, LibraryError> {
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
fn changes(
    given: &SourceRecord,
    now: &SourceRecord,
    next: &SourceRecord,
) -> Result<Vec<FieldChange>, LibraryError> {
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

/// Parsed pack and the ids this version can't use.
type Read = (Pack, Vec<(String, SourceRecord)>, Vec<String>);

impl Engine {
    fn newest_pack(&self) -> Result<Read, LibraryError> {
        let library = self.library()?;
        let mut pack = library.pack()?;
        let (mut good, mut skipped) = (Vec::new(), Vec::new());
        for (id, text) in std::mem::take(&mut pack.sources) {
            // The signature proves the author, not that this version can read the record.
            match library.read_yaml(&text) {
                // Packs must never deliver scripts, signed or not.
                Ok(r) if r.kind != SourceKind::Script && self.check_source(&r, false).is_ok() => {
                    good.push((id, r));
                }
                _ => skipped.push(id),
            }
        }
        Ok((pack, good, skipped))
    }

    /// Changes offered by the newest known pack. Offline.
    pub fn updates(&self) -> Result<Updates, LibraryError> {
        let library = self.library()?;
        let (pack, sources, skipped) = self.newest_pack()?;
        let had = library.handed_out()?;
        let had: HashMap<&str, &HandedOut> = had.iter().map(|h| (&*h.id, h)).collect();
        let mut offers = Vec::new();
        for (id, next) in sources {
            let mut offer = Offer {
                off: pack.off.contains(&id),
                source: id,
                name: next.name.clone(),
                does: next.kind,
                kind: OfferKind::New,
                base: None,
                fields: Vec::new(),
                new_hosts: Vec::new(),
            };
            if let Some(h) = had.get(&*offer.source) {
                // Deleted sources stay deleted.
                let Some((revision, now)) = &h.now else { continue };
                let given = h.given.as_ref().unwrap_or(now);
                offer.fields = changes(given, now, &next)?;
                if offer.fields.is_empty() {
                    continue;
                }
                let edited = given != now;
                offer.kind = if edited {
                    OfferKind::Edited
                } else {
                    OfferKind::Changed
                };
                offer.off = false;
                offer.base = Some(*revision);
                offer.name.clone_from(&now.name);
                let old = self.preview_source(now)?.hosts;
                offer.new_hosts = self.preview_source(&next)?.hosts;
                offer.new_hosts.retain(|a| !old.contains(a));
            }
            offers.push(offer);
        }
        Ok(Updates {
            number: pack.number,
            made: pack.made,
            can_download: self.http.is_some() && library.pack_address().is_some(),
            offers,
            skipped,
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
        let (pack, sources, _) = self.newest_pack()?;
        if pack.number != number {
            return Err(LibraryError::Changed);
        }
        let sources: HashMap<String, SourceRecord> = sources.into_iter().collect();
        let had = library.handed_out()?;
        let had: HashMap<&str, &HandedOut> = had.iter().map(|h| (&*h.id, h)).collect();
        let mut seen = HashSet::new();
        let mut all = Vec::new();
        for take in takes {
            let next = sources.get(&take.source).ok_or(LibraryError::NotFound)?;
            if !seen.insert(&*take.source) {
                return Err(LibraryError::NotAllowed);
            }
            let mut taken = Taken {
                id: take.source.clone(),
                base: take.base,
                record: next.clone(),
                given: next.clone(),
                enabled: !pack.off.contains(&take.source),
            };
            match had.get(&*take.source) {
                None if take.base.is_none() => {}
                None => return Err(LibraryError::NotFound),
                Some(h) => {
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
                            // Partial updates can be inconsistent, so validate. Keys in user fields were
                            // confirmed before.
                            self.check_source(&taken.record, !find_secrets(now).is_empty())?;
                        }
                    }
                }
            }
            all.push(taken);
        }
        library.take(&all)?;
        Ok(u32::try_from(all.len()).unwrap_or(u32::MAX))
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
