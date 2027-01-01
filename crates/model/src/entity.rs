use crate::value;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

/// Entity type, e.g. `domain`. Open set: users and plugins can add their own.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, type = "string"))]
pub struct EntityType(Cow<'static, str>);

macro_rules! types {
    ($($name:ident $text:literal),* $(,)?) => {
        impl EntityType {
            $(#[doc = concat!("The built-in type `", $text, "`.")]
            pub const $name: Self = Self(Cow::Borrowed($text));)*
            pub const BUILT_IN: &[Self] = &[$(Self::$name),*];
        }
    };
}
types! {
    DOMAIN "domain", IP "ip", ASN "asn", NETBLOCK "netblock", URL "url", CERTIFICATE "certificate",
    EMAIL "email", USERNAME "username", ACCOUNT "account", PERSON "person", COMPANY "company",
    ADDRESS "address", LOCATION "location", PHONE "phone", FILE_HASH "file_hash", MALWARE "malware",
    VULNERABILITY "vulnerability",
}

impl EntityType {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Types whose name is not unique (people, companies).
    #[must_use]
    pub fn needs_identity(&self) -> bool {
        *self == Self::PERSON || *self == Self::COMPANY
    }
}

impl TryFrom<String> for EntityType {
    type Error = InvalidValue;
    fn try_from(s: String) -> Result<Self, InvalidValue> {
        let ok = s.len() <= 40
            && s.starts_with(|c: char| c.is_ascii_lowercase())
            && s.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        if ok {
            Ok(Self(Cow::Owned(s)))
        } else {
            Err(InvalidValue)
        }
    }
}

impl From<EntityType> for String {
    fn from(t: EntityType) -> Self {
        t.0.into_owned()
    }
}

impl std::fmt::Display for EntityType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Value doesn't fit the type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the value does not fit its type")]
pub struct InvalidValue;

/// Identity of a person or company, since names are not unique.
#[derive(Debug, Clone, Copy)]
pub enum Identity<'a> {
    /// Registration number and its register.
    Official {
        /// Issuer, e.g. `lei`. Numbers are upper-cased unless the name ends in `_exact`.
        register: &'a str,
        number: &'a str,
    },
    /// No number known. The name is only unique within this scope, e.g. one lookup.
    Within(&'a str),
}

/// Normalised value. Equal entities compare equal.
///
/// Can only be constructed through normalisation.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Entity {
    kind: EntityType,
    value: String,
    display: String,
    wildcard: bool,
}

impl Entity {
    pub fn new(kind: EntityType, text: &str) -> Result<Self, InvalidValue> {
        if kind.needs_identity() {
            return Err(InvalidValue);
        }
        let v = value::normalise(&kind, text)?;
        Ok(Self {
            kind,
            value: v.value,
            display: v.display,
            wildcard: v.wildcard,
        })
    }

    /// File, identified by its hash and displayed by name.
    pub fn file(hash: &str, name: &str) -> Result<Self, InvalidValue> {
        let mut file = Self::new(EntityType::FILE_HASH, hash)?;
        if let Ok(name) = value::free_text(name) {
            file.display = name;
        }
        Ok(file)
    }

    /// Person or company. Same name with another identity is another entity.
    pub fn named(kind: EntityType, name: &str, identity: Identity<'_>) -> Result<Self, InvalidValue> {
        if !kind.needs_identity() {
            return Err(InvalidValue);
        }
        let display = value::free_text(name)?;
        let value = match identity {
            Identity::Official { register, number } => {
                let register = value::free_text(register)?.to_lowercase();
                let number: String = number.split_whitespace().collect();
                if register.starts_with('?') {
                    return Err(InvalidValue); // "?" marks names without a number, see below
                }
                let number = value::free_text(&number)?;
                if register.ends_with("_exact") {
                    format!("{register}:{number}")
                } else {
                    format!("{register}:{}", number.to_uppercase())
                }
            }
            Identity::Within(scope) => format!("?{}:{}", value::free_text(scope)?, crate::fold(&display)),
        };
        Ok(Self {
            kind,
            value,
            display,
            wildcard: false,
        })
    }

    /// Restores an entity from a case file. Validates again, since the file is untrusted.
    pub fn stored(kind: EntityType, value: &str, display: &str) -> Result<Self, InvalidValue> {
        let same = |e: &Self| e.value == value;
        if kind == EntityType::FILE_HASH {
            return Self::file(value, display).ok().filter(same).ok_or(InvalidValue);
        }
        if !kind.needs_identity() {
            return Self::new(kind, value).ok().filter(same).ok_or(InvalidValue);
        }
        if let Some(rest) = value.strip_prefix('?') {
            let scope = rest
                .strip_suffix(&crate::fold(display))
                .and_then(|s| s.strip_suffix(':'))
                .ok_or(InvalidValue)?;
            return Self::named(kind, display, Identity::Within(scope))
                .ok()
                .filter(same)
                .ok_or(InvalidValue);
        }
        // Both parts may contain colons, but any valid split gives the same entity.
        value
            .match_indices(':')
            .find_map(|(i, _)| {
                let (register, number) = (&value[..i], &value[i + 1..]);
                Self::named(kind.clone(), display, Identity::Official { register, number })
                    .ok()
                    .filter(same)
            })
            .ok_or(InvalidValue)
    }

    #[must_use]
    pub const fn kind(&self) -> &EntityType {
        &self.kind
    }

    /// Canonical value, unique per type.
    #[must_use]
    pub fn value(&self) -> &str {
        &self.value
    }

    /// Display form, e.g. Unicode for domains. Show [`Entity::value`] next to it if they differ, because of
    /// homographs.
    #[must_use]
    pub fn display(&self) -> &str {
        &self.display
    }

    /// Entered as a wildcard like `*.example.com`.
    #[must_use]
    pub const fn is_wildcard(&self) -> bool {
        self.wildcard
    }

    /// Derived entities, e.g. the host of a URL or email.
    #[must_use]
    pub fn derived(&self) -> Option<(&'static str, Self)> {
        let host = if self.kind == EntityType::EMAIL {
            self.value.rsplit_once('@')?.1.to_owned()
        } else if self.kind == EntityType::URL {
            url::Url::parse(&self.value)
                .ok()?
                .host_str()?
                .trim_matches(['[', ']'])
                .to_owned()
        } else {
            return None;
        };
        let entity = Self::new(EntityType::IP, &host)
            .or_else(|_| Self::new(EntityType::DOMAIN, &host))
            .ok()?;
        Some((
            if self.kind == EntityType::EMAIL {
                "email_domain"
            } else {
                "url_host"
            },
            entity,
        ))
    }
}
