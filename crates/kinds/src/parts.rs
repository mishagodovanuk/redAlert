//! Streaming readers for large lists, one entry in memory at a time.

use crate::format;
use osint_engine::SourceError;
use osint_model::{Problem, ReplyFormat, ResponseRules};
use serde::{
    Deserializer,
    de::{DeserializeSeed, Error, MapAccess, SeqAccess, Visitor},
};
use serde_json::{Map, Value};
use std::fmt;

/// Callback for an entry and its element name.
pub(crate) type Each<'a> = dyn FnMut(&str, Value) -> Result<(), SourceError> + 'a;

fn broken() -> SourceError {
    SourceError::with(Problem::BadReply, "list")
}

/// Streams the entries and returns the surrounding document.
pub(crate) fn read(
    rules: &ResponseRules,
    places: &[String],
    body: &[u8],
    each: &mut Each<'_>,
) -> Result<Value, SourceError> {
    let places: Vec<Vec<&str>> = places.iter().map(|p| p.split('/').collect()).collect();
    match rules.format {
        ReplyFormat::Json => {
            let mut failed = None;
            let walk = Walk {
                places: places.iter().map(Vec::as_slice).collect(),
                name: "",
                each,
                failed: &mut failed,
            };
            let body = body.strip_prefix(b"\xef\xbb\xbf").unwrap_or(body);
            let mut reader = serde_json::Deserializer::from_slice(body);
            let head = walk.deserialize(&mut reader);
            if let Some(e) = failed {
                return Err(e);
            }
            // Trailing data means the file is malformed.
            let head = head.map_err(|_| broken())?;
            reader.end().map_err(|_| broken())?;
            Ok(head)
        }
        ReplyFormat::JsonLines => {
            let text = format::decode(body, false);
            for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
                each("", serde_json::from_str(line).map_err(|_| broken())?)?;
            }
            Ok(Value::Null)
        }
        ReplyFormat::Text => {
            let text = format::decode(body, false);
            for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
                each("", line.into())?;
            }
            Ok(Value::Null)
        }
        ReplyFormat::Csv => {
            let text = format::decode(body, false);
            let mut failed = None;
            let done = format::rows(&text, &rules.columns, &mut |row| {
                each("", row).map_err(|e| failed = Some(e)).is_ok()
            });
            failed.map_or(Ok(()), Err)?;
            done.map(|()| Value::Null).ok_or_else(broken)
        }
        ReplyFormat::Xml => {
            let text = format::decode(body, true);
            let mut failed = None;
            let done = format::elements(&text, &places, &mut |name, entry| {
                each(name, entry).map_err(|e| failed = Some(e)).is_ok()
            });
            failed.map_or(Ok(()), Err)?;
            done.ok_or_else(broken)
        }
        ReplyFormat::Html => Err(broken()),
    }
}

/// JSON visitor that descends to the entries. Without a path, the outermost array is used.
struct Walk<'a, 'b> {
    places: Vec<&'a [&'a str]>,
    name: &'a str,
    each: &'b mut Each<'a>,
    /// Serde errors only carry text, so the original error is kept here.
    failed: &'b mut Option<SourceError>,
}

impl Walk<'_, '_> {
    fn is_here(&self) -> bool {
        self.places.is_empty() || self.places.iter().any(|p| p.is_empty())
    }

    fn give<E: Error>(&mut self, entry: Value) -> Result<(), E> {
        (self.each)(self.name, entry).map_err(|e| {
            *self.failed = Some(e);
            E::custom("stopped")
        })
    }
}

impl<'de> DeserializeSeed<'de> for Walk<'_, '_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Value, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Walk<'_, '_> {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a list")
    }

    fn visit_seq<A: SeqAccess<'de>>(mut self, mut all: A) -> Result<Value, A::Error> {
        if self.is_here() {
            while let Some(entry) = all.next_element()? {
                self.give(entry)?;
            }
            return Ok(Value::Null);
        }
        let mut heads = Vec::new();
        while let Some(head) = all.next_element_seed(Walk {
            places: self.places.clone(),
            name: self.name,
            each: &mut *self.each,
            failed: &mut *self.failed,
        })? {
            heads.push(head);
        }
        Ok(Value::Array(heads))
    }

    fn visit_map<A: MapAccess<'de>>(mut self, mut all: A) -> Result<Value, A::Error> {
        let mut head = Map::new();
        // Some APIs omit the array for a single entry.
        let here = self.is_here() && !self.places.is_empty();
        while let Some(key) = all.next_key::<String>()? {
            let below: Vec<&[&str]> = if here {
                Vec::new()
            } else {
                let own = self.places.iter().filter(|p| p.first() == Some(&key.as_str()));
                own.filter_map(|p| p.get(1..)).collect()
            };
            let value = match self
                .places
                .iter()
                .find_map(|p| p.first().filter(|n| **n == key && !here))
            {
                Some(name) => all.next_value_seed(Walk {
                    places: below,
                    name,
                    each: &mut *self.each,
                    failed: &mut *self.failed,
                })?,
                None => all.next_value()?,
            };
            if !(value.is_null() && !here) {
                head.insert(key, value);
            }
        }
        if here {
            self.give(Value::Object(head))?;
            return Ok(Value::Null);
        }
        Ok(Value::Object(head))
    }

    fn visit_bool<E: Error>(self, _: bool) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_i64<E: Error>(self, _: i64) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_u64<E: Error>(self, _: u64) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_f64<E: Error>(self, _: f64) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_str<E: Error>(self, _: &str) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_unit<E: Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
}
