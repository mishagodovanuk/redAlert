//! Domain types, normalisation and claims. No I/O and no dependencies on other workspace crates.

mod claim;
mod detect;
mod entity;
mod language;
mod recipe;
mod records;
mod rule;
mod secret;
mod share;
mod source;
mod text;
mod value;

pub use claim::{
    Confidence, Finding, Found, KnownDate, Maker, NOT_USED_BY_MANY, Outcome, Period, Problem, Property,
    USED_BY_MANY, Within, with_derived,
};
pub use detect::detect;
pub use entity::{Entity, EntityType, Identity, InvalidValue};
pub use language::Language;
pub use recipe::{MOST_ENTITIES, MOST_SOURCES, MOST_STEPS, Recipe, RecipeStep};
pub use records::{
    AskedWith, CaptureId, CaptureRow, CaptureWay, ClaimId, ClaimRow, EntityDetails, EntityId, EntityRow,
    GraphId, GraphRow, LinkId, LinkRow, MergeId, MergeRow, NoteId, NoteRow, RunId, RunRow, Support,
};
pub use rule::{Common, Dates, MOST_DAYS, MOST_THINGS, Rule, When};
pub use secret::{find_secrets, holds_key};
pub use share::{SHARE, Share};
pub use source::{
    Auth, Change, Contact, DnsRules, Flaw, FlawKind, KeyPlace, LimitRules, ListCompare, ListRules, LocalText,
    LookupBy, MappingRule, Meaning, NameMeans, NameRule, OfficialPath, Pages, PagesBy, PercentPath,
    PhoneRules, RECORD_SCHEMA, ReplyFormat, RequestBody, RequestMethod, ResponseRules, SaysRule, ScriptRules,
    ServerLookup, SiteRules, SourceInput, SourceKind, SourcePage, SourceRecord, SourceRequest, TypedValue,
};
pub use text::{clean_text, fold, tidy};
pub use value::coordinates;
