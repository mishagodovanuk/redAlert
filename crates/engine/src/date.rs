//! Date parsing for source replies, imports and manual input.

use osint_model::{KnownDate, Within};
use serde::Serialize;
use time::{Date, Month, Time, UtcDateTime, UtcOffset};

fn number<T: std::str::FromStr>(s: Option<&str>) -> Option<T> {
    s.filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))?
        .parse()
        .ok()
}

/// `+02:00`, `+0200` or `+02` in seconds.
fn offset(s: &str) -> Option<i64> {
    let (sign, rest) = match s.split_at_checked(1)? {
        ("+", r) => (1, r),
        ("-", r) => (-1, r),
        _ => return None,
    };
    let digits: String = rest.chars().filter(|c| *c != ':').collect();
    let hours: i8 = number(digits.get(..2))?;
    let minutes: i8 = if digits.len() == 2 {
        0
    } else {
        number(digits.get(2..))?
    };
    let offset = UtcOffset::from_hms(hours, minutes, 0).ok()?;
    Some(sign * i64::from(offset.whole_seconds()))
}

/// Parses a date to Unix ms. Dates start at midnight, and times without a zone are read as UTC.
///
/// Accepts ISO 8601 (`2026-12-29`, `2026-12-29T10:00:00.5+02:00`), Unix seconds or milliseconds, and
/// `YYYYMMDDhhmmss` as used by web archives.
#[must_use]
pub fn moment(text: &str) -> Option<i64> {
    let s = text.trim();
    if s.bytes().all(|b| b.is_ascii_digit()) {
        return match s.len() {
            9..=10 => s.parse::<i64>().ok()?.checked_mul(1000),
            12..=13 => s.parse().ok(),
            14 => {
                let two = |at: usize| number(s.get(at..at + 2));
                let month = Month::try_from(two(4)?).ok()?;
                let date = Date::from_calendar_date(number(s.get(..4))?, month, two(6)?).ok()?;
                let clock = Time::from_hms(two(8)?, two(10)?, two(12)?).ok()?;
                UtcDateTime::new(date, clock).unix_timestamp().checked_mul(1000)
            }
            _ => None,
        };
    }
    let day = s.get(..10)?;
    let mut parts = day.split('-');
    let year: i32 = number(parts.next().filter(|y| y.len() == 4))?;
    let month: u8 = number(parts.next())?;
    let date = Date::from_calendar_date(year, Month::try_from(month).ok()?, number(parts.next())?).ok()?;
    if parts.next().is_some() {
        return None;
    }
    let rest = s.get(10..)?;
    let (clock, shift) = if rest.is_empty() {
        (Time::MIDNIGHT, 0)
    } else {
        let rest = rest.strip_prefix(['T', 't', ' '])?;
        let end = rest
            .find(|c: char| !(c.is_ascii_digit() || c == ':' || c == '.'))
            .unwrap_or(rest.len());
        let (clock, zone) = rest.split_at(end);
        let shift = match zone.trim() {
            "" | "Z" | "z" | "UTC" | "GMT" => 0,
            z => offset(z)?,
        };
        let whole = clock.split('.').next()?;
        let mut parts = whole.split(':');
        let (h, m) = (number(parts.next())?, number(parts.next())?);
        let s = parts.next().map_or(Some(0), |s| number(Some(s)))?;
        (Time::from_hms(h, m, s).ok()?, shift)
    };
    (UtcDateTime::new(date, clock).unix_timestamp() - shift).checked_mul(1000)
}

#[must_use]
pub fn day(text: &str) -> Option<String> {
    let t = UtcDateTime::from_unix_timestamp(moment(text)?.div_euclid(1000)).ok()?;
    Some(format!(
        "{:04}-{:02}-{:02}",
        t.year(),
        u8::from(t.month()),
        t.day()
    ))
}

/// Why a text is not a date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum DateFlaw {
    Unreadable,
    /// E.g. `2019-13` or `2019-02-30`.
    NoSuchDate,
    /// Day and month can be swapped, e.g. `03/04/2019`.
    TwoWays,
}

