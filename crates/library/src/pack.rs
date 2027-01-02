//! Signed packs of default sources, recipes and rules.
//!
//! Format: signature in the first line, followed by JSON. Nothing is parsed before the signature has been
//! verified.

use crate::{DEFAULT_RECIPES, DEFAULT_RULES, DEFAULTS, Result};
use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use osint_engine::{LARGEST_PACK, LibraryError, Pack, Releases};
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};

/// Domain separation: part of the signed message.
const CONTEXT: &[u8] = b"osint default sources 1\n";
/// Bundled pack version, download addresses and trusted keys.
const ORIGIN: &str = include_str!("../../../sources/updates.json");
/// Sources that are added disabled.
const OFF: &str = include_str!("../../../sources/off.json");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct About {
    number: u32,
    made: String,
    address: Option<String>,
    releases: Option<Releases>,
    keys: Vec<String>,
}

#[derive(Deserialize)]
struct Body {
    number: u32,
    made: String,
    sources: BTreeMap<String, String>,
    // Missing in older packs.
    #[serde(default)]
    recipes: BTreeMap<String, String>,
    #[serde(default)]
    rules: BTreeMap<String, String>,
    #[serde(default)]
    off: HashSet<String>,
}

fn owned(all: &[(&str, &str)]) -> Vec<(String, String)> {
    all.iter()
        .map(|(id, text)| ((*id).to_owned(), (*text).to_owned()))
        .collect()
}

/// Origin of the default sources and the keys that may sign them.
#[derive(Debug, Clone)]
pub struct Origin {
    number: u32,
    made: String,
    address: Option<String>,
    releases: Option<Releases>,
    keys: Vec<Vec<u8>>,
    off: HashSet<String>,
}

impl Origin {
    pub fn of_this_app() -> Result<Self> {
        let about: About = serde_json::from_str(ORIGIN).map_err(|_| LibraryError::Damaged)?;
        // Only for the build used by `check:desktop`.
        let extra = option_env!("OSINT_CHECK_KEY").map(str::to_owned);
        let keys = about.keys.into_iter().chain(extra);
        Ok(Self {
            number: about.number,
            made: about.made,
            address: about.address,
            releases: about.releases,
            off: serde_json::from_str(OFF).map_err(|_| LibraryError::Damaged)?,
            keys: keys
                .map(|k| STANDARD.decode(k).ok().filter(|k| k.len() == 32))
                .collect::<Option<_>>()
                .ok_or(LibraryError::Damaged)?,
        })
    }

    /// Same sources with another address and other keys.
    #[must_use]
    pub fn trusting(self, address: Option<&str>, keys: &[[u8; 32]]) -> Self {
        Self {
            address: address.map(str::to_owned),
            keys: keys.iter().map(|k| k.to_vec()).collect(),
            ..self
        }
    }

    pub(crate) const fn releases(&self) -> Option<&Releases> {
        self.releases.as_ref()
    }

    pub(crate) fn address(&self) -> Option<&str> {
        self.address.as_deref()
    }

    pub(crate) fn own(&self) -> Pack {
        Pack {
            number: self.number,
            made: self.made.clone(),
            off: self.off.clone(),
            sources: owned(DEFAULTS),
            recipes: owned(DEFAULT_RECIPES),
            rules: owned(DEFAULT_RULES),
        }
    }

    pub(crate) fn read(&self, text: &str) -> Result<Pack> {
        let bad = || LibraryError::BadSignature;
        if text.len() > LARGEST_PACK {
            return Err(bad());
        }
        let (signature, body) = text.split_once('\n').ok_or_else(bad)?;
        let signature = STANDARD.decode(signature.trim_end()).map_err(|_| bad())?;
        let signed = [CONTEXT, body.as_bytes()].concat();
        let right = |k: &Vec<u8>| {
            UnparsedPublicKey::new(&ED25519, k)
                .verify(&signed, &signature)
                .is_ok()
        };
        if !self.keys.iter().any(right) {
            return Err(bad());
        }
        let body: Body = serde_json::from_str(body).map_err(|_| LibraryError::NewerVersion)?;
        let id = |s: &String| {
            (1..=100).contains(&s.len())
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        };
        let mut ids = body
            .sources
            .keys()
            .chain(body.recipes.keys())
            .chain(body.rules.keys());
        if !ids.all(id) {
            return Err(LibraryError::Damaged);
        }
        Ok(Pack {
            number: body.number,
            made: body.made,
            off: body.off,
            sources: body.sources.into_iter().collect(),
            recipes: body.recipes.into_iter().collect(),
            rules: body.rules.into_iter().collect(),
        })
    }
}
