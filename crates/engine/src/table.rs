//! CSV import and export.

use crate::{Case, CaseData, CaseError, ClaimData, EntityData, RunData, Saved, date};
use csv::{QuoteStyle, ReaderBuilder, WriterBuilder};
use osint_model::{
    Confidence, Entity, EntityId, EntityRow, EntityType, Finding, Found, Identity, KnownDate, Maker, Period,
    Property, RunId, SHARE, Share, Within, detect, tidy, with_derived,
};
use serde::{Deserialize, Serialize};
use std::{
    cell::OnceCell,
    collections::{BTreeMap, HashMap, HashSet},
};

const LARGEST: usize = 32 << 20;
/// The whole table is one undoable step.
const MOST_ROWS: usize = 20_000;
const MOST_COLUMNS: usize = 200;
/// Rows and problems in a preview.
const SHOWN: usize = 8;
const LISTED: usize = 100;
/// Default relation between the two entities of a row.
pub(crate) const RELATED: &str = "related_to";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Separator {
    #[default]
    Comma,
    Semicolon,
    Tab,
}

impl Separator {
    const ALL: [Self; 3] = [Self::Comma, Self::Semicolon, Self::Tab];
    const fn byte(self) -> u8 {
        match self {
            Self::Comma => b',',
            Self::Semicolon => b';',
            Self::Tab => b'\t',
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Table {
    Entities,
    Links,
    Facts,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case", deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Column {
    Skip,
    Value,
    Type,
    /// With register, e.g. `lei:529900`.
    Official,
    /// Linked second entity.
    ToValue,
    ToType,
    ToOfficial,
    Relation,
    /// Percent: a number, a range, or several separated by semicolons.
    Share,
    /// When the row was true: a day, month or year.
    TrueFrom,
    TrueTo,
    Confidence,
    Tags,
    Note,
    /// Name and value of a property, as in our own table of facts.
    Fact,
    Says,
    Property {
        name: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct TablePlan {
    pub separator: Separator,
    pub header: bool,
    /// By position. Missing ones are ignored.
    pub columns: Vec<Column>,
    /// Used if no column has the type. Detected from the value if both are missing.
    #[serde(rename = "type")]
    pub kind: Option<EntityType>,
    pub to_type: Option<EntityType>,
    /// Used if no column has the relation.
    pub relation: Option<String>,
    /// Used if no column has the confidence.
    pub confidence: Confidence,
    pub tag: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum RowFlaw {
    NoValue,
    BadValue,
    BadType,
    /// No register given, or the type has no official numbers.
    BadOfficial,
    BadConfidence,
    /// Not a percentage or range.
    BadShare,
    /// Unreadable, ambiguous or the end is before the start.
    BadDate,
    SameEnds,
    TooLong,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct BadRow {
    /// Starts at 1.
    pub line: u32,
    pub flaw: RowFlaw,
    pub text: String,
}

/// Import preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TablePreview {
    /// The given plan, or a guessed one.
    pub plan: TablePlan,
    /// Empty strings if there is no header row.
    pub names: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub total: u32,
    pub entities: BTreeMap<EntityType, u32>,
    pub links: u32,
    pub bad: u32,
    pub bad_rows: Vec<BadRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TableSaved {
    pub saved: Saved,
    pub bad: u32,
}

/// Parsed row. Tags and note belong to the first entity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub findings: Vec<Finding>,
    pub tags: Vec<String>,
    pub note: Option<String>,
    pub common_tag: Option<String>,
}

// ---- Cells

/// Cells a spreadsheet could interpret as a formula (CSV injection).
fn risky(cell: &str) -> bool {
    cell.trim_start_matches('\'').starts_with([
        '=', '+', '-', '@', '\t', '\r', '\n', '\u{ff1d}', '\u{ff0b}', '\u{ff0d}', '\u{ff20}',
    ])
}

/// Escapes formulas. Reversed by [`plain`].
fn safe(cell: &str) -> String {
    if risky(cell) {
        format!("'{cell}")
    } else {
        cell.to_owned()
    }
}

fn plain(cell: &str) -> &str {
    cell.strip_prefix('\'').filter(|c| risky(c)).unwrap_or(cell)
}

struct Row {
    line: u32,
    cells: Vec<String>,
}

fn read(text: &str, separator: Separator, most: usize) -> Result<Vec<Row>, CaseError> {
    let mut reader = ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(separator.byte())
        .from_reader(text.as_bytes());
    let mut rows = Vec::new();
    for record in reader.records() {
        // Valid UTF-8 and flexible row lengths, so nothing else can fail.
        let record = record.map_err(|e| CaseError::Storage(Box::new(e)))?;
        if record.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        if rows.len() == most {
            return Err(CaseError::TooLarge);
        }
        rows.push(Row {
            line: record
                .position()
                .and_then(|p| u32::try_from(p.line()).ok())
                .unwrap_or(0),
            cells: record
                .iter()
                .take(MOST_COLUMNS)
                .map(|c| plain(c).to_owned())
                .collect(),
        });
    }
    Ok(rows)
}

// ---- Guessing the layout

/// Separator that gives the most columns with a consistent count.
fn guess_separator(start: &str) -> Separator {
    let score = |s: Separator| {
        let mut reader = ReaderBuilder::new()
            .has_headers(false)
            .flexible(true)
            .delimiter(s.byte())
            .from_reader(start.as_bytes());
        let widths: Vec<usize> = reader.records().take(20).flatten().map(|r| r.len()).collect();
        let first = widths.first().copied().unwrap_or(0);
        let even = widths.iter().filter(|w| **w == first).count();
        (first > 1).then_some(even * 100 / widths.len().max(1) * 1000 + first)
    };
    let mut best = (0, Separator::Comma);
    for s in Separator::ALL {
        if let Some(n) = score(s).filter(|n| *n > best.0) {
            best = (n, s);
        }
    }
    best.1
}

/// Recognises our own headers and common synonyms.
fn by_name(name: &str) -> Option<Column> {
    Some(
        match name.trim().to_lowercase().replace([' ', '-'], "_").as_str() {
            "type" | "entity_type" | "from_type" => Column::Type,
            "value" | "entity" | "from" | "source" => Column::Value,
            "official" | "from_official" => Column::Official,
            "to" | "target" => Column::ToValue,
            "to_type" | "target_type" => Column::ToType,
            "to_official" => Column::ToOfficial,
            "relation" | "relationship" => Column::Relation,
            "share" => Column::Share,
            "true_from" | "valid_from" => Column::TrueFrom,
            "true_to" | "valid_to" => Column::TrueTo,
            "property" => Column::Fact,
            "says" => Column::Says,
            "confidence" => Column::Confidence,
            "tags" | "tag" => Column::Tags,
            "notes" | "note" => Column::Note,
            "name" | "sources" | "source_name" | "origin" | "learned_at" | "verdict" | "page" => Column::Skip,
            _ => return None,
        },
    )
}

/// Types that are unambiguous from the value.
pub(crate) fn telling(cell: &str) -> bool {
    use EntityType as T;
    detect(cell).first().is_some_and(|t| {
        [
            T::DOMAIN,
            T::IP,
            T::ASN,
            T::NETBLOCK,
            T::URL,
            T::EMAIL,
            T::FILE_HASH,
            T::VULNERABILITY,
            T::PHONE,
        ]
        .contains(t)
    })
}

fn guess(rows: &[Row], separator: Separator) -> TablePlan {
    let width = rows.iter().take(50).map(|r| r.cells.len()).max().unwrap_or(0);
    let first = rows.first().map_or(&[][..], |r| &r.cells[..]);
    let named = first
        .iter()
        .filter(|c| by_name(c).is_some_and(|c| c != Column::Skip))
        .count();
    let header = named >= 2
        || (rows.len() > 1
            && !first.iter().any(|c| telling(c))
            && (named == 1
                || rows[1..]
                    .iter()
                    .take(20)
                    .any(|r| r.cells.iter().any(|c| telling(c)))));
    let data = || rows.iter().skip(usize::from(header)).take(50);
    let mut columns: Vec<Column> = (0..width)
        .map(|i| {
            let name = first
                .get(i)
                .filter(|_| header)
                .map(|n| tidy(n))
                .unwrap_or_default();
            by_name(&name).filter(|_| header).unwrap_or(if name.is_empty() {
                Column::Skip
            } else {
                Column::Property { name }
            })
        })
        .collect();
    // Each role only once, first match wins.
    for i in 0..width {
        let twice = !matches!(columns[i], Column::Skip | Column::Property { .. })
            && columns[..i].contains(&columns[i]);
        if twice {
            columns[i] = Column::Skip;
        }
    }
    // Name and value of a property only work together.
    for (one, other) in [(Column::Fact, Column::Says), (Column::Says, Column::Fact)] {
        if !columns.contains(&other)
            && let Some(i) = columns.iter().position(|c| *c == one)
        {
            columns[i] = Column::Property {
                name: first.get(i).map(|n| tidy(n)).unwrap_or_default(),
            };
        }
    }
    // A share needs a second entity.
    if !columns.contains(&Column::ToValue)
        && let Some(i) = columns.iter().position(|c| *c == Column::Share)
    {
        columns[i] = Column::Property {
            name: SHARE.to_owned(),
        };
    }
    if !columns.contains(&Column::Value) {
        let score = |i: usize| {
            data()
                .filter(|r| r.cells.get(i).is_some_and(|c| telling(c)))
                .count()
        };
        let free = |i: &usize| matches!(columns[*i], Column::Skip | Column::Property { .. });
        // First of the best. If all columns have a role already, one still has to be the value.
        let best = |among: &mut dyn Iterator<Item = usize>| among.max_by_key(|i| score(*i));
        let best = best(&mut (0..width).filter(free).rev()).or_else(|| best(&mut (0..width).rev()));
        if let Some(best) = best {
            columns[best] = Column::Value;
        }
    }
    TablePlan {
        separator,
        header,
        columns,
        kind: None,
        to_type: None,
        relation: None,
        // Imported data is unverified.
        confidence: Confidence::Possible,
        tag: None,
    }
}

// ---- Rows to findings

/// Type by name or common synonym.
pub(crate) fn type_named(word: &str) -> Option<EntityType> {
    use EntityType as T;
    let word = word.trim().to_lowercase().replace([' ', '-'], "_");
    let word = word.rsplit('.').next().unwrap_or_default();
    if let Some(t) = T::BUILT_IN.iter().find(|t| t.as_str() == word) {
        return Some(t.clone());
    }
    Some(match word {
        "dnsname" | "dns_name" | "hostname" | "host" | "website" | "mxrecord" | "nsrecord" => T::DOMAIN,
        "ip_address" | "ipv4" | "ipv6" | "ipv4address" | "ipv6address" => T::IP,
        "as" | "autonomous_system" => T::ASN,
        "emailaddress" | "email_address" | "e_mail" => T::EMAIL,
        "phonenumber" | "phone_number" => T::PHONE,
        "organization" | "organisation" => T::COMPANY,
        "alias" | "nickname" => T::USERNAME,
        "hash" | "md5" | "sha1" | "sha256" => T::FILE_HASH,
        "cve" => T::VULNERABILITY,
        "link" | "web_address" => T::URL,
        _ => return None,
    })
}

struct Places<'a> {
    plan: &'a TablePlan,
    case: Option<&'a dyn Case>,
    /// Loaded lazily, only for unknown type names.
    known: OnceCell<HashSet<EntityType>>,
    scope: &'a str,
}

struct End<'a> {
    value: &'a str,
    kind: &'a str,
    official: &'a str,
    usual: Option<&'a EntityType>,
}

type Flawed<'a> = (RowFlaw, &'a str);

impl Places<'_> {
    /// Custom type already used in the case.
    fn own_type(&self, word: &str) -> Option<EntityType> {
        let read = || {
            let rows = self.case.and_then(|c| c.entities(None, u32::MAX).ok());
            rows.into_iter().flatten().map(|e| e.kind).collect()
        };
        let known = self.known.get_or_init(read);
        known.iter().find(|t| t.as_str() == word).cloned()
    }

    fn cell<'r>(&self, row: &'r Row, what: &Column) -> &'r str {
        let at = self.plan.columns.iter().position(|c| c == what);
        at.and_then(|i| row.cells.get(i)).map_or("", |c| c.trim())
    }

