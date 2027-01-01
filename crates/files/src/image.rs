//! EXIF, XMP and IPTC metadata of images.

use crate::{Out, find, text, xml, xml::Step};
use exif::{Exif, In, Rational, Tag, Value};
use osint_engine::{Block, Detail, FileNote};
use std::io::Cursor;

/// Reads an image, or an embedded one if `part` is set.
pub fn read(bytes: &[u8], part: Option<u32>, out: &mut Out) {
    let mut reader = exif::Reader::new();
    reader.continue_on_error(true);
    let found = reader
        .read_from_container(&mut Cursor::new(bytes))
        .or_else(|e| e.distill_partial_result(|_| out.note(FileNote::Partly)));
    match found {
        Ok(e) => exif(&e, part, out),
        Err(exif::Error::NotFound(_)) => {}
        Err(_) => out.note(FileNote::Partly),
    }
    if bytes.starts_with(&[0xff, 0xd8])
        && let Some(iptc) = iptc_block(bytes)
    {
        self::iptc(iptc, part, out);
    }
    if let Some(packet) = packet(bytes) {
        xmp(packet, part, true, out);
    }
}

fn ascii(e: &Exif, tag: Tag) -> Option<String> {
    match &e.get_field(tag, In::PRIMARY)?.value {
        Value::Ascii(lines) => {
            let all: Vec<_> = lines.iter().take(20).map(|l| text(l)).collect();
            Some(all.join(" ").trim().to_owned()).filter(|t| !t.is_empty())
        }
        _ => None,
    }
}

fn numbers(e: &Exif, tag: Tag) -> Option<&[Rational]> {
    match &e.get_field(tag, In::PRIMARY)?.value {
        Value::Rational(r) => Some(r),
        _ => None,
    }
}

fn number(e: &Exif, tag: Tag) -> Option<f64> {
    let n = numbers(e, tag)?.first()?.to_f64();
    n.is_finite().then_some(n)
}

/// DMS to decimal degrees. `None` without a hemisphere.
fn degrees(e: &Exif, tag: Tag, side: Tag, minus: &str) -> Option<f64> {
    let side = ascii(e, side)?;
    let n = numbers(e, tag)?;
    let at = |i: usize| {
        n.get(i)
            .map_or(0.0, |r| if r.num == 0 { 0.0 } else { r.to_f64() })
    };
    let all = at(0) + at(1) / 60.0 + at(2) / 3600.0;
    all.is_finite().then_some(if side.eq_ignore_ascii_case(minus) {
        -all
    } else {
        all
    })
}

/// 0,0 means "no fix" on many devices.
fn place(latitude: f64, longitude: f64) -> Option<String> {
    let known = latitude != 0.0 || longitude != 0.0;
    let fits = latitude.abs() <= 90.0 && longitude.abs() <= 180.0;
    (known && fits).then(|| format!("{latitude:.6}, {longitude:.6}"))
}

/// Make and model, without repeating the make.
fn camera(make: Option<String>, model: Option<String>) -> Option<String> {
    match (make, model) {
        (Some(make), Some(model)) => {
            let first = make.split_whitespace().next().unwrap_or_default().to_lowercase();
            let twice = model.to_lowercase().starts_with(&first);
            Some(if twice { model } else { format!("{make} {model}") })
        }
        (make, model) => make.or(model),
    }
}

fn exif(e: &Exif, part: Option<u32>, out: &mut Out) {
    let mut add = |detail, value: Option<String>| {
        if let Some(v) = value {
            out.add(detail, &v, Block::Exif, part);
        }
    };
    let place = degrees(e, Tag::GPSLatitude, Tag::GPSLatitudeRef, "S")
        .zip(degrees(e, Tag::GPSLongitude, Tag::GPSLongitudeRef, "W"))
        .and_then(|(a, b)| place(a, b));
    let located = place.is_some();
    add(Detail::TakenAt, place);
    if located {
        let rounded = |n: f64| format!("{}", (n * 10.0).round() / 10.0);
        add(
            Detail::GpsAccuracy,
            number(e, Tag::GPSHPositioningError).map(rounded),
        );
        add(
            Detail::ViewDirection,
            number(e, Tag::GPSImgDirection).map(rounded),
        );
        let below = matches!(
            e.get_field(Tag::GPSAltitudeRef, In::PRIMARY).map(|f| &f.value),
            Some(Value::Byte(b)) if b.first() == Some(&1)
        );
        add(
            Detail::Altitude,
            number(e, Tag::GPSAltitude).map(|n| rounded(if below { -n } else { n })),
        );
    }
    add(Detail::GpsTime, gps_time(e));
    let time = |at, zone| Some(format!("{}{}", ascii(e, at)?, ascii(e, zone).unwrap_or_default()));
    let taken = time(Tag::DateTimeOriginal, Tag::OffsetTimeOriginal);
    let digitised =
        time(Tag::DateTimeDigitized, Tag::OffsetTimeDigitized).filter(|d| Some(d) != taken.as_ref());
    let changed = time(Tag::DateTime, Tag::OffsetTime).filter(|d| Some(d) != taken.as_ref());
    add(Detail::Taken, taken);
    add(Detail::Digitised, digitised);
    add(Detail::Modified, changed);
    add(Detail::Camera, camera(ascii(e, Tag::Make), ascii(e, Tag::Model)));
    add(Detail::CameraSerial, ascii(e, Tag::BodySerialNumber));
    add(
        Detail::Lens,
        camera(ascii(e, Tag::LensMake), ascii(e, Tag::LensModel)),
    );
    add(Detail::LensSerial, ascii(e, Tag::LensSerialNumber));
    add(Detail::Software, ascii(e, Tag::Software));
    add(Detail::Author, ascii(e, Tag::Artist));
    add(Detail::CameraOwner, ascii(e, Tag::CameraOwnerName));
    add(Detail::Copyright, ascii(e, Tag::Copyright));
    add(Detail::Description, ascii(e, Tag::ImageDescription));
}