/// Names and abbreviations by month, Ukrainian ones also in the genitive.
const MONTHS: [&[&str]; 12] = [
    &["january", "jan", "січень", "січня", "січ"],
    &["february", "feb", "лютий", "лютого", "лют"],
    &["march", "mar", "березень", "березня", "бер"],
    &["april", "apr", "квітень", "квітня", "квіт"],
    &["may", "травень", "травня", "трав"],
    &["june", "jun", "червень", "червня", "черв"],
    &["july", "jul", "липень", "липня", "лип"],
    &["august", "aug", "серпень", "серпня", "серп"],
    &["september", "sep", "sept", "вересень", "вересня", "вер"],
    &["october", "oct", "жовтень", "жовтня", "жовт"],
    &["november", "nov", "листопад", "листопада", "лист"],
    &["december", "dec", "грудень", "грудня", "груд"],
];

enum Part {
    Year(i32),
    /// Day or month.
    Number(u8),
    Month(u8),
}

fn part(text: &str) -> Option<Part> {
    if let Some(n) = number::<u16>(Some(text)) {
        return match text.len() {
            1 | 2 => u8::try_from(n).ok().map(Part::Number),
            4 if n >= 1000 => Some(Part::Year(n.into())),
            _ => None,
        };
    }
    let word = text.to_lowercase();
    let at = MONTHS.iter().position(|m| m.contains(&word.as_str()))?;
    u8::try_from(at + 1).ok().map(Part::Month)
}

/// Parses a date written by a person or register: a day, a month or a year.
///
/// `2019`, `2019-03`, `March 2019`, `03/2019`, `12 March 2019` and everything [`moment`] accepts except
/// timestamps without separators, which could be any number.
pub fn read(text: &str) -> Result<KnownDate, DateFlaw> {
    use Part::{Month as Named, Number, Year};
    let s = text.trim();
    if s.len() > 40 || s.starts_with('-') {
        return Err(DateFlaw::Unreadable);
    }
    if !s.bytes().all(|b| b.is_ascii_digit())
        && let Some(at) = moment(s)
    {
        return Ok(KnownDate::exact(at));
    }
    let words = s.split(|c: char| c.is_whitespace() || matches!(c, '.' | '/' | '-' | ','));
    let parts: Option<Vec<Part>> = words
        .filter(|w| !matches!(*w, "" | "р" | "року"))
        .map(part)
        .collect();
    let (year, month, day) = match parts.as_deref() {
        Some([Year(y)]) => (*y, None, None),
        Some([Year(y), Number(m)] | [Number(m) | Named(m), Year(y)]) => (*y, Some(*m), None),
        Some(
            [Year(y), Number(m), Number(d)] | [Number(d), Named(m), Year(y)] | [Named(m), Number(d), Year(y)],
        ) => (*y, Some(*m), Some(*d)),
        Some([Number(a), Number(b), Year(y)]) => match (*a, *b) {
            (1..=12, 1..=12) if a != b => return Err(DateFlaw::TwoWays),
            (m, d @ 13..) => (*y, Some(m), Some(d)),
            (d, m) => (*y, Some(m), Some(d)),
        },
        _ => return Err(DateFlaw::Unreadable),
    };
    let first = Month::try_from(month.unwrap_or(1))
        .and_then(|m| Date::from_calendar_date(year, m, day.unwrap_or(1)))
        .map_err(|_| DateFlaw::NoSuchDate)?;
    Ok(KnownDate {
        at: UtcDateTime::new(first, Time::MIDNIGHT).unix_timestamp() * 1000,
        within: match (month, day) {
            (None, _) => Some(Within::Year),
            (_, None) => Some(Within::Month),
            _ => None,
        },
    })
}

/// Parses a value that is known to be a date, including timestamps.
#[must_use]
pub fn stated(text: &str) -> Option<KnownDate> {
    moment(text).map(KnownDate::exact).or_else(|| read(text).ok())
}

