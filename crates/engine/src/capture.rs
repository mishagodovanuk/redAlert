//! Page captures: screenshot, text, address, time and a hash over all of it (ADR 0046).

use crate::{CaseError, Engine, page_address};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use osint_model::{CaptureId, CaptureRow, CaptureWay, EntityId, InvalidValue, clean_text, tidy};
use serde::{Deserialize, Serialize};
use std::fmt::Write;
use time::UtcDateTime;

const LARGEST_PICTURE: usize = 20 << 20;
const LONGEST_TEXT: usize = 2 << 20;
const LONGEST_TITLE: usize = 4096;
/// Pixel limit, against decompression bombs.
const MOST_POINTS: u64 = 64 << 20;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct NewCapture {
    pub page: String,
    pub title: String,
    /// PNG or JPEG, Base64.
    pub picture: Option<String>,
    pub text: Option<String>,
}

/// Validated capture with at least a picture or a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureKept {
    /// As normalised by [`page_address`].
    pub page: String,
    pub title: String,
    pub way: CaptureWay,
    /// Unix ms, defaults to now.
    pub at: Option<i64>,
    pub picture: Option<Vec<u8>>,
    pub text: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum PictureFormat {
    Png,
    Jpeg,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct CapturePicture {
    pub format: PictureFormat,
    pub width: u32,
    pub height: u32,
    pub data: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct CaptureContent {
    pub row: CaptureRow,
    /// False if a part no longer matches its hash. Such parts are left out.
    pub unchanged: bool,
    pub picture: Option<CapturePicture>,
    /// Untrusted. Render as text, never as HTML.
    pub text: Option<String>,
    /// The manifest that was hashed, so the hash can be verified outside the app.
    pub proof: String,
}

/// SHA-256 and byte length.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub hash: String,
    pub size: u64,
}

fn number<const N: usize>(bytes: &[u8], at: usize) -> Option<u32> {
    let part: [u8; N] = bytes.get(at..at.checked_add(N)?)?.try_into().ok()?;
    Some(part.iter().fold(0, |n, b| (n << 8) | u32::from(*b)))
}

/// Reads width and height from the SOF marker.
fn jpeg_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2;
    loop {
        if *bytes.get(at)? != 0xFF {
            return None;
        }
        let kind = *bytes.get(at + 1)?;
        match kind {
            // Fill bytes.
            0xFF => at += 1,
            0x01 | 0xD0..=0xD8 => at += 2,
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => {
                return Some((number::<2>(bytes, at + 7)?, number::<2>(bytes, at + 5)?));
            }
            // SOS or EOI before any size.
            0x00 | 0xD9 | 0xDA => return None,
            _ => {
                let length = number::<2>(bytes, at + 2).filter(|n| *n >= 2)?;
                at += 2 + usize::try_from(length).ok()?;
            }
        }
    }
}

#[must_use]
pub fn look_at_picture(bytes: &[u8]) -> Option<(PictureFormat, u32, u32)> {
    let (format, width, height) = if bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR") {
        (
            PictureFormat::Png,
            number::<4>(bytes, 16)?,
            number::<4>(bytes, 20)?,
        )
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        let (width, height) = jpeg_size(bytes)?;
        (PictureFormat::Jpeg, width, height)
    } else {
        return None;
    };
    let points = u64::from(width) * u64::from(height);
    (points > 0 && points <= MOST_POINTS).then_some((format, width, height))
}

#[must_use]
pub fn picture_to_show(bytes: &[u8]) -> Option<CapturePicture> {
    look_at_picture(bytes).map(|(format, width, height)| CapturePicture {
        format,
        width,
        height,
        data: BASE64_STANDARD.encode(bytes),
    })
}

/// Manifest behind the capture hash, one `key: value` per line. Title and address are already tidy, so they
/// can't inject a line.
///
/// Do not change the format: existing hashes depend on it.
#[must_use]
pub fn capture_proof(
    page: &str,
    title: &str,
    at: i64,
    way: CaptureWay,
    picture: Option<&Part>,
    text: Option<&Part>,
) -> String {
    let saved = UtcDateTime::from_unix_timestamp_nanos(i128::from(at) * 1_000_000).map_or_else(
        |_| at.to_string(),
        |t| {
            let (h, m, s, ms) = t.as_hms_milli();
            let month = u8::from(t.month());
            format!(
                "{:04}-{month:02}-{:02}T{h:02}:{m:02}:{s:02}.{ms:03}Z",
                t.year(),
                t.day()
            )
        },
    );
    let way = match way {
        CaptureWay::Hand => "by hand",
        CaptureWay::Browser => "browser add-on",
    };
    let mut out =
        format!("osint-graph capture 1\npage: {page}\ntitle: {title}\nsaved: {saved}\ntaken: {way}\n");
    for (name, part) in [("picture", picture), ("text", text)] {
        let _ = match part {
            Some(Part { hash, size }) => writeln!(out, "{name}: sha256 {hash}, {size} bytes"),
            None => writeln!(out, "{name}: none"),
        };
    }
    out
}

