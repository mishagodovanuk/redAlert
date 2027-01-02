//! Dated claims for the timeline.

use crate::{Case, CaseError, date};
use osint_model::{ClaimId, EntityId, KnownDate, LinkId, Period};
use serde::Serialize;

/// Properties whose value is an end date. Any other date is a start.
const ENDS: [&str; 3] = ["expires", "last_seen", "last_reported"];

/// Dated claim about an entity or link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Dated {
    pub id: ClaimId,
    pub entity: Option<EntityId>,
    pub link: Option<LinkId>,
    /// `None` for the existence of the entity or link.
    pub property: Option<String>,
    pub value: Option<String>,
    /// At least one end is set.
    pub period: Period,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Timeline {
    /// Can be shorter than the limit even if there are more pages.
    pub items: Vec<Dated>,
    /// Cursor, `None` at the end.
    pub next: Option<ClaimId>,
}

/// Dated claims after the cursor.
///
/// Many sources give dates as plain values, e.g. a registration day. Those are parsed, but an explicit period
/// wins.
pub fn timeline(case: &dyn Case, after: Option<ClaimId>, limit: u32) -> Result<Timeline, CaseError> {
    let found = case.dated(after, limit)?;
    let full = usize::try_from(limit).is_ok_and(|n| n > 0 && found.len() >= n);
    let next = found.last().filter(|_| full).map(|d| d.id);
    let items = found
        .into_iter()
        .filter_map(|mut d| {
            if d.period == Period::default() {
                d.period = written(d.property.as_deref()?, d.value.as_deref()?)?;
            }
            Some(d)
        })
        .collect();
    Ok(Timeline { items, next })
}

/// Period from a date value. Whole dates count in any property, months and years only in those that hold
/// dates: a port can look like a year.
fn written(property: &str, value: &str) -> Option<Period> {
    let whole = || date::moment(value).filter(|_| value.trim().get(4..5) == Some("-"));
    let at = match whole() {
        Some(at) => KnownDate::exact(at),
        None if date::is_date(property) => date::read(value).ok()?,
        None => return None,
    };
    let end = ENDS.contains(&property.to_lowercase().replace(' ', "_").as_str());
    Some(if end {
        Period::new(None, Some(at))
    } else {
        Period::new(Some(at), None)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use osint_model::Within;

    #[test]
    fn months_and_years_are_dates_only_where_dates_belong() {
        let at = Some(1_794_441_600_000);
        let since = Some(Period {
            from: at,
            ..Period::default()
        });
        let until = Some(Period {
            to: at,
            ..Period::default()
        });
        let november = Some(Period {
            from: Some(1_793_491_200_000),
            from_within: Some(Within::Month),
            ..Period::default()
        });
        let year = Some(Period {
            to: Some(1_798_761_599_999),
            to_within: Some(Within::Year),
            ..Period::default()
        });
        for (property, value, expected) in [
            ("registered", "2026-11-12", since),
            ("registered", " 2026-11-12T02:00:00+02:00 ", since),
            ("expires", "2026-11-12", until),
            ("last_seen", "2026-11-12", until),
            ("open_port", "2015", None),
            ("serial", "20261112000000", None),
            ("serial", "1794441600", None),
            ("registered", "2026-11", november),
            ("Registered", "November 2026", november),
            ("expires", "2026", year),
            ("batch", "2026-11", None),
            ("registered", "03/04/2026", None),
            ("registered", "2026-13-01", None),
            ("txt", "2026-11-12 is not a time", None),
            ("txt", "", None),
            ("txt", "дата-", None),
        ] {
            assert_eq!(written(property, value), expected, "{property} {value}");
        }
    }
}