/// `2019`, `2019-03` or `2019-03-12`.
#[must_use]
pub fn written(date: KnownDate) -> Option<String> {
    let t = UtcDateTime::from_unix_timestamp(date.at.div_euclid(1000)).ok()?;
    let (y, m, d) = (t.year(), u8::from(t.month()), t.day());
    Some(match date.within {
        Some(Within::Year) => format!("{y:04}"),
        Some(Within::Month) => format!("{y:04}-{m:02}"),
        None => format!("{y:04}-{m:02}-{d:02}"),
    })
}

/// Properties that hold a date. Only these may be a bare year, which elsewhere can be a port.
const DATES: [&str; 17] = [
    "born",
    "created",
    "died",
    "dissolved",
    "expires",
    "exploited_since",
    "first_seen",
    "founded",
    "gps_time",
    "last_filing",
    "last_reported",
    "last_seen",
    "listed_on",
    "modified",
    "printed",
    "registered",
    "taken",
];

/// Also true for names such as `birth_date` or `Date of birth`.
#[must_use]
pub fn is_date(property: &str) -> bool {
    let name = property.trim().to_lowercase().replace([' ', '-'], "_");
    DATES.contains(&name.as_str()) || name.split('_').any(|w| matches!(w, "date" | "дата"))
}

/// Uniform spelling of a month, year or day with a month name. `None` if it can stay as it is.
#[must_use]
pub fn tidied(property: &str, value: &str) -> Option<String> {
    if !is_date(property) || moment(value).is_some() {
        return None;
    }
    written(read(value).ok()?).filter(|d| d != value)
}

/// Result of [`look`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "is", rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum DateRead {
    Date {
        /// First and last possible moment, Unix ms. Equal if the day is known.
        at: i64,
        last: i64,
        within: Option<Within>,
    },
    Flaw {
        flaw: DateFlaw,
    },
    /// The property doesn't hold dates.
    Text,
}