    fn entity<'r>(&self, end: &End<'r>) -> Result<Entity, Flawed<'r>> {
        let bad = (RowFlaw::BadValue, end.value);
        let kind = match (end.kind, end.usual) {
            ("", Some(usual)) => usual.clone(),
            ("", None) => detect(end.value).into_iter().next().ok_or(bad)?,
            (word, _) => type_named(word)
                .or_else(|| self.own_type(word))
                .ok_or((RowFlaw::BadType, word))?,
        };
        if !kind.needs_identity() {
            if !end.official.is_empty() {
                return Err((RowFlaw::BadOfficial, end.official));
            }
            return Entity::new(kind, end.value).map_err(|_| bad);
        }
        if end.official.is_empty() {
            return Entity::named(kind, end.value, Identity::Within(self.scope)).map_err(|_| bad);
        }
        let wrong = (RowFlaw::BadOfficial, end.official);
        let (register, number) = end.official.split_once(':').ok_or(wrong)?;
        Entity::named(kind, end.value, Identity::Official { register, number }).map_err(|_| wrong)
    }

    fn entry<'r>(&'r self, row: &'r Row) -> Result<Entry, Flawed<'r>> {
        let value = self.cell(row, &Column::Value);
        if tidy(value).is_empty() {
            return Err((RowFlaw::NoValue, ""));
        }
        let long = |s: &str| s.len() > 4096;
        let confidence = match self.cell(row, &Column::Confidence) {
            "" => self.plan.confidence,
            word => match word.to_lowercase().as_str() {
                "possible" => Confidence::Possible,
                "likely" => Confidence::Likely,
                "confirmed" => Confidence::Confirmed,
                _ => return Err((RowFlaw::BadConfidence, word)),
            },
        };
        let end = |what: &Column| match self.cell(row, what) {
            "" => Ok(None),
            cell => date::stated(cell).map(Some).ok_or((RowFlaw::BadDate, cell)),
        };
        let period = Period::new(end(&Column::TrueFrom)?, end(&Column::TrueTo)?);
        if !period.is_valid() {
            return Err((RowFlaw::BadDate, self.cell(row, &Column::TrueTo)));
        }
        let first = self.entity(&End {
            value,
            kind: self.cell(row, &Column::Type),
            official: self.cell(row, &Column::Official),
            usual: self.plan.kind.as_ref(),
        })?;
        let mut findings = vec![Finding::new(Found::Entity(first.clone()), confidence)];
        let named = self
            .plan
            .columns
            .iter()
            .zip(&row.cells)
            .filter_map(|(c, cell)| match c {
                Column::Property { name } => Some((name.as_str(), cell.as_str(), Period::default())),
                _ => None,
            });
        let fact = (
            self.cell(row, &Column::Fact),
            self.cell(row, &Column::Says),
            period,
        );
        for (name, cell, period) in named.chain([fact]) {
            if long(name) || long(cell) {
                return Err((RowFlaw::TooLong, if long(cell) { cell } else { name }));
            }
            if let Some(p) = Property::new(name, cell) {
                findings.push(Finding {
                    period,
                    ..Finding::new(Found::Property(first.clone(), p), confidence)
                });
            }
        }
        let to = self.cell(row, &Column::ToValue);
        if !tidy(to).is_empty() {
            let second = self.entity(&End {
                value: to,
                kind: self.cell(row, &Column::ToType),
                official: self.cell(row, &Column::ToOfficial),
                usual: self.plan.to_type.as_ref(),
            })?;
            if second == first {
                return Err((RowFlaw::SameEnds, to));
            }
            let said = tidy(self.cell(row, &Column::Relation));
            let usual = self.plan.relation.as_deref().map(tidy).unwrap_or_default();
            let relation = [said, usual, RELATED.to_owned()]
                .into_iter()
                .find(|r| !r.is_empty())
                .unwrap_or_default();
            if long(&relation) {
                return Err((RowFlaw::TooLong, self.cell(row, &Column::Relation)));
            }
            let held = self.cell(row, &Column::Share);
            let mut shares = Vec::new();
            for one in held.split(';').filter(|s| !s.trim().is_empty()) {
                shares.push(Some(Share::parse(one).ok_or((RowFlaw::BadShare, held))?));
            }
            if shares.is_empty() {
                shares.push(None);
            }
            findings.extend(shares.into_iter().map(|share| {
                let link = Found::Link {
                    from: first.clone(),
                    to: second.clone(),
                    relation: relation.clone(),
                    share,
                };
                Finding {
                    period,
                    ..Finding::new(link, confidence)
                }
            }));
        }
        let tags = self.cell(row, &Column::Tags);
        let note = self.cell(row, &Column::Note);
        if long(tags) || note.len() > 1 << 20 {
            return Err((RowFlaw::TooLong, if long(tags) { tags } else { note }));
        }
        Ok(Entry {
            findings: with_derived(findings),
            tags: tags
                .split([',', ';'])
                .map(tidy)
                .filter(|t| !t.is_empty())
                .collect(),
            note: (!note.is_empty()).then(|| note.to_owned()),
            common_tag: self.plan.tag.as_deref().map(tidy).filter(|t| !t.is_empty()),
        })
    }
}