fn gps_time(e: &Exif) -> Option<String> {
    let [h, m, s] = numbers(e, Tag::GPSTimeStamp)? else {
        return None;
    };
    let whole = |r: &Rational| r.num.checked_div(r.denom);
    Some(format!(
        "{} {:02}:{:02}:{:02}Z",
        ascii(e, Tag::GPSDateStamp)?,
        whole(h)?,
        whole(m)?,
        whole(s)?
    ))
}

/// First XMP packet. Works for any container, as the packet is plain text.
pub fn packet(bytes: &[u8]) -> Option<&[u8]> {
    const END: &[u8] = b"</x:xmpmeta>";
    let start = find(bytes, b"<x:xmpmeta")?;
    let rest = bytes.get(start..)?;
    rest.get(..find(rest, END)? + END.len())
}

/// Parses XMP. Some fields have a different meaning in documents.
pub fn xmp(packet: &[u8], part: Option<u32>, picture: bool, out: &mut Out) {
    let mut said: Vec<(String, String)> = Vec::new();
    let whole = xml::walk(packet, |step| {
        // Structure: x:xmpmeta > rdf:RDF > rdf:Description > property > rdf:Seq > rdf:li
        match step {
            Step::Open([_, _], "rdf:Description", attributes) => said.extend(attributes.iter().cloned()),
            Step::Text([_, _, top, name, lists @ ..], words)
                if top == "rdf:Description" && lists.iter().all(|l| l.starts_with("rdf:")) =>
            {
                said.push((name.clone(), words.to_owned()));
            }
            _ => {}
        }
    });
    if !whole {
        out.note(FileNote::Partly);
    }
    let get = |name: &str| said.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone());
    let all = |name: &str| {
        let v: Vec<_> = said
            .iter()
            .filter(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
            .collect();
        (!v.is_empty()).then(|| v.join(", "))
    };
    let mut add = |detail, value: Option<String>| {
        if let Some(v) = value {
            out.add(detail, &v, Block::Xmp, part);
        }
    };
    let angle = |name: &str| angle(&get(name)?);
    let at = angle("exif:GPSLatitude").zip(angle("exif:GPSLongitude"));
    add(Detail::TakenAt, at.and_then(|(a, b)| place(a, b)));
    if picture {
        add(
            Detail::Taken,
            get("exif:DateTimeOriginal").or_else(|| get("photoshop:DateCreated")),
        );
    }
    let taken = get("exif:DateTimeOriginal").or_else(|| get("photoshop:DateCreated"));
    let created = get("xmp:CreateDate").filter(|c| !picture || Some(c) != taken.as_ref());
    add(
        if picture {
            Detail::Digitised
        } else {
            Detail::Created
        },
        created,
    );
    add(Detail::Modified, get("xmp:ModifyDate"));
    add(Detail::Camera, camera(get("tiff:Make"), get("tiff:Model")));
    add(
        Detail::CameraSerial,
        get("exifEX:BodySerialNumber").or_else(|| get("aux:SerialNumber")),
    );
    add(Detail::Lens, get("exifEX:LensModel").or_else(|| get("aux:Lens")));
    add(
        Detail::LensSerial,
        get("exifEX:LensSerialNumber").or_else(|| get("aux:LensSerialNumber")),
    );
    add(
        Detail::CameraOwner,
        get("exifEX:CameraOwnerName").or_else(|| get("aux:OwnerName")),
    );
    add(Detail::Software, get("xmp:CreatorTool"));
    add(Detail::Software, get("pdf:Producer"));
    for (name, detail) in [
        ("dc:creator", Detail::Author),
        ("Iptc4xmpExt:PersonInImage", Detail::Shows),
    ] {
        for (_, who) in said.iter().filter(|(n, _)| n == name) {
            add(detail, Some(who.clone()));
        }
    }
    add(Detail::Title, get("dc:title"));
    add(Detail::Description, get("dc:description"));
    add(Detail::Keywords, all("dc:subject"));
    add(Detail::Copyright, get("dc:rights"));
    add(Detail::Credit, get("photoshop:Credit"));
    let named = [
        "Iptc4xmpCore:Location",
        "photoshop:City",
        "photoshop:State",
        "photoshop:Country",
    ];
    let named: Vec<_> = named.iter().filter_map(|n| get(n)).collect();
    add(Detail::Location, (!named.is_empty()).then(|| named.join(", ")));
    add(Detail::DocumentId, get("xmpMM:DocumentID"));
    add(Detail::OriginalId, get("xmpMM:OriginalDocumentID"));
}

