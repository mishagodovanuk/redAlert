use crate::{Entity, Share, tidy};
use serde::{Deserialize, Serialize};
use time::{Date, Month, Time, UtcDateTime};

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
    /// Several numbers of the same register are stated, the user has to pick one.
    NeedsNumber,
    /// The number doesn't have the form of its register.
    BadNumber,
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
    /// The name has letters that can't be compared, such as Arabic or Chinese ones.
    NameNotRead,
    ResultLimit,
    Cancelled,
    Interrupted,
    NotSaved,
}

/// Precision of a date whose day is unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Within {
    Month,
    Year,
}

impl Within {
    /// First and last millisecond of the month or year around `at`.
    #[must_use]
    pub fn around(self, at: i64) -> Option<(i64, i64)> {
        let t = UtcDateTime::from_unix_timestamp(at.div_euclid(1000)).ok()?;
        let (from, to) = match self {
            Self::Month => (t.month(), t.month()),
            Self::Year => (Month::January, Month::December),
        };
        let start = |year, month| {
            let first = Date::from_calendar_date(year, month, 1).ok()?;
            Some(UtcDateTime::new(first, Time::MIDNIGHT).unix_timestamp() * 1000)
        };
        let last = Date::from_calendar_date(t.year(), to, to.length(t.year())).ok()?;
        let last = UtcDateTime::new(last, Time::MIDNIGHT).unix_timestamp() * 1000 + 86_399_999;
        Some((start(t.year(), from)?, last))
    }
}

/// Date with its precision. `at` is the first moment of the month or year.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct KnownDate {
    pub at: i64,
    /// `None` if the day is known.
    pub within: Option<Within>,
}

impl KnownDate {
    #[must_use]
    pub const fn exact(at: i64) -> Self {
        Self { at, within: None }
    }

    /// Last possible moment.
    #[must_use]
    pub fn last(self) -> i64 {
        let whole = self.within.and_then(|w| w.around(self.at));
        whole.map_or(self.at, |(_, last)| last)
    }
}

/// Validity period in Unix ms, as opposed to the time of the lookup.
///
/// Ends known only to the month or year are stored as the widest possible range: `from` is the first
/// moment of the unit, `to` the last.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct Period {
    #[serde(default)]
    pub from: Option<i64>,
    #[serde(default)]
    pub to: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_within: Option<Within>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_within: Option<Within>,
}

impl Period {
    #[must_use]
    pub fn new(from: Option<KnownDate>, to: Option<KnownDate>) -> Self {
        Self {
            from: from.map(|d| d.at),
            to: to.map(KnownDate::last),
            from_within: from.and_then(|d| d.within),
            to_within: to.and_then(|d| d.within),
        }
    }

    /// False if the period certainly ends before it starts, or an end doesn't match its precision.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let fits = |at: Option<i64>, within: Option<Within>, pick: fn((i64, i64)) -> i64| match within {
            None => true,
            Some(w) => at.is_some_and(|at| w.around(at).map(pick) == Some(at)),
        };
        fits(self.from, self.from_within, |r| r.0)
            && fits(self.to, self.to_within, |r| r.1)
            && self.from.zip(self.to).is_none_or(|(a, b)| a <= b)
    }

    /// Latest possible start.
    #[must_use]
    pub fn latest_from(&self) -> Option<i64> {
        self.from.map(|at| {
            KnownDate {
                at,
                within: self.from_within,
            }
            .last()
        })
    }

    /// Earliest possible end.
    #[must_use]
    pub fn earliest_to(&self) -> Option<i64> {
        let to = self.to?;
        let whole = self.to_within.and_then(|w| w.around(to));
        Some(whole.map_or(to, |(first, _)| first))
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
            period: Period {
                from: None,
                to: None,
                from_within: None,
                to_within: None,
            },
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