/// Needs a value column and no duplicate roles.
fn check(plan: &TablePlan) -> Result<(), CaseError> {
    let twice =
        plan.columns.iter().enumerate().any(|(i, c)| {
            !matches!(c, Column::Skip | Column::Property { .. }) && plan.columns[..i].contains(c)
        });
    let nameless = plan
        .columns
        .iter()
        .any(|c| matches!(c, Column::Property { name } if tidy(name).is_empty() || name.len() > 200));
    let long = |s: &Option<String>| s.as_ref().is_some_and(|s| s.len() > 200);
    if twice
        || nameless
        || long(&plan.tag)
        || long(&plan.relation)
        || plan.columns.len() > MOST_COLUMNS
        || !plan.columns.contains(&Column::Value)
    {
        return Err(CaseError::NotAllowed);
    }
    Ok(())
}

struct ReadTable {
    plan: TablePlan,
    names: Vec<String>,
    rows: Vec<Row>,
    entries: Vec<Entry>,
    bad: Vec<BadRow>,
}

fn read_table(
    case: Option<&dyn Case>,
    text: &str,
    plan: Option<TablePlan>,
    separator: Option<Separator>,
    scope: &str,
) -> Result<ReadTable, CaseError> {
    if text.len() > LARGEST {
        return Err(CaseError::TooLarge);
    }
    let text = text.trim_start_matches('\u{feff}');
    let separator = plan
        .as_ref()
        .map(|p| p.separator)
        .or(separator)
        .unwrap_or_else(|| {
            // A sample is enough for guessing. Cut at a char boundary.
            let end = text.floor_char_boundary(1 << 16);
            guess_separator(&text[..end])
        });
    let mut rows = read(text, separator, MOST_ROWS + 1)?;
    let plan = match plan {
        Some(plan) => {
            check(&plan)?;
            plan
        }
        None => guess(&rows, separator),
    };
    let names = if plan.header && !rows.is_empty() {
        rows.remove(0).cells
    } else {
        Vec::new()
    };
    let places = Places {
        plan: &plan,
        case,
        known: OnceCell::new(),
        scope,
    };
    let (mut entries, mut bad) = (Vec::new(), Vec::new());
    for row in &rows {
        match places.entry(row) {
            Ok(e) => entries.push(e),
            Err((flaw, cell)) => bad.push(BadRow {
                line: row.line,
                flaw,
                text: cell.chars().take(80).collect(),
            }),
        }
    }
    Ok(ReadTable {
        names,
        rows,
        entries,
        bad,
        plan,
    })
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Distinct entities by type and distinct links.
pub(crate) fn totals<'a>(findings: impl Iterator<Item = &'a Finding>) -> (BTreeMap<EntityType, u32>, u32) {
    let (mut entities, mut links) = (HashSet::new(), HashSet::new());
    for f in findings {
        match &f.found {
            Found::Entity(e) | Found::Property(e, _) => {
                entities.insert(e);
            }
            Found::Link {
                from, to, relation, ..
            } => {
                entities.extend([from, to]);
                links.insert((from, to, relation));
            }
        }
    }
    let mut kinds = BTreeMap::new();
    for e in entities {
        *kinds.entry(e.kind().clone()).or_insert(0) += 1;
    }
    (kinds, count(links.len()))
}

