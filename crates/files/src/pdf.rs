//! PDF metadata. Parses only the objects that contain it.

use crate::{Out, image, zip::inflated};
use flate2::read::ZlibDecoder;
use osint_engine::{Block, Detail, FileNote};
use std::collections::BTreeMap;

/// Maximum nesting.
const DEEPEST: usize = 20;
const MOST_OBJECTS: usize = 500_000;
const IN_ALL: usize = 100 << 20;
const LARGEST: usize = 20 << 20;

#[derive(Debug, Clone, PartialEq)]
enum Value {
    Name(Vec<u8>),
    Text(Vec<u8>),
    Number(i64),
    Ref(u32),
    List(Vec<Value>),
    Dict(Vec<(Vec<u8>, Value)>),
    Other,
}

impl Value {
    fn get(&self, name: &str) -> Option<&Self> {
        match self {
            Self::Dict(d) => d.iter().find(|(k, _)| k == name.as_bytes()).map(|(_, v)| v),
            _ => None,
        }
    }

    fn is_name(&self, name: &str) -> bool {
        matches!(self, Self::Name(n) if n == name.as_bytes())
    }

    fn says(&self, key: &str, name: &str) -> bool {
        self.get(key).is_some_and(|v| v.is_name(name))
    }
}

struct Words<'a> {
    b: &'a [u8],
    at: usize,
}

const fn is_space(c: u8) -> bool {
    matches!(c, 0 | 9 | 10 | 12 | 13 | 32)
}

const fn is_mark(c: u8) -> bool {
    matches!(
        c,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

const fn hex(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

impl<'a> Words<'a> {
    fn peek(&self) -> Option<u8> {
        self.b.get(self.at).copied()
    }

    fn skip(&mut self) {
        while let Some(c) = self.peek() {
            if c == b'%' {
                while self.peek().is_some_and(|c| c != b'\n' && c != b'\r') {
                    self.at += 1;
                }
            } else if is_space(c) {
                self.at += 1;
            } else {
                break;
            }
        }
    }

    fn word(&mut self) -> &'a [u8] {
        let from = self.at;
        while self.peek().is_some_and(|c| !is_space(c) && !is_mark(c)) {
            self.at += 1;
        }
        &self.b[from..self.at]
    }

    fn number(&mut self) -> Option<i64> {
        self.skip();
        std::str::from_utf8(self.word()).ok()?.parse().ok()
    }

    fn value(&mut self, depth: usize) -> Option<Value> {
        self.skip();
        if depth > DEEPEST {
            return None;
        }
        match self.peek()? {
            b'/' => {
                self.at += 1;
                Some(Value::Name(self.name()))
            }
            b'(' => Some(Value::Text(self.text()?)),
            b'<' if self.b.get(self.at + 1) == Some(&b'<') => {
                self.at += 2;
                let mut all = Vec::new();
                loop {
                    self.skip();
                    if self.b.get(self.at..)?.starts_with(b">>") {
                        self.at += 2;
                        return Some(Value::Dict(all));
                    }
                    let Value::Name(key) = self.value(depth + 1)? else {
                        return None;
                    };
                    all.push((key, self.value(depth + 1)?));
                }
            }
            b'<' => {
                self.at += 1;
                let from = self.at;
                while self.peek()? != b'>' {
                    self.at += 1;
                }
                let digits: Vec<u8> = self.b[from..self.at].iter().filter_map(|c| hex(*c)).collect();
                self.at += 1;
                let two = |p: &[u8]| (p.first().copied().unwrap_or(0) << 4) | p.get(1).copied().unwrap_or(0);
                Some(Value::Text(digits.chunks(2).map(two).collect()))
            }
            b'[' => {
                self.at += 1;
                let mut all = Vec::new();
                loop {
                    self.skip();
                    if self.peek()? == b']' {
                        self.at += 1;
                        return Some(Value::List(all));
                    }
                    all.push(self.value(depth + 1)?);
                }
            }
            c if is_mark(c) => None,
            _ => {
                let word = self.word();
                let Some(n) = std::str::from_utf8(word).ok().and_then(|w| w.parse::<i64>().ok()) else {
                    return Some(Value::Other);
                };
                // Indirect reference.
                let back = self.at;
                if let Ok(id) = u32::try_from(n)
                    && self.number().is_some()
                {
                    self.skip();
                    if self.word() == b"R" {
                        return Some(Value::Ref(id));
                    }
                }
                self.at = back;
                Some(Value::Number(n))
            }
        }
    }

    fn name(&mut self) -> Vec<u8> {
        let raw = self.word();
        let mut out = Vec::with_capacity(raw.len());
        let mut i = 0;
        while let Some(&c) = raw.get(i) {
            let code = |at: usize| raw.get(at).copied().and_then(hex);
            if c == b'#'
                && let Some((a, b)) = code(i + 1).zip(code(i + 2))
            {
                out.push((a << 4) | b);
                i += 3;
            } else {
                out.push(c);
                i += 1;
            }
        }
        out
    }

    fn text(&mut self) -> Option<Vec<u8>> {
        self.at += 1;
        let mut open = 1;
        let mut out = Vec::new();
        loop {
            let c = self.peek()?;
            self.at += 1;
            match c {
                b'(' => open += 1,
                b')' => {
                    open -= 1;
                    if open == 0 {
                        return Some(out);
                    }
                }
                b'\\' => {
                    let e = self.peek()?;
                    self.at += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' | b'f' | b'\n' => {}
                        b'\r' => self.at += usize::from(self.peek() == Some(b'\n')),
                        b'0'..=b'7' => {
                            let mut n = u32::from(e - b'0');
                            for _ in 0..2 {
                                let Some(d @ b'0'..=b'7') = self.peek() else { break };
                                n = n * 8 + u32::from(d - b'0');
                                self.at += 1;
                            }
                            out.push(u8::try_from(n & 0xff).unwrap_or(0));
                        }
                        other => out.push(other),
                    }
                    continue;
                }
                _ => {}
            }
            out.push(c);
        }
    }
}

#[derive(Clone, Copy)]
enum At {
    File(usize),
    Packed(usize, usize),
}

struct Pdf<'a> {
    b: &'a [u8],
    objects: BTreeMap<u32, At>,
    packed: Vec<Vec<u8>>,
    left: usize,
    partly: bool,
}

