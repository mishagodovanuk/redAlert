//! Date parsing for source replies.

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

#[cfg(test)]
mod tests {
    use super::*;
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

    proptest! {
        #[test]
        fn hostile_dates_do_no_harm(text in "\\PC{0,40}|[0-9T:+.-]{0,30}") {
            if let Some(d) = day(&text) {
                prop_assert_eq!(day(&d), Some(d));
            }
        }
    }
}