/// Previews an import. Without a plan, one is guessed, using `separator` if given. `case` provides its custom
/// types.
pub fn preview_table(
    case: Option<&dyn Case>,
    text: &str,
    plan: Option<TablePlan>,
    separator: Option<Separator>,
) -> Result<TablePreview, CaseError> {
    let mut read = read_table(case, text, plan, separator, "preview")?;
    let (kinds, links) = totals(read.entries.iter().flat_map(|e| &e.findings));
    let width = read.plan.columns.len().max(read.names.len());
    read.names.resize(width, String::new());
    Ok(TablePreview {
        total: count(read.rows.len()),
        rows: read
            .rows
            .into_iter()
            .take(SHOWN)
            .map(|r| r.cells.iter().map(|c| c.chars().take(200).collect()).collect())
            .collect(),
        names: read.names,
        entities: kinds,
        links,
        bad: count(read.bad.len()),
        bad_rows: read.bad.into_iter().take(LISTED).collect(),
        plan: read.plan,
    })
}

/// Imports a table as one undoable step.
pub(crate) fn import_table(
    case: &dyn Case,
    text: &str,
    plan: TablePlan,
    scope: &str,
) -> Result<TableSaved, CaseError> {
    let read = read_table(Some(case), text, Some(plan), None, scope)?;
    Ok(TableSaved {
        saved: case.add_entries(&read.entries)?,
        bad: count(read.bad.len()),
    })
}