impl NewCapture {
    pub fn check(self, way: CaptureWay) -> Result<CaptureKept, CaseError> {
        let page = page_address(&self.page).ok_or(InvalidValue)?;
        let too_large = |size: usize, most: usize| {
            if size > most {
                Err(CaseError::TooLarge)
            } else {
                Ok(())
            }
        };
        too_large(
            self.picture.as_ref().map_or(0, String::len),
            LARGEST_PICTURE / 3 * 4 + 8,
        )?;
        too_large(self.text.as_ref().map_or(0, String::len), LONGEST_TEXT)?;
        too_large(self.title.len(), LONGEST_TITLE)?;
        let picture = self
            .picture
            .map(|p| BASE64_STANDARD.decode(p).map_err(|_| InvalidValue))
            .transpose()?;
        if let Some(p) = &picture {
            too_large(p.len(), LARGEST_PICTURE)?;
            look_at_picture(p).ok_or(InvalidValue)?;
        }
        let text = self.text.map(|t| clean_text(&t)).filter(|t| !t.is_empty());
        if picture.is_none() && text.is_none() {
            return Err(InvalidValue.into());
        }
        Ok(CaptureKept {
            page,
            title: tidy(&self.title),
            way,
            at: None,
            picture,
            text,
        })
    }
}

impl Engine {
    /// Saves a capture for an entity. No network access.
    pub fn add_capture(
        &self,
        entity: EntityId,
        capture: NewCapture,
        way: CaptureWay,
    ) -> Result<CaptureId, CaseError> {
        let case = self.case()?;
        case.add_capture(entity, &capture.check(way)?)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed test should stop")]

    use super::*;
    use proptest::prelude::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut out = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        out.extend(width.to_be_bytes());
        out.extend(height.to_be_bytes());
        out
    }

    #[test]
    fn only_pictures_of_a_sane_size_are_taken() {
        assert_eq!(look_at_picture(&png(2, 3)), Some((PictureFormat::Png, 2, 3)));
        for bad in [png(0, 3), png(1 << 16, 1 << 16), png(u32::MAX, u32::MAX)] {
            assert_eq!(look_at_picture(&bad), None);
        }
        let jpeg = [
            0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 9, 9, 0xFF, 0xFF, 0xC2, 0, 11, 8, 0, 5, 0, 7,
        ];
        assert_eq!(look_at_picture(&jpeg), Some((PictureFormat::Jpeg, 7, 5)));
        assert_eq!(look_at_picture(b"<svg onload=alert(1)>"), None);
        assert_eq!(look_at_picture(b"GIF89a\x01\0\x01\0"), None);
    }

    #[test]
    fn a_capture_without_anything_or_of_no_page_is_refused() {
        let new = |page: &str, text: Option<&str>, picture: Option<&str>| {
            NewCapture {
                page: page.to_owned(),
                title: " A\ntitle ".to_owned(),
                picture: picture.map(str::to_owned),
                text: text.map(str::to_owned),
            }
            .check(CaptureWay::Hand)
        };
        let page = "https://a.example/x";
        let kept = new(page, Some("one\r\n\u{202E}two  \n\n\n\nthree\0"), None).unwrap();
        assert_eq!(kept.text.as_deref(), Some("one\ntwo\n\nthree"));
        assert_eq!(kept.title, "A title", "it cannot add a line to the proof");
        for bad in [
            new("javascript:alert(1)", Some("x"), None),
            new(page, None, None),
            new(page, Some(" \n"), None),
            new(page, None, Some("***")),
            new(page, None, Some("PHN2Zz4=")),
        ] {
            assert!(matches!(bad, Err(CaseError::InvalidValue(_))));
        }
        let long = "x".repeat(LONGEST_TEXT + 1);
        assert!(matches!(new(page, Some(&long), None), Err(CaseError::TooLarge)));
    }

    #[test]
    fn the_proof_reads_the_same_forever() {
        let part = Part {
            hash: "ab".repeat(32),
            size: 7,
        };
        let proof = capture_proof(
            "https://a.example/",
            "A",
            1_800_000_000_123,
            CaptureWay::Hand,
            Some(&part),
            None,
        );
        let hash = "ab".repeat(32);
        assert_eq!(
            proof,
            format!(
                "osint-graph capture 1\npage: https://a.example/\ntitle: A\nsaved: 2027-01-15T08:00:00.123Z\n\
                 taken: by hand\npicture: sha256 {hash}, 7 bytes\ntext: none\n"
            ),
            "every hash that was ever given out depends on it"
        );
    }

    proptest! {
        #[test]
        fn any_bytes_can_be_looked_at(mut bytes in proptest::collection::vec(any::<u8>(), 0..200), jpeg: bool) {
            if jpeg {
                bytes.splice(0..0, [0xFF, 0xD8, 0xFF]);
            }
            let _ = look_at_picture(&bytes);
        }
    }
}
