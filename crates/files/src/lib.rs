//! Metadata extraction for images, PDF and Office files.
//!
//! Input is untrusted. [`read`] executes nothing and limits everything it unpacks. Run it through [`Reader`],
//! which starts a child process running [`serve`].

mod child;
mod graph;
mod image;
mod office;
mod pdf;
mod xml;
mod zip;

pub use child::{ARGUMENT, Reader, serve};
pub use graph::read_graph;
use osint_engine::{Block, Detail, FileDetail, FileNote, FilePart, FileRead, MOST_DETAILS, MOST_PARTS};
use sha2::{Digest, Sha256};

/// Bytes per text. The engine shows less.
const LONGEST: usize = 16 << 10;

/// File type by magic bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Image(&'static str),
    Pdf,
    Zip,
    /// OLE: Office before 2007, or encrypted newer files.
    OldOffice,
}

fn kind(b: &[u8]) -> Option<Kind> {
    let brand = || b.get(8..12).filter(|_| b.get(4..8) == Some(b"ftyp"));
    Some(match b {
        [0xff, 0xd8, 0xff, ..] => Kind::Image("image/jpeg"),
        [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, ..] => Kind::Image("image/png"),
        [b'I', b'I', 42, 0, ..] | [b'M', b'M', 0, 42, ..] => Kind::Image("image/tiff"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Kind::Image("image/webp"),
        [b'P', b'K', 3, 4, ..] => Kind::Zip,
        [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1, ..] => Kind::OldOffice,
        _ if matches!(
            brand(),
            Some(b"heic" | b"heix" | b"mif1" | b"msf1" | b"heim" | b"heis")
        ) =>
        {
            Kind::Image("image/heic")
        }
        _ if brand() == Some(b"avif") => Kind::Image("image/avif"),
        // Some writers put a few bytes before the header.
        _ if find(b.get(..1024).unwrap_or(b), b"%PDF-").is_some() => Kind::Pdf,
        _ => return None,
    })
}

/// Extracts metadata. Invalid input gives fewer details, never an error.
#[must_use]
pub fn read(bytes: &[u8]) -> FileRead {
    let mut out = Out::default();
    match kind(bytes) {
        Some(Kind::Image(media)) => {
            out.read.media = Some(media.to_owned());
            image::read(bytes, None, &mut out);
        }
        Some(Kind::Pdf) => {
            out.read.media = Some("application/pdf".to_owned());
            pdf::read(bytes, &mut out);
        }
        Some(Kind::Zip) => office::read(bytes, &mut out),
        Some(Kind::OldOffice) => {
            out.read.media = Some("application/x-ole-storage".to_owned());
            out.note(FileNote::UnknownType);
        }
        None => out.note(FileNote::UnknownType),
    }
    out.read
}

fn sha256(bytes: &[u8]) -> String {
    use std::fmt::Write;
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

fn find(all: &[u8], what: &[u8]) -> Option<usize> {
    all.windows(what.len()).position(|w| w == what)
}

#[derive(Default)]
struct Out {
    read: FileRead,
}

impl Out {
    fn note(&mut self, note: FileNote) {
        self.read.notes.insert(note);
    }

    fn add(&mut self, detail: Detail, value: &str, block: Block, part: Option<u32>) {
        let mut value = value.trim_matches(|c: char| c.is_whitespace() || c == '\0');
        if value.len() > LONGEST {
            value = &value[..value.floor_char_boundary(LONGEST)];
        }
        let value = if detail.is_time() {
            let Some(time) = time(value) else { return };
            time
        } else {
            value.to_owned()
        };
        if value.is_empty() {
            return;
        }
        for d in &mut self.read.details {
            if d.detail != detail || d.part != part {
                continue;
            }
            if d.value == value {
                return;
            }
            // Same time with and without an offset.
            if detail.is_time() && (d.value.starts_with(&value) || value.starts_with(&d.value)) {
                if value.len() > d.value.len() {
                    d.value = value;
                    d.block = block;
                }
                return;
            }
        }
        if self.read.details.len() >= MOST_DETAILS {
            return self.note(FileNote::Partly);
        }
        self.read.details.push(FileDetail {
            detail,
            value,
            block,
            part,
        });
    }

    /// Embedded image. Only listed if it has metadata.
    fn picture(&mut self, name: &str, bytes: &[u8]) {
        if !matches!(kind(bytes), Some(Kind::Image(_))) {
            return;
        }
        if self.read.parts.len() >= MOST_PARTS {
            return self.note(FileNote::Partly);
        }
        let Ok(part) = u32::try_from(self.read.parts.len()) else {
            return;
        };
        let before = self.read.details.len();
        image::read(bytes, Some(part), self);
        if self.read.details.len() > before {
            self.read.parts.push(FilePart {
                name: name.to_owned(),
                sha256: sha256(bytes),
            });
        }
    }
}

/// Normalises EXIF, XMP, PDF, IPTC and Office dates to ISO 8601, without fractions. Rejects placeholders such
/// as year 0.
fn time(text: &str) -> Option<String> {
    let s = text.trim().trim_start_matches("D:");
    let mut digits = String::new();
    let mut rest = s;
    // Y, M, D, h, m, s with any separators.
    while digits.len() < 14 {
        let Some(c) = rest.chars().next() else { break };
        if c.is_ascii_digit() {
            digits.push(c);
        } else if matches!(c, '+' | 'Z' | 'z' | '.' | '\'') || (c == '-' && digits.len() >= 10) {
            break;
        } else if !matches!(c, ':' | '-' | 'T' | ' ' | '/') {
            return None;
        }
        rest = &rest[c.len_utf8()..];
    }
    let n = |from: usize| digits.get(from..from + 2)?.parse::<u8>().ok();
    let year: u16 = digits.get(..4)?.parse().ok()?;
    let (month, day) = (n(4)?, n(6)?);
    if !(1900..=2200).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let date = format!("{year:04}-{month:02}-{day:02}");
    let (Some(h), Some(m)) = (n(8), n(10)) else {
        return Some(date);
    };
    let second = n(12).unwrap_or(0);
    if h > 23 || m > 59 || second > 60 {
        return Some(date);
    }
    let rest = rest
        .trim_start_matches(|c: char| c == '.' || c.is_ascii_digit())
        .trim();
    let zone = match rest.chars().next() {
        Some('Z' | 'z') => "Z".to_owned(),
        Some(sign @ ('+' | '-')) => {
            let d: String = rest.chars().filter(char::is_ascii_digit).take(4).collect();
            let (h, m) = (d.get(..2), d.get(2..4).unwrap_or("00"));
            match h.and_then(|h| Some((h.parse::<u8>().ok()?, m.parse::<u8>().ok()?))) {
                Some((h, m)) if h <= 14 && m <= 59 => format!("{sign}{h:02}:{m:02}"),
                _ => String::new(),
            }
        }
        _ => String::new(),
    };
    Some(format!("{date}T{h:02}:{m:02}:{second:02}{zone}"))
}

/// UTF-8, or Windows-1252 as a fallback.
fn text(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => encoding_rs::WINDOWS_1252
            .decode_without_bom_handling(bytes)
            .0
            .into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::time;

    #[test]
    fn times_of_every_format_become_one() {
        for (from, to) in [
            ("2026:05:01 10:20:30", "2026-05-01T10:20:30"),
            ("2026:05:01 10:20:30+03:00", "2026-05-01T10:20:30+03:00"),
            ("2026-05-01T10:20:30.123Z", "2026-05-01T10:20:30Z"),
            ("2026-05-01T10:20-05:00", "2026-05-01T10:20:00-05:00"),
            ("D:20260501102030+02'00'", "2026-05-01T10:20:30+02:00"),
            ("D:20260501102030Z00'00'", "2026-05-01T10:20:30Z"),
            ("20260501", "2026-05-01"),
            ("2026-05-01", "2026-05-01"),
        ] {
            assert_eq!(time(from).as_deref(), Some(to), "{from}");
        }
        for none in [
            "",
            "0000:00:00 00:00:00",
            "    :  :     :  :  ",
            "2026:13:01 00:00:00",
            "yesterday",
            "2026",
        ] {
            assert_eq!(time(none), None, "{none}");
        }
    }
}