// ---- Export

/// Start and end as cells, no more precise than they are known.
fn ends(c: &ClaimData) -> [String; 2] {
    let p = c.period();
    let cell = |at: Option<i64>, within: Option<Within>| match (at, within) {
        (None, _) => String::new(),
        (Some(at), None) => moment(at),
        (Some(at), within) => date::written(KnownDate { at, within }).unwrap_or_default(),
    };
    [cell(p.from, p.from_within), cell(p.to, p.to_within)]
}

/// Timestamp in UTC.
fn moment(ms: i64) -> String {
    let Ok(t) = time::OffsetDateTime::from_unix_timestamp(ms.div_euclid(1000)) else {
        return ms.to_string();
    };
    let (h, m, s) = t.to_hms();
    format!(
        "{:04}-{:02}-{:02}T{h:02}:{m:02}:{s:02}Z",
        t.year(),
        u8::from(t.month()),
        t.day()
    )
}

pub(crate) const fn confidence_word(c: Confidence) -> &'static str {
    match c {
        Confidence::Possible => "possible",
        Confidence::Likely => "likely",
        Confidence::Confirmed => "confirmed",
    }
}

/// Value and official number as separate cells.
pub(crate) fn told(e: &EntityRow) -> (&str, &str) {
    if !e.kind.needs_identity() {
        (&e.value, "")
    } else if e.value.starts_with('?') {
        (&e.display, "")
    } else {
        (&e.display, &e.value)
    }
}