fn number_before(b: &[u8], at: usize) -> Option<u32> {
    let mut i = at;
    let mut back = |is: fn(u8) -> bool| {
        let end = i;
        // Limit the look-back, otherwise a file full of digits takes quadratic time.
        while i > 0 && end - i < 12 && is(b[i - 1]) {
            i -= 1;
        }
        &b[i..end]
    };
    back(is_space);
    let generation = back(|c| c.is_ascii_digit());
    let gap = back(is_space);
    let number = back(|c| c.is_ascii_digit());
    if generation.is_empty() || gap.is_empty() {
        return None;
    }
    std::str::from_utf8(number).ok()?.parse().ok()
}

impl<'a> Pdf<'a> {
    fn open(b: &'a [u8]) -> Self {
        let mut pdf = Self {
            b,
            objects: BTreeMap::new(),
            packed: Vec::new(),
            left: IN_ALL,
            partly: false,
        };
        // The xref table is often broken, so scan for objects. Later definitions win.
        for at in b
            .windows(3)
            .enumerate()
            .filter(|(_, w)| w == b"obj")
            .map(|(i, _)| i)
        {
            if let Some(n) = number_before(b, at) {
                if pdf.objects.len() >= MOST_OBJECTS {
                    pdf.partly = true;
                    break;
                }
                pdf.objects.insert(n, At::File(at + 3));
            }
        }
        pdf
    }

