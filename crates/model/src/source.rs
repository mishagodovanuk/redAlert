//! Source records. Default and user sources use the same schema, and every field is editable.

use crate::{Confidence, EntityType};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const RECORD_SCHEMA: u32 = 1;

macro_rules! record {
    ($($(#[$doc:meta])* $name:ident { $($(#[$f:meta])* $field:ident: $t:ty,)* })*) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
        #[serde(deny_unknown_fields)]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
        pub struct $name { $($(#[$f])* pub $field: $t,)* }
    )*};
}
macro_rules! choice {
    ($($(#[$doc:meta])* $name:ident { $($(#[$v:meta])* $variant:ident,)* })*) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
        pub enum $name { $($(#[$v])* $variant,)* }
    )*};
}

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum LocalText {
    One(String),
    /// Keyed by language code (`en`, `uk`).
    PerLanguage(BTreeMap<String, String>),
}

impl Default for LocalText {
    fn default() -> Self {
        Self::One(String::new())
    }
}

impl LocalText {
    /// English, or the first non-empty text.
    #[must_use]
    pub fn any(&self) -> &str {
        let blank = |s: &&String| !s.trim().is_empty();
        match self {
            Self::One(s) => Some(s).filter(blank),
            Self::PerLanguage(m) => m.get("en").filter(blank).or_else(|| m.values().find(blank)),
        }
        .map_or("", String::as_str)
    }
}

choice! {
    SourceKind {
        #[default]
        Http,
        Dns,
        /// Opens a web page, adds no results.
        Link,
        List,
        Site,
        Phone,
        Script,
    }
    ListCompare {
        #[default]
        Name,
        Value,
    }
    NameMeans {
        #[default]
        Name,
        Alias,
        WeakAlias,
    }
    Contact {
        #[default]
        Passive,
        Active,
    }
    RequestMethod {
        #[default]
        Get,
        Post,
    }
    ReplyFormat {
        #[default]
        Json,
        /// List with one item per line.
        JsonLines,
        /// List of rows, keyed by column.
        Csv,
        /// Child elements as lists, attributes as `@name`, text as `#text`.
        Xml,
        /// Same structure as XML.
        Html,
        /// List of lines.
        Text,
    }
    PagesBy {
        /// `{{page}}` is a counter.
        #[default]
        Number,
        /// `{{page}}` is a value from the previous page. Omitted in the first request.
        Cursor,
        Link,
    }
    LookupBy {
        /// Domain suffix, longest match wins.
        #[default]
        DomainSuffix,
        /// CIDR block, smallest match wins.
        IpRange,
        /// Number range, e.g. `64496-64511`.
        NumberRange,
    }
    Meaning {
        #[default]
        Answer,
        NothingFound,
        BadKey,
        RateLimited,
        Unavailable,
        Refused,
    }
    SourcePage {
        #[default]
        Link,
        SignUp,
        Terms,
    }
    KeyPlace {
        #[default]
        Header,
        /// Query parameter. Ends up in URLs, so prefer a header.
        Query,
        /// `Authorization: Bearer ...`
        Bearer,
        /// Basic auth. The key is `name:password` or just the name.
        Basic,
    }
}

/// Value transformation. Deliberately a fixed set and not a language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Change {
    Lowercase,
    Trim,
    /// Removes the trailing dot of an FQDN.
    TrimDot,
    /// Removes a leading `*.`.
    StripWildcard,
    /// Removes a leading `www.`.
    StripWww,
    SplitLines,
    Split(String),
    /// First capture group, or the whole match. Values without a match are dropped.
    Extract(String),
    Replace {
        find: String,
        with: String,
    },
    /// SHA-256 of the text, for APIs that take a hash.
    Sha256,
    /// Normalises to `YYYY-MM-DD`. Anything else is dropped.
    Date,
    Default(String),
}

record! {
    SourceInput {
        types: Vec<EntityType>,
        /// Regex for accepted values. Named groups like `(?P<host>.+)` are available as `{{input.host}}`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pattern: Option<String>,
        #[serde(default, skip_serializing_if = "is_default")]
        change: Vec<Change>,
        /// Regex for the numbers of a register. Others are never sent.
        #[serde(default, skip_serializing_if = "is_default")]
        numbers: BTreeMap<String, String>,
        /// User parameters with defaults, available as `{{param.name}}`.
        #[serde(default, skip_serializing_if = "is_default")]
        params: BTreeMap<String, String>,
    }
    ServerLookup {
        /// Cached for a day.
        url: String,
        rows: String,
        keys: String,
        /// Available as `{{server}}`.
        server: String,
        #[serde(default)]
        by: LookupBy,
    }
    Pages {
        #[serde(default)]
        by: PagesBy,
        #[serde(default = "one", skip_serializing_if = "is_one")]
        start: u32,
        #[serde(default = "one", skip_serializing_if = "is_one")]
        step: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        next: Option<String>,
        /// Maximum number of pages per lookup.
        #[serde(default = "five")]
        most: u32,
    }
    /// Requests run in order and can use values of earlier ones.
    SourceRequest {
        id: String,
        /// All types if empty.
        #[serde(default, skip_serializing_if = "is_default")]
        types: Vec<EntityType>,
        /// Regex condition on the value.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pattern: Option<String>,
        /// Only for entities with a number of this register, e.g. `lei`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        register: Option<String>,
        /// Name search. Returns candidates for the user to pick from.
        #[serde(default, skip_serializing_if = "is_default")]
        choose: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        server_lookup: Option<ServerLookup>,
        #[serde(default, skip_serializing_if = "is_default")]
        method: RequestMethod,
        /// URL template, e.g. with `{{input.value}}`.
        url: String,
        #[serde(default, skip_serializing_if = "is_default")]
        query: BTreeMap<String, String>,
        /// Keys belong in `auth`.
        #[serde(default, skip_serializing_if = "is_default")]
        headers: BTreeMap<String, String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        body: Option<RequestBody>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pages: Option<Pages>,
        /// JSON paths of values for later requests, available as `{{id.name}}`.
        #[serde(default, skip_serializing_if = "is_default")]
        take: BTreeMap<String, String>,
    }
    TypedValue {
        #[serde(rename = "type")]
        kind: EntityType,
        value: String,
    }
    /// How the key is sent. The key itself is never part of the record.
    Auth {
        credential: String,
        #[serde(default)]
        place: KeyPlace,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        /// The source also works without a key.
        #[serde(default, skip_serializing_if = "is_default")]
        optional: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sign_up: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sample: Option<TypedValue>,
    }
    /// Maps a value in the reply to an outcome. Some APIs report errors with status 200.
    SaysRule {
        value: String,
        matches: String,
        #[serde(default)]
        means: Meaning,
    }
    ResponseRules {
        #[serde(default)]
        format: ReplyFormat,
        /// Column names for files without a header row.
        #[serde(default, skip_serializing_if = "is_default")]
        columns: Vec<String>,
        #[serde(default, skip_serializing_if = "is_default")]
        nothing_found: Vec<u16>,
        #[serde(default = "bad_key", skip_serializing_if = "is_bad_key")]
        bad_key: Vec<u16>,
        #[serde(default = "rate_limited", skip_serializing_if = "is_rate_limited")]
        rate_limited: Vec<u16>,
        /// Evaluated in order, first match wins.
        ///
        /// If there are rules but none matches, a 2xx reply counts as unusable. For a 4xx reply they can
        /// explain the error, but never turn it into a success.
        #[serde(default, skip_serializing_if = "is_default")]
        says: Vec<SaysRule>,
    }
    DnsRules {
        /// E.g. `A` and `MX`. Addresses are always looked up as `PTR`.
        records: Vec<String>,
        /// System resolvers if empty.
        #[serde(default, skip_serializing_if = "is_default")]
        servers: Vec<String>,
    }
    NameRule {
        #[serde(default = "whole", skip_serializing_if = "is_whole")]
        each: String,
        value: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        join: Option<String>,
        #[serde(default, skip_serializing_if = "is_default")]
        means: NameMeans,
    }
    /// Search rules for a downloaded list. Paths are relative to the entry.
    ListRules {
        /// Path of the entries, e.g. `list/people/person`. Empty if every row is an entry.
        #[serde(default, skip_serializing_if = "is_default")]
        entries: Vec<String>,
        #[serde(default)]
        compare: ListCompare,
        names: Vec<NameRule>,
        /// Kind of entry. Defaults to the last name in `entries`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        about: Option<String>,
        /// Maps the kind to an entity type. Unlisted kinds are skipped. If empty, every entry fits every
        /// type.
        #[serde(default, skip_serializing_if = "is_default")]
        types: BTreeMap<String, EntityType>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        born: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        country: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dated: Option<String>,
        /// Minimum similarity in percent.
        #[serde(default = "eighty")]
        least: u32,
    }
    /// Detects whether an account exists. Case insensitive.
    SiteRules {
        /// Profile page shown to the user. Must contain the name.
        page: String,
        #[serde(default, skip_serializing_if = "is_default")]
        found_texts: Vec<String>,
        /// Any of these means there is no account.
        #[serde(default, skip_serializing_if = "is_default")]
        missing_texts: Vec<String>,
        /// Any of these means the site blocked us. Common phrases are built in.
        #[serde(default, skip_serializing_if = "is_default")]
        blocked_texts: Vec<String>,
        /// A redirect means there is no account.
        #[serde(default, skip_serializing_if = "is_default")]
        moved_is_missing: bool,
        /// Name known not to exist, to detect sites that confirm everything. Random by default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        nobody: Option<String>,
    }
    PhoneRules {
        /// Default country (ISO code) for numbers without a country code. If unset, only international
        /// numbers are accepted.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        country: Option<String>,
    }
    /// Command of a user script. The value is passed on stdin, never as an argument.
    ScriptRules {
        /// Executable name or path. Relative paths are resolved from the folder.
        program: String,
        #[serde(default, skip_serializing_if = "is_default")]
        arguments: Vec<String>,
        /// Absolute path of the script folder, also the working directory. Any change in it requires a new
        /// approval. Machine specific, so it is never exported.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        folder: Option<String>,
    }
    OfficialPath {
        /// Register, e.g. `lei`. Names ending in `_exact` are case sensitive.
        register: String,
        number: String,
        /// Normalisation, e.g. padding with zeros.
        #[serde(default, skip_serializing_if = "is_default")]
        change: Vec<Change>,
    }
    PercentPath {
        /// JSON path of a percentage: `25`, `12.5%` or `25-50`.
        value: String,
        #[serde(default, skip_serializing_if = "is_default")]
        change: Vec<Change>,
    }
    MappingRule {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        /// Request to read from, all if unset.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        request: Option<String>,
        each: String,
        value: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        join: Option<String>,
        #[serde(default, skip_serializing_if = "is_default")]
        change: Vec<Change>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keep_matching: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        skip_matching: Option<String>,
        #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
        kind: Option<EntityType>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        property: Option<String>,
        /// Start of the link or property: id of an earlier rule on the same rows, or of a whole-reply rule
        /// (`$`) of an earlier request. Defaults to the input.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        /// Assessment by the source, e.g. a score.
        #[serde(default, skip_serializing_if = "is_default")]
        verdict: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        relation: Option<String>,
        #[serde(default, skip_serializing_if = "is_default")]
        reverse: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        official: Option<OfficialPath>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        percent: Option<PercentPath>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        valid_from: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        valid_to: Option<String>,
        #[serde(default = "likely")]
        confidence: Confidence,
    }
    /// Rate limits, counted in requests. Unset means unlimited.
    LimitRules {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        per_second: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        per_minute: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        per_hour: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        per_day: Option<u32>,
        #[serde(default = "one")]
        parallel: u32,
        #[serde(default = "three")]
        retries: u8,
        #[serde(default = "five_hundred")]
        results: u32,
        /// Per request, in seconds.
        #[serde(default = "thirty")]
        timeout_seconds: u32,
        #[serde(default = "ten")]
        largest_reply_mb: u32,
        /// Cache time in hours. 0 disables the cache.
        #[serde(default = "a_day")]
        keep_hours: u32,
    }
    SourceRecord {
        #[serde(default = "schema")]
        schema: u32,
        name: String,
        kind: SourceKind,
        #[serde(default, skip_serializing_if = "is_default")]
        description: LocalText,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon: Option<String>,
        #[serde(default, skip_serializing_if = "is_default")]
        categories: Vec<String>,
        #[serde(default, skip_serializing_if = "is_default")]
        tags: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        website: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        docs: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        terms: Option<String>,
        #[serde(default, skip_serializing_if = "is_default")]
        notes: LocalText,
        #[serde(default)]
        contact: Contact,
        #[serde(default, skip_serializing_if = "is_default")]
        shares: Vec<EntityType>,
        #[serde(default, skip_serializing_if = "is_default")]
        non_commercial: bool,
        /// Original data provider. Sources with the same origin count as one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origin: Option<String>,
        input: SourceInput,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        link: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dns: Option<DnsRules>,
        /// For lists. The only request downloads the file.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        list: Option<ListRules>,
        /// For site checks. The only request fetches the profile.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        site: Option<SiteRules>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phone: Option<PhoneRules>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        script: Option<ScriptRules>,
        #[serde(default, skip_serializing_if = "is_default")]
        requests: Vec<SourceRequest>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        auth: Option<Auth>,
        #[serde(default, skip_serializing_if = "is_default")]
        response: ResponseRules,
        #[serde(default, skip_serializing_if = "is_default")]
        mapping: Vec<MappingRule>,
        #[serde(default)]
        limits: LimitRules,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fallback: Option<String>,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum RequestBody {
    /// JSON body. Placeholders are replaced inside strings.
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    Json(serde_json::Value),
    Form(BTreeMap<String, String>),
    Raw(String),
}

const fn schema() -> u32 {
    RECORD_SCHEMA
}
const fn one() -> u32 {
    1
}
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde calls it with a reference"
)]
const fn is_one(n: &u32) -> bool {
    *n == 1
}
const fn eighty() -> u32 {
    80
}
fn whole() -> String {
    "$".to_owned()
}
fn is_whole(s: &String) -> bool {
    s == "$"
}
const fn five() -> u32 {
    5
}
const fn three() -> u8 {
    3
}
const fn ten() -> u32 {
    10
}
const fn a_day() -> u32 {
    24
}
const fn thirty() -> u32 {
    30
}
const fn five_hundred() -> u32 {
    500
}
const fn likely() -> Confidence {
    Confidence::Likely
}
fn bad_key() -> Vec<u16> {
    vec![401, 403]
}
fn is_bad_key(v: &Vec<u16>) -> bool {
    *v == bad_key()
}
fn rate_limited() -> Vec<u16> {
    vec![429]
}
fn is_rate_limited(v: &Vec<u16>) -> bool {
    *v == rate_limited()
}

impl Default for ResponseRules {
    fn default() -> Self {
        Self {
            format: ReplyFormat::Json,
            columns: Vec::new(),
            nothing_found: Vec::new(),
            bad_key: bad_key(),
            rate_limited: rate_limited(),
            says: Vec::new(),
        }
    }
}

impl Default for LimitRules {
    fn default() -> Self {
        Self {
            per_second: None,
            per_minute: None,
            per_hour: None,
            per_day: None,
            parallel: one(),
            retries: three(),
            results: five_hundred(),
            timeout_seconds: thirty(),
            largest_reply_mb: ten(),
            keep_hours: a_day(),
        }
    }
}

choice! {
    FlawKind {
        #[default]
        Missing,
        BadPath,
        BadPattern,
        BadAddress,
        BadPlaceholder,
        /// The input value is not used anywhere.
        NoValue,
        /// Unknown rule, request or source.
        BadReference,
        BadValue,
        OutOfRange,
        Duplicate,
        /// Not applicable to this kind.
        NotForThisKind,
        /// Looks like a key. Should be a credential.
        LooksLikeSecret,
        /// Parse error. The field is the position, e.g. `3:7`.
        Unreadable,
        NewerVersion,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Flaw {
    /// Path of the field, e.g. `requests[0].url`.
    pub field: String,
    pub flaw: FlawKind,
}

impl Flaw {
    #[must_use]
    pub fn new(field: impl Into<String>, flaw: FlawKind) -> Self {
        Self {
            field: field.into(),
            flaw,
        }
    }
}