pub(crate) struct Whole<'d> {
    pub sources: HashMap<RunId, &'d RunData>,
    /// Visible entity with everything merged into it.
    pub members: HashMap<EntityId, Vec<&'d EntityData>>,
}

impl<'d> Whole<'d> {
    pub(crate) fn of(data: &'d CaseData) -> Self {
        let kept: HashMap<EntityId, EntityId> = data.merges.iter().map(|m| (m.merged, m.kept)).collect();
        let mut members: HashMap<EntityId, Vec<&EntityData>> = HashMap::new();
        for e in &data.entities {
            let mut root = e.id;
            while let Some(next) = kept.get(&root) {
                root = *next;
            }
            members.entry(root).or_default().push(e);
        }
        Self {
            sources: data.runs.iter().map(|r| (r.id, r)).collect(),
            members,
        }
    }
}

pub(crate) fn sources_of<'d>(
    sources: &HashMap<RunId, &RunData>,
    claims: impl IntoIterator<Item = &'d ClaimData>,
) -> String {
    let mut all: Vec<&str> = Vec::new();
    for c in claims.into_iter().filter(|c| c.confidence.is_some()) {
        let run = c.run.and_then(|r| sources.get(&r));
        let name = run.map_or("user", |r| r.source_name.as_str());
        if !all.contains(&name) {
            all.push(name);
        }
    }
    all.join("; ")
}

fn once(mut all: Vec<&str>) -> String {
    all.sort_unstable();
    all.dedup();
    all.join("; ")
}

pub(crate) fn tags_of(members: &[&EntityData]) -> String {
    once(members.iter().flat_map(|m| &m.tags).map(String::as_str).collect())
}

pub(crate) fn shares_of<'d>(claims: impl IntoIterator<Item = &'d ClaimData>) -> String {
    once(claims.into_iter().filter_map(|c| c.value.as_deref()).collect())
}

