//! Minimal ZIP reader for Office documents.

use flate2::read::DeflateDecoder;
use std::{cell::Cell, io::Read};

const MOST: usize = 10_000;
const LARGEST: usize = 20 << 20;
const IN_ALL: usize = 200 << 20;

pub struct Entry {
    pub name: String,
    method: u16,
    packed: usize,
    header: usize,
    locked: bool,
}

impl Entry {
    pub const fn locked(&self) -> bool {
        self.locked
    }
}

pub struct Archive<'a> {
    bytes: &'a [u8],
    pub entries: Vec<Entry>,
    left: Cell<usize>,
    /// Set if an entry couldn't be read.
    pub partly: Cell<bool>,
}

fn two(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        b.get(at..at.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn four(b: &[u8], at: usize) -> Option<usize> {
    let n = u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?);
    usize::try_from(n).ok()
}

impl<'a> Archive<'a> {
    /// Reads the central directory.
    pub fn open(bytes: &'a [u8]) -> Option<Self> {
        // The comment after the end record can be up to 64 KB.
        let from = bytes.len().saturating_sub(22 + 0xffff);
        let end = from + bytes.get(from..)?.windows(4).rposition(|w| w == b"PK\x05\x06")?;
        let count = usize::from(two(bytes, end + 10)?);
        let mut at = four(bytes, end + 16)?;
        let mut entries = Vec::new();
        let mut partly = count > MOST;
        for _ in 0..count.min(MOST) {
            let Some(entry) = Self::entry(bytes, &mut at) else {
                partly = true;
                break;
            };
            entries.push(entry);
        }
        Some(Self {
            bytes,
            entries,
            left: Cell::new(IN_ALL),
            partly: Cell::new(partly),
        })
    }

    fn entry(b: &[u8], at: &mut usize) -> Option<Entry> {
        let from = *at;
        if b.get(from..from.checked_add(46)?)?.get(..4) != Some(b"PK\x01\x02") {
            return None;
        }
        let name = usize::from(two(b, from + 28)?);
        let more = usize::from(two(b, from + 30)?) + usize::from(two(b, from + 32)?);
        let entry = Entry {
            name: crate::text(b.get(from + 46..from + 46 + name)?),
            method: two(b, from + 10)?,
            packed: four(b, from + 20)?,
            header: four(b, from + 42)?,
            locked: two(b, from + 8)? & 1 == 1,
        };
        *at = from + 46 + name + more;
        Some(entry)
    }

    /// Unpacks an entry. `None` if it is damaged or too large.
    pub fn unpack(&self, entry: &Entry) -> Option<Vec<u8>> {
        let out = self.unpacked(entry);
        match &out {
            Some(o) => self.left.set(self.left.get().saturating_sub(o.len())),
            None => self.partly.set(true),
        }
        out
    }

    fn unpacked(&self, e: &Entry) -> Option<Vec<u8>> {
        let b = self.bytes;
        if e.locked || b.get(e.header..e.header.checked_add(4)?)? != b"PK\x03\x04" {
            return None;
        }
        let skip = usize::from(two(b, e.header + 26)?) + usize::from(two(b, e.header + 28)?);
        let start = e.header.checked_add(30)?.checked_add(skip)?;
        let packed = b.get(start..start.checked_add(e.packed)?)?;
        let most = LARGEST.min(self.left.get());
        match e.method {
            0 => (packed.len() <= most).then(|| packed.to_vec()),
            8 => inflated(DeflateDecoder::new(packed), most),
            _ => None,
        }
    }

    pub fn file(&self, name: &str) -> Option<Vec<u8>> {
        self.entries
            .iter()
            .find(|e| e.name == name)
            .and_then(|e| self.unpack(e))
    }
}

/// Reads everything, or fails beyond `most` bytes.
pub fn inflated(from: impl Read, most: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let limit = u64::try_from(most).ok()?.saturating_add(1);
    from.take(limit).read_to_end(&mut out).ok()?;
    (out.len() <= most).then_some(out)
}