    fn at(&self, at: At) -> Option<Words<'_>> {
        Some(match at {
            At::File(at) => Words { b: self.b, at },
            At::Packed(i, at) => Words {
                b: self.packed.get(i)?,
                at,
            },
        })
    }

    fn object(&self, n: u32) -> Option<Value> {
        self.at(*self.objects.get(&n)?)?.value(0)
    }

    /// Resolves an indirect reference.
    fn follow(&self, v: &Value) -> Option<Value> {
        match v {
            Value::Ref(n) => self.object(*n).filter(|v| !matches!(v, Value::Ref(_))),
            v => Some(v.clone()),
        }
    }

    /// Stream dictionary and raw bytes.
    fn stream(&self, n: u32) -> Option<(Value, &'a [u8])> {
        let At::File(at) = *self.objects.get(&n)? else {
            return None;
        };
        let mut words = Words { b: self.b, at };
        let dict = words.value(0)?;
        words.skip();
        let rest = self.b.get(words.at..)?.strip_prefix(b"stream")?;
        let rest = rest.strip_prefix(b"\r").unwrap_or(rest);
        let rest = rest.strip_prefix(b"\n").unwrap_or(rest);
        let size = dict.get("Length").and_then(|l| self.follow(l));
        let size = match size {
            Some(Value::Number(n)) => usize::try_from(n).ok(),
            _ => None,
        };
        let data = match size.and_then(|s| rest.get(..s)) {
            Some(d) => d,
            None => rest.get(..crate::find(rest, b"endstream")?)?,
        };
        Some((dict, data))
    }

    fn unpacked(&mut self, n: u32) -> Option<(Value, Vec<u8>)> {
        let (dict, data) = self.stream(n)?;
        let filter = match dict.get("Filter") {
            Some(Value::List(l)) if l.len() == 1 => l.first(),
            f => f,
        };
        let most = LARGEST.min(self.left);
        let out = match filter {
            None => Some(data.to_vec()).filter(|d| d.len() <= most),
            // Predictors are not supported. Metadata streams don't use them.
            Some(f) if f.is_name("FlateDecode") && dict.get("DecodeParms").is_none() => {
                inflated(ZlibDecoder::new(data), most)
            }
            Some(_) => None,
        };
        match &out {
            Some(o) => self.left -= o.len(),
            None => self.partly = true,
        }
        Some((dict, out?))
    }

    /// Object streams.
    fn unpack_objects(&mut self) {
        let streams: Vec<u32> = self.having(|d| d.says("Type", "ObjStm"));
        let mut inner = BTreeMap::new();
        for n in streams {
            let Some((dict, data)) = self.unpacked(n) else {
                continue;
            };
            let count = match dict.get("N") {
                Some(Value::Number(n)) => usize::try_from(*n).unwrap_or(0).min(MOST_OBJECTS),
                _ => 0,
            };
            let Some(Value::Number(first)) = dict.get("First") else {
                continue;
            };
            let Ok(first) = usize::try_from(*first) else {
                continue;
            };
            let mut words = Words { b: &data, at: 0 };
            for _ in 0..count {
                let Some((id, at)) = words.number().zip(words.number()) else {
                    break;
                };
                if let Some((id, at)) = u32::try_from(id).ok().zip(usize::try_from(at).ok()) {
                    inner.insert(id, At::Packed(self.packed.len(), first.saturating_add(at)));
                }
                if inner.len() >= MOST_OBJECTS {
                    self.partly = true;
                    break;
                }
            }
            self.packed.push(data);
        }
        for (id, at) in inner {
            self.objects.entry(id).or_insert(at);
        }
    }

    fn having(&self, fits: impl Fn(&Value) -> bool) -> Vec<u32> {
        let fits = |n: &u32, at: &At| matches!(at, At::File(_)) && self.object(*n).is_some_and(|v| fits(&v));
        self.objects
            .iter()
            .filter(|(n, at)| fits(n, at))
            .map(|(n, _)| *n)
            .collect()
    }

    /// Trailer dictionaries, newest last.
    fn trailers(&self) -> Vec<Value> {
        let mut all: Vec<(usize, Value)> = Vec::new();
        let mut from = 0;
        while let Some(at) = self.b.get(from..).and_then(|b| crate::find(b, b"trailer")) {
            let at = from + at + 7;
            let mut words = Words { b: self.b, at };
            all.extend(words.value(0).map(|v| (at, v)));
            from = at;
            if all.len() > 1000 {
                break;
            }
        }
        for n in self.having(|d| d.says("Type", "XRef")) {
            if let (Some(At::File(at)), Some(v)) = (self.objects.get(&n), self.object(n)) {
                all.push((*at, v));
            }
        }
        all.sort_by_key(|(at, _)| *at);
        all.into_iter().map(|(_, v)| v).collect()
    }
}

fn words(b: &[u8]) -> String {
    match b {
        [0xfe, 0xff, ..] => encoding_rs::UTF_16BE.decode(b).0.into_owned(),
        [0xff, 0xfe, ..] => encoding_rs::UTF_16LE.decode(b).0.into_owned(),
        [0xef, 0xbb, 0xbf, rest @ ..] => crate::text(rest),
        b => crate::text(b),
    }
}

pub fn read(bytes: &[u8], out: &mut Out) {
    let mut pdf = Pdf::open(bytes);
    pdf.unpack_objects();
    let trailers = pdf.trailers();
    let newest = |name: &str| trailers.iter().rev().find_map(|t| t.get(name));
    // Encrypted strings are unreadable without the password.
    if newest("Encrypt").is_some() {
        return out.note(FileNote::Protected);
    }
    if let Some(info) = newest("Info").and_then(|i| pdf.follow(i)) {
        for (name, detail) in [
            ("Author", Detail::Author),
            ("Creator", Detail::Software),
            ("Producer", Detail::Software),
            ("CreationDate", Detail::Created),
            ("ModDate", Detail::Modified),
            ("Title", Detail::Title),
            ("Subject", Detail::Subject),
            ("Keywords", Detail::Keywords),
            ("Company", Detail::MadeAt),
            ("Manager", Detail::Manager),
        ] {
            if let Some(Value::Text(t)) = info.get(name).and_then(|v| pdf.follow(v)) {
                out.add(detail, &words(&t), Block::Document, None);
            }
        }
    }
    let root = newest("Root").and_then(|r| pdf.follow(r));
    if let Some(Value::Ref(n)) = root.as_ref().and_then(|r| r.get("Metadata"))
        && let Some((_, data)) = pdf.unpacked(*n)
        && let Some(packet) = image::packet(&data)
    {
        image::xmp(packet, None, false, out);
    }
    let pictures = pdf.having(|d| {
        d.says("Subtype", "Image")
            && match d.get("Filter") {
                Some(Value::List(l)) => l.len() == 1 && l.iter().all(|f| f.is_name("DCTDecode")),
                Some(f) => f.is_name("DCTDecode"),
                None => false,
            }
    });
    for (i, n) in pictures.into_iter().enumerate() {
        if let Some((_, data)) = pdf.stream(n) {
            out.picture(&format!("{}.jpg", i + 1), data);
        }
    }
    if pdf.partly {
        out.note(FileNote::Partly);
    }
}