pub fn export_table(case: &dyn Case, table: Table, separator: Separator) -> Result<String, CaseError> {
    let failed = |e: csv::Error| CaseError::Storage(Box::new(e));
    let rows = case.entities(None, u32::MAX)?;
    let data = case.contents(true)?;
    let Whole { sources, members } = Whole::of(&data);
    let names = |claims: &mut dyn Iterator<Item = &ClaimData>| sources_of(&sources, claims);
    let by_id: HashMap<EntityId, &EntityRow> = rows.iter().map(|e| (e.id, e)).collect();

    // The BOM makes Excel read UTF-8. All cells are quoted, otherwise a spreadsheet using another separator
    // could find a formula inside a cell.
    let mut out = WriterBuilder::new()
        .delimiter(separator.byte())
        .quote_style(QuoteStyle::Always)
        .from_writer("\u{feff}".as_bytes().to_vec());
    let mut line = |cells: &[&str]| out.write_record(cells.iter().map(|c| safe(c))).map_err(failed);
    match table {
        Table::Entities => {
            line(&[
                "type",
                "value",
                "official",
                "name",
                "confidence",
                "sources",
                "used_by_many",
                "tags",
                "notes",
            ])?;
            for e in &rows {
                let own = members.get(&e.id).map_or(&[][..], Vec::as_slice);
                let notes: Vec<&str> = own
                    .iter()
                    .flat_map(|m| &m.notes)
                    .map(|n| n.text.as_str())
                    .collect();
                let (value, official) = told(e);
                line(&[
                    e.kind.as_str(),
                    value,
                    official,
                    &e.display,
                    confidence_word(e.support.confidence),
                    &names(&mut own.iter().flat_map(|m| &m.claims)),
                    if e.shared { "yes" } else { "" },
                    &tags_of(own),
                    &notes.join("\n\n"),
                ])?;
            }
        }
        Table::Links => {
            let claims: HashMap<_, _> = data.links.iter().map(|l| (l.id, &l.claims)).collect();
            line(&[
                "from_type",
                "from",
                "from_official",
                "relation",
                "to_type",
                "to",
                "to_official",
                "share",
                "confidence",
                "sources",
                "true_from",
                "true_to",
            ])?;
            for l in case.links(None, u32::MAX)? {
                let Some((from, to)) = by_id.get(&l.from).zip(by_id.get(&l.to)) else {
                    continue;
                };
                let ((a, a_official), (b, b_official)) = (told(from), told(to));
                // One row per period.
                let mut said: BTreeMap<Period, Vec<&ClaimData>> = BTreeMap::new();
                for c in claims.get(&l.id).into_iter().copied().flatten() {
                    said.entry(c.period()).or_default().push(c);
                }
                for claims in said.values() {
                    let [since, until] = claims.first().map(|c| ends(c)).unwrap_or_default();
                    line(&[
                        from.kind.as_str(),
                        a,
                        a_official,
                        &l.relation,
                        to.kind.as_str(),
                        b,
                        b_official,
                        &shares_of(claims.iter().copied()),
                        confidence_word(l.support.confidence),
                        &names(&mut claims.iter().copied()),
                        &since,
                        &until,
                    ])?;
                }
            }
        }
        Table::Facts => {
            line(&[
                "type",
                "value",
                "official",
                "property",
                "says",
                "confidence",
                "source",
                "origin",
                "learned_at",
                "true_from",
                "true_to",
                "verdict",
                "page",
            ])?;
            for e in &rows {
                let (value, official) = told(e);
                let own = members.get(&e.id).map_or(&[][..], Vec::as_slice);
                for c in own.iter().flat_map(|m| &m.claims) {
                    let Some((property, says)) = c.property.as_deref().zip(c.value.as_deref()) else {
                        continue;
                    };
                    let run = c.run.and_then(|r| sources.get(&r));
                    let [since, until] = ends(c);
                    line(&[
                        e.kind.as_str(),
                        value,
                        official,
                        property,
                        says,
                        c.confidence.map_or("", confidence_word),
                        match (run, c.maker) {
                            (Some(run), _) => &run.source_name,
                            (None, Maker::Derived) => "derived",
                            (None, _) => "user",
                        },
                        run.and_then(|r| r.origin.as_deref()).unwrap_or_default(),
                        &moment(c.fetched_at),
                        &since,
                        &until,
                        if c.verdict { "yes" } else { "" },
                        run.and_then(|r| r.page.as_deref()).unwrap_or_default(),
                    ])?;
                }
            }
        }
    }
    let bytes = out
        .into_inner()
        .map_err(|e| CaseError::Storage(Box::new(std::io::Error::other(e.to_string()))))?;
    String::from_utf8(bytes).map_err(|e| CaseError::Storage(Box::new(e)))
}

