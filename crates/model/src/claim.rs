use crate::{Entity, Share, tidy};
use serde::{Deserialize, Serialize};

/// Ordered from weakest to strongest. A link uses its best claim, a path its weakest link.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Confidence {
    Possible,
    Likely,
    Confirmed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Maker {
    Source,
    User,
    /// Derived locally from the value.
    Derived,
}

/// `CouldNotCheck` must never be presented as "nothing found".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Outcome {
    Found,
    NothingFound,
    PartlyDone,
    CouldNotCheck,
}

/// Why a run failed or is incomplete.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Problem {
    NeedsKey,
    BadKey,
    /// Origin not approved for this key.
    KeyNotApproved,
    /// Local address without approval.
    LocalAddress,
    /// The configured proxy can't handle this request. We never fall back to a direct one.
    NotCovered,
    NotAccepted,
    /// Ambiguous name, the user has to pick a candidate first.
    NeedsChoice,
    /// Phone number without a country code.
    NeedsCountry,
    /// No server found for this value.
    NoServer,
    Refused,
    RateLimited,
    Unavailable,
    TimedOut,
    /// Reply doesn't match the record.
    BadReply,
    ReplyTooLarge,
    /// The site reports a hit for a random name too, so its answer is worthless.
    FindsAnything,
    /// Not approved, or changed since the approval.
    ScriptNotAllowed,
    /// Could not be started, or crashed.
    ScriptFailed,
    /// The list could not be updated. An older copy was searched.
    OldList,
    ResultLimit,
    Cancelled,
    Interrupted,
    NotSaved,
}

/// Validity period in Unix ms, as opposed to the time of the lookup.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct Period {
    #[serde(default)]
    pub from: Option<i64>,
    #[serde(default)]
    pub to: Option<i64>,
}

impl Period {
    /// False if the period ends before it starts.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.from.zip(self.to).is_none_or(|(a, b)| a <= b)
    }
}

/// Marks shared infrastructure such as CDN or shared hosting addresses, which doesn't connect its users. The
/// value names the kind.
pub const USED_BY_MANY: &str = "used_by_many";
/// Value of [`USED_BY_MANY`] for anything else.
pub const NOT_USED_BY_MANY: &str = "no";

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Property {
    /// E.g. `registrar`.
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Found {
    Entity(Entity),
    Property(Entity, Property),
    Link {
        from: Entity,
        to: Entity,
        /// E.g. `resolves_to`.
        relation: String,
        /// Ownership share, if known.
        share: Option<Share>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Finding {
    pub found: Found,
    pub confidence: Confidence,
    pub period: Period,
    /// Computed locally, not stated by the source.
    pub derived: bool,
    /// Assessment by the source, e.g. a score.
    pub verdict: bool,
}

impl Finding {
    #[must_use]
    pub const fn new(found: Found, confidence: Confidence) -> Self {
        Self {
            found,
            confidence,
            period: Period { from: None, to: None },
            derived: false,
            verdict: false,
        }
    }
}

/// Adds derived findings: the host of a URL or email, and the wildcard flag.
#[must_use]
pub fn with_derived(findings: Vec<Finding>) -> Vec<Finding> {
    let mut extra = Vec::new();
    for f in &findings {
        let entities = match &f.found {
            Found::Entity(e) | Found::Property(e, _) => [Some(e), None],
            Found::Link { from, to, .. } => [Some(from), Some(to)],
        };
        for e in entities.into_iter().flatten() {
            let mut add = |found| {
                let new = Finding {
                    derived: true,
                    ..Finding::new(found, f.confidence)
                };
                if !extra.contains(&new) {
                    extra.push(new);
                }
            };
            if e.is_wildcard() {
                add(Found::Property(
                    e.clone(),
                    Property {
                        name: "wildcard".to_owned(),
                        value: "yes".to_owned(),
                    },
                ));
            }
            if let Some((relation, to)) = e.derived() {
                add(Found::Link {
                    from: e.clone(),
                    to,
                    relation: relation.to_owned(),
                    share: None,
                });
            }
        }
    }
    let mut all = findings;
    all.extend(extra);
    all
}

impl Property {
    /// `None` if name or value is empty after trimming.
    #[must_use]
    pub fn new(name: &str, value: &str) -> Option<Self> {
        let (name, value) = (tidy(name), tidy(value));
        (!name.is_empty() && !value.is_empty()).then_some(Self { name, value })
    }
}