/// XMP coordinate: `50,27.0060N` or `50,27,0N`.
fn angle(s: &str) -> Option<f64> {
    let s = s.trim();
    let side = s.chars().next_back()?;
    let minus = match side {
        'N' | 'E' => false,
        'S' | 'W' => true,
        _ => return None,
    };
    let mut all = 0.0;
    let mut unit = 1.0;
    for n in s[..s.len() - 1].split(',').take(3) {
        all += n.trim().parse::<f64>().ok()? / unit;
        unit *= 60.0;
    }
    all.is_finite().then_some(if minus { -all } else { all })
}

/// IPTC block of a JPEG, stored in Photoshop's APP13 segment.
fn iptc_block(b: &[u8]) -> Option<&[u8]> {
    const MARK: &[u8] = b"Photoshop 3.0\0";
    let mut at = 2;
    // Segments before the image data.
    while let Some(&[0xff, marker, high, low]) = b.get(at..at + 4).and_then(|s| s.first_chunk::<4>()) {
        let end = at + 2 + usize::from(u16::from_be_bytes([high, low]));
        let data = b.get(at + 4..end)?;
        if marker == 0xed && data.starts_with(MARK) {
            return resource(data.get(MARK.len()..)?);
        }
        if marker == 0xda {
            break;
        }
        at = end;
    }
    None
}

/// Photoshop resource 1028 (IPTC-NAA).
fn resource(mut b: &[u8]) -> Option<&[u8]> {
    while b.starts_with(b"8BIM") {
        let id = u16::from_be_bytes(b.get(4..6)?.try_into().ok()?);
        let name = usize::from(*b.get(6)?) + 1;
        let at = 6 + name + name % 2;
        let size = usize::try_from(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?)).ok()?;
        let end = at.checked_add(4)?.checked_add(size)?;
        let data = b.get(at + 4..end)?;
        if id == 0x0404 {
            return Some(data);
        }
        b = b.get(end + size % 2..)?;
    }
    None
}

fn iptc(mut b: &[u8], part: Option<u32>, out: &mut Out) {
    let mut words: Vec<(u8, String)> = Vec::new();
    while let Some(&[0x1c, record, set, high, low]) = b.first_chunk::<5>() {
        let size = usize::from(u16::from_be_bytes([high, low]));
        let Some(data) = b.get(5..5 + size) else { break };
        if record == 2 {
            words.push((set, text(data)));
        }
        b = b.get(5 + size..).unwrap_or_default();
    }
    let get = |set: u8| words.iter().find(|(s, _)| *s == set).map(|(_, v)| v.clone());
    let mut add = |detail, value: Option<String>| {
        if let Some(v) = value {
            out.add(detail, &v, Block::Iptc, part);
        }
    };
    for (_, who) in words.iter().filter(|(s, _)| *s == 80) {
        add(Detail::Author, Some(who.clone()));
    }
    add(Detail::Taken, get(55).map(|d| d + &get(60).unwrap_or_default()));
    add(Detail::Title, get(5));
    add(Detail::Subject, get(105));
    add(Detail::Description, get(120));
    add(Detail::Credit, get(110));
    add(Detail::Copyright, get(116));
    let named: Vec<_> = [92, 90, 95, 101].into_iter().filter_map(get).collect();
    add(Detail::Location, (!named.is_empty()).then(|| named.join(", ")));
    let keywords: Vec<_> = words
        .iter()
        .filter(|(s, _)| *s == 25)
        .map(|(_, v)| v.as_str())
        .collect();
    add(
        Detail::Keywords,
        (!keywords.is_empty()).then(|| keywords.join(", ")),
    );
}