impl CaseData {
    /// Rejects merge cycles and absurdly long chains.
    #[must_use]
    pub fn merges_end(&self) -> bool {
        const LONGEST: usize = 1000;
        let kept: HashMap<EntityId, EntityId> = self.merges.iter().map(|m| (m.merged, m.kept)).collect();
        kept.keys().all(|start| {
            let way = std::iter::successors(Some(start), |id| kept.get(id));
            way.take(LONGEST).count() < LONGEST
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(p: &TablePreview) -> Vec<(&str, u32)> {
        p.entities.iter().map(|(k, n)| (k.as_str(), *n)).collect()
    }

    #[test]
    fn a_plain_list_needs_no_plan() {
        let p = preview_table(None, "example.com\n192.0.2.1\n\nJohn Smith\n", None, None).unwrap();
        assert!(!p.plan.header);
        assert_eq!(p.plan.columns, [Column::Value]);
        assert_eq!((p.total, p.bad), (3, 0));
        assert_eq!(kinds(&p), [("domain", 1), ("ip", 1), ("person", 1)]);
    }

    #[test]
    fn columns_are_found_by_name_or_by_what_is_in_them() {
        let p = preview_table(
            None,
            "Owner;Site;Since\nIvan;a.example.com;2020\nOlha;b.example.com;2021\n",
            None,
            None,
        )
        .unwrap();
        let property = |name: &str| Column::Property {
            name: name.to_owned(),
        };
        assert_eq!(p.plan.separator, Separator::Semicolon);
        assert!(p.plan.header);
        assert_eq!(
            p.plan.columns,
            [property("Owner"), Column::Value, property("Since")]
        );

        let p = preview_table(
            None,
            "\u{feff}from,relation,to\nexample.com,owns,192.0.2.1\n",
            None,
            None,
        )
        .unwrap();
        assert_eq!(p.plan.columns, [Column::Value, Column::Relation, Column::ToValue]);
        assert_eq!((p.links, kinds(&p)), (1, vec![("domain", 1), ("ip", 1)]));
    }

    #[test]
    fn a_table_with_rows_always_gets_a_value() {
        for text in ["to\na.example\n", "to,type\na.example,domain\n"] {
            let p = preview_table(None, text, None, None).unwrap();
            assert_eq!(p.plan.columns[0], Column::Value, "{text}");
            assert_eq!(preview_table(None, text, Some(p.plan.clone()), None).unwrap(), p);
        }
    }

    #[test]
    fn every_bad_row_is_listed_with_its_line() {
        let text = "type,value,to,confidence\ndomain,example.com,,sure\nplanet,Mars,,\nip,300.1.1.1,,\n,,,\n\
            domain,,x,\n\"domain\",\"a\nb\",,\ndomain,example.com,EXAMPLE.com,\ndomain,example.com,,likely\n";
        let p = preview_table(None, text, None, None).unwrap();
        let bad: Vec<_> = p.bad_rows.iter().map(|b| (b.line, b.flaw)).collect();
        assert_eq!(
            bad,
            [
                (2, RowFlaw::BadConfidence),
                (3, RowFlaw::BadType),
                (4, RowFlaw::BadValue),
                (6, RowFlaw::NoValue),
                (7, RowFlaw::BadValue),
                (9, RowFlaw::SameEnds),
            ]
        );
        assert_eq!((p.total, p.bad), (7, 6));
    }

    #[test]
    fn a_share_belongs_to_a_link() {
        let read = |text| preview_table(None, text, None, None).unwrap();
        let p = read(
            "company,to,to type,relation,share\nA,B,company,owned_by,\"12,5 %; 25-50\"\nA,C,company,owned_by,half\n",
        );
        assert!(p.plan.columns.contains(&Column::Share), "{p:?}");
        let bad: Vec<_> = p.bad_rows.iter().map(|b| (b.line, b.flaw)).collect();
        assert_eq!((p.links, bad), (1, vec![(3, RowFlaw::BadShare)]));
        // A share needs a second entity.
        assert!(
            !read("company,share\nA,half\n")
                .plan
                .columns
                .contains(&Column::Share)
        );
    }

    #[test]
    fn a_plan_without_a_value_or_with_two_is_refused() {
        let good = preview_table(None, "a.example\n", None, None).unwrap().plan;
        for columns in [
            vec![Column::Skip],
            vec![Column::Value, Column::Value],
            vec![Column::Value, Column::Property { name: " ".into() }],
        ] {
            let plan = TablePlan {
                columns,
                ..good.clone()
            };
            assert!(matches!(
                preview_table(None, "a.example\n", Some(plan), None),
                Err(CaseError::NotAllowed)
            ));
        }
    }

    #[test]
    fn no_cell_is_a_formula_and_each_can_be_read_back() {
        for cell in [
            "=1+1",
            "+380441234567",
            "-x",
            "@me",
            "'=1",
            "''=1",
            "'tis",
            "plain",
            "",
            "\u{ff1d}1",
            "'",
        ] {
            let written = safe(cell);
            assert!(!written.starts_with(['=', '+', '-', '@', '\u{ff1d}']), "{cell}");
            assert_eq!(plain(&written), cell);
        }
    }

    #[test]
    fn moments_are_readable() {
        assert_eq!(moment(0), "1970-01-01T00:00:00Z");
        assert_eq!(moment(-1), "1969-12-31T23:59:59Z");
        assert_eq!(moment(i64::MAX), i64::MAX.to_string());
    }
}
