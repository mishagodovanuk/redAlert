use serde::{Deserialize, Serialize, de};
use std::fmt;

/// Link property with the ownership share.
pub const SHARE: &str = "share";

/// Ownership share in percent, exact or as a range.
///
/// Registers often publish ranges such as "more than 25% up to 50%". They are kept as ranges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, type = "string"))]
pub struct Share {
    // In 1/10000 percent, for exact comparison.
    least: u32,
    most: u32,
}

const UNIT: u32 = 10_000;
const WHOLE: u32 = 100 * UNIT;

/// Accepts a dot or comma. Rounds to four decimals.
fn percent(text: &str) -> Option<u32> {
    let (whole, part) = text.split_once(['.', ',']).unwrap_or((text, ""));
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if whole.is_empty() || !digits(whole) || !digits(part) || text.len() > 40 {
        return None;
    }
    let whole: u32 = whole.parse().ok().filter(|w| *w <= 100)?;
    let place = |i: usize| part.as_bytes().get(i).map_or(0, |b| u32::from(b - b'0'));
    let part = (0..4).fold(0, |n, i| n * 10 + place(i)) + u32::from(place(4) >= 5);
    Some(whole * UNIT + part).filter(|n| *n <= WHOLE)
}

impl Share {
    /// Parses `25`, `12.5%`, `25-50`, `> 25%` or `< 5`. `None` for zero or anything else.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let plain: String = text
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '%')
            .map(|c| if c == '\u{2013}' { '-' } else { c })
            .collect();
        let (least, most) = if let Some(n) = plain.strip_prefix(['>', '\u{2265}']) {
            (percent(n)?, WHOLE)
        } else if let Some(n) = plain.strip_prefix(['<', '\u{2264}']) {
            (0, percent(n)?)
        } else if let Some((a, b)) = plain.split_once('-') {
            (percent(a)?, percent(b)?)
        } else {
            let n = percent(&plain)?;
            (n, n)
        };
        (least <= most && most > 0).then_some(Self { least, most })
    }
}

/// Canonical form: `12.5` or `25-50`.
impl fmt::Display for Share {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let number = |f: &mut fmt::Formatter<'_>, n: u32| {
            let part = format!("{:04}", n % UNIT);
            let part = part.trim_end_matches('0');
            write!(f, "{}", n / UNIT)?;
            if part.is_empty() {
                Ok(())
            } else {
                write!(f, ".{part}")
            }
        };
        number(f, self.least)?;
        if self.most != self.least {
            f.write_str("-")?;
            number(f, self.most)?;
        }
        Ok(())
    }
}

impl Serialize for Share {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Share {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        Self::parse(&text).ok_or_else(|| de::Error::custom("not a share in percent"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_share_is_a_number_or_a_range() {
        for (text, expected) in [
            ("25", Some("25")),
            (" 12,50 % ", Some("12.5")),
            ("60.000000", Some("60")),
            ("2.96", Some("2.96")),
            ("33.33336", Some("33.3334")),
            ("99.99999", Some("100")),
            ("25-50", Some("25-50")),
            ("25 % \u{2013} 50 %", Some("25-50")),
            ("> 25%", Some("25-100")),
            ("<5", Some("0-5")),
            ("50-50", Some("50")),
            ("0", None),
            ("50-25", None),
            ("100.1", None),
            ("-5", None),
            ("25-50-75", None),
            ("half", None),
            ("1e2", None),
            ("", None),
            ("%", None),
            (".5", None),
        ] {
            let got = Share::parse(text).map(|s| s.to_string());
            assert_eq!(got.as_deref(), expected, "{text}");
        }
    }

    proptest! {
        #[test]
        fn what_is_written_is_read_as_the_same(a in 0..=WHOLE, b in 1..=WHOLE) {
            let share = Share { least: a.min(b), most: a.max(b) };
            prop_assert_eq!(Share::parse(&share.to_string()), Some(share));
        }

        #[test]
        fn no_text_breaks_it(text in "[0-9.,%<>\u{2013} -]{0,12}|\\PC{0,12}") {
            if let Some(share) = Share::parse(&text) {
                prop_assert!(share.least <= share.most && share.most <= WHOLE);
            }
        }
    }
}