/// Explains how a text would be read, for input fields. `property` is set for the value of a property.
#[must_use]
pub fn look(text: &str, property: Option<&str>) -> DateRead {
    if property.is_some_and(|p| !is_date(p)) {
        return DateRead::Text;
    }
    match read(text) {
        Ok(d) => DateRead::Date {
            at: d.at,
            last: d.last(),
            within: d.within,
        },
        Err(flaw) => DateRead::Flaw { flaw },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use osint_model::Period;
    use proptest::prelude::*;

    #[test]
    fn known_moments_are_read() {
        for (text, ms) in [
            ("1970-01-01", 0),
            ("1995-08-14T04:00:00Z", 808_372_800_000),
            ("1995-08-14T06:00:00+02:00", 808_372_800_000),
            ("1995-08-13T23:30:00-0430", 808_372_800_000),
            ("1995-08-14T04:00:00", 808_372_800_000),
            ("1995-08-14 04:00:00.123 UTC", 808_372_800_000),
            ("808372800", 808_372_800_000),
            ("19950814040000", 808_372_800_000),
            ("808372800000", 808_372_800_000),
            ("1960-01-01", -315_619_200_000),
        ] {
            assert_eq!(moment(text), Some(ms), "{text}");
        }
        for bad in [
            "",
            "soon",
            "2026",
            "2026-13-01",
            "2026-02-30",
            "2026-12-29T25:00:00Z",
            "2026-12-29X",
            "20261329100000",
            "20261229250000",
            "29.12.2026",
        ] {
            assert_eq!(moment(bad), None, "{bad}");
        }
        assert_eq!(day("1995-08-14T04:00:00Z").as_deref(), Some("1995-08-14"));
    }

    #[test]
    fn months_and_years_keep_their_precision() {
        for (text, expected) in [
            ("2019", "2019"),
            ("2019 р.", "2019"),
            ("2019-03", "2019-03"),
            ("03/2019", "2019-03"),
            ("03.2019", "2019-03"),
            (" March 2019 ", "2019-03"),
            ("Sept. 2019", "2019-09"),
            ("березень 2019", "2019-03"),
            ("Березня 2019 року", "2019-03"),
            ("12 March 2019", "2019-03-12"),
            ("March 12, 2019", "2019-03-12"),
            ("12 березня 2019", "2019-03-12"),
            ("2019-03-12", "2019-03-12"),
            ("29.12.2026", "2026-12-29"),
            ("12/29/2026", "2026-12-29"),
            ("04/04/2019", "2019-04-04"),
            ("2024-02-29", "2024-02-29"),
        ] {
            assert_eq!(
                read(text).ok().and_then(written).as_deref(),
                Some(expected),
                "{text}"
            );
        }
        for (text, flaw) in [
            ("", DateFlaw::Unreadable),
            ("about 1971", DateFlaw::Unreadable),
            ("1794441600", DateFlaw::Unreadable),
            ("-2019", DateFlaw::Unreadable),
            ("0000", DateFlaw::Unreadable),
            ("192.0.2.1", DateFlaw::Unreadable),
            ("2019-13", DateFlaw::NoSuchDate),
            ("2019-00", DateFlaw::NoSuchDate),
            ("2019-02-30", DateFlaw::NoSuchDate),
            ("31.02.2019", DateFlaw::NoSuchDate),
            ("45/45/2019", DateFlaw::NoSuchDate),
            ("03/04/2019", DateFlaw::TwoWays),
            ("03.04.2019", DateFlaw::TwoWays),
        ] {
            assert_eq!(read(text), Err(flaw), "{text}");
        }
        let day = |text: &str| moment(text).unwrap();
        assert_eq!(read("2019").unwrap().last(), day("2020-01-01") - 1);
        assert_eq!(read("2024-02").unwrap().last(), day("2024-03-01") - 1);
    }

    #[test]
    fn only_some_properties_hold_dates() {
        for (name, yes) in [
            ("born", true),
            ("Born", true),
            ("Date of birth", true),
            ("birth_date", true),
            ("open_port", false),
            ("candidate", false),
            ("founded_in", false),
        ] {
            assert_eq!(is_date(name), yes, "{name}");
        }
        assert_eq!(tidied("born", "March 1971").as_deref(), Some("1971-03"));
        assert_eq!(tidied("born", "1971-03"), None);
        assert_eq!(tidied("registered", "2026-11-12T02:00:00+02:00"), None);
        assert_eq!(tidied("note", "March 1971"), None);
    }

    proptest! {
        #[test]
        fn a_written_date_is_read_back(year in 1000_i32..=9999, month in 1_u8..=12, day in 1_u8..=28, how in 0_usize..3) {
            let all: [Option<Within>; 3] = [Some(Within::Year), Some(Within::Month), None];
            let within = all[how];
            let text = match within {
                Some(Within::Year) => format!("{year}"),
                Some(Within::Month) => format!("{year}-{month:02}"),
                None => format!("{year}-{month:02}-{day:02}"),
            };
            let date = read(&text).unwrap();
            prop_assert_eq!(date.within, within);
            prop_assert!(date.at <= date.last());
            prop_assert_eq!(written(date), Some(text));
            prop_assert!(Period::new(Some(date), Some(date)).is_valid());
        }

        #[test]
        fn hostile_dates_are_read_alike_twice(text in "\\PC{0,40}|[0-9 /.,-]{0,12}|[0-9]{1,4}[-/. ][0-9]{1,4}([-/. ][0-9]{1,4})?") {
            if let Some(date) = stated(&text) && let Some(short) = written(date) {
                let again = stated(&short).unwrap();
                prop_assert_eq!(again.within, date.within);
                prop_assert_eq!(written(again), Some(short));
            }
        }

        #[test]
        fn hostile_dates_do_no_harm(text in "\\PC{0,40}|[0-9T:+.-]{0,30}") {
            if let Some(d) = day(&text) {
                prop_assert_eq!(day(&d), Some(d));
            }
        }
    }
}
