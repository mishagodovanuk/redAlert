//! OOXML and OpenDocument metadata.

use crate::{
    Out,
    xml::{Step, walk},
    zip::Archive,
};
use osint_engine::{Block, Detail, FileNote};
use std::collections::BTreeSet;

/// Limit for authors of comments and changes.
const MOST_NAMES: usize = 100;

pub fn read(bytes: &[u8], out: &mut Out) {
    let Some(zip) = Archive::open(bytes) else {
        out.read.media = Some("application/zip".to_owned());
        return out.note(FileNote::Partly);
    };
    let has = |start: &str| zip.entries.iter().any(|e| e.name.starts_with(start));
    let open = has("META-INF/manifest.xml")
        .then(|| zip.file("mimetype"))
        .flatten()
        .and_then(|m| String::from_utf8(m).ok())
        .filter(|m| m.starts_with("application/vnd.oasis.opendocument."));
    if let Some(media) = open {
        out.read.media = Some(media.trim().to_owned());
        open_document(&zip, out);
    } else if has("[Content_Types].xml") && (has("word/") || has("xl/") || has("ppt/")) {
        let kind = if has("word/") {
            "wordprocessingml.document"
        } else if has("xl/") {
            "spreadsheetml.sheet"
        } else {
            "presentationml.presentation"
        };
        out.read.media = Some(format!("application/vnd.openxmlformats-officedocument.{kind}"));
        microsoft(&zip, out);
    } else {
        out.read.media = Some("application/zip".to_owned());
        return out.note(FileNote::UnknownType);
    }
    for e in &zip.entries {
        let folder = e.name.contains("/media/") || e.name.starts_with("Pictures/");
        let name = e.name.to_lowercase();
        // Other image formats carry no metadata we read.
        let kind = [
            ".jpg", ".jpeg", ".jfif", ".png", ".tif", ".tiff", ".webp", ".heic",
        ];
        if folder
            && kind.iter().any(|k| name.ends_with(k))
            && let Some(picture) = zip.unpack(e)
        {
            out.picture(&e.name, &picture);
        }
    }
    if zip.partly.get() {
        out.note(FileNote::Partly);
    }
}

/// Name and text of each property in a flat XML file.
fn properties(xml: &[u8], out: &mut Out) -> Vec<(String, String)> {
    let mut all = Vec::new();
    let whole = walk(xml, |step| {
        if let Step::Text([.., name], words) = step {
            all.push((name.clone(), words.to_owned()));
        }
    });
    if !whole {
        out.note(FileNote::Partly);
    }
    all
}

fn add(out: &mut Out, from: &[(String, String)], names: &[(&str, Detail)]) {
    for (name, detail) in names {
        for (_, value) in from.iter().filter(|(n, _)| n == name) {
            out.add(*detail, value, Block::Document, None);
        }
    }
}

fn microsoft(zip: &Archive<'_>, out: &mut Out) {
    if let Some(core) = zip.file("docProps/core.xml") {
        let core = properties(&core, out);
        add(
            out,
            &core,
            &[
                ("dc:creator", Detail::Author),
                ("cp:lastModifiedBy", Detail::ChangedBy),
                ("dcterms:created", Detail::Created),
                ("dcterms:modified", Detail::Modified),
                ("cp:lastPrinted", Detail::Printed),
                ("dc:title", Detail::Title),
                ("dc:subject", Detail::Subject),
                ("dc:description", Detail::Description),
                ("cp:keywords", Detail::Keywords),
                ("cp:revision", Detail::Revisions),
            ],
        );
    }
    if let Some(app) = zip.file("docProps/app.xml") {
        let app = properties(&app, out);
        let get = |n: &str| app.iter().find(|(name, _)| name == n).map(|(_, v)| v.as_str());
        if let Some(program) = get("Application") {
            let program = format!("{program} {}", get("AppVersion").unwrap_or_default());
            out.add(Detail::Software, &program, Block::Document, None);
        }
        // Default template, not interesting.
        if let Some(t) = get("Template").filter(|t| !t.to_lowercase().starts_with("normal")) {
            out.add(Detail::Template, t, Block::Document, None);
        }
        let names = [
            ("Company", Detail::MadeAt),
            ("Manager", Detail::Manager),
            ("TotalTime", Detail::EditingMinutes),
        ];
        add(out, &app, &names);
    }
    let mut names = BTreeSet::new();
    for e in &zip.entries {
        let Some(file) = e.name.strip_suffix(".xml") else {
            if e.name == "word/_rels/settings.xml.rels"
                && let Some(xml) = zip.unpack(e)
            {
                template(&xml, out);
            }
            continue;
        };
        // Document text for Word, comments for the others.
        let texts = file.starts_with("word/") && file.matches('/').count() == 1;
        let comments = file.contains("omment") || file.starts_with("xl/persons/");
        if (texts && !file.ends_with("/styles") && !file.ends_with("/fontTable")) || comments {
            let Some(xml) = zip.unpack(e) else { continue };
            authors(&xml, &mut names);
        }
    }
    for n in names {
        out.add(Detail::CommentedBy, &n, Block::Text, None);
    }
}

/// Template path. May contain a server or user name.
fn template(xml: &[u8], out: &mut Out) {
    walk(xml, |step| {
        if let Step::Open(_, "Relationship", attributes) = step {
            let get = |n: &str| {
                attributes
                    .iter()
                    .find(|(name, _)| name == n)
                    .map(|(_, v)| v.as_str())
            };
            if get("Type").is_some_and(|t| t.ends_with("/attachedTemplate"))
                && let Some(path) = get("Target")
            {
                out.add(Detail::Template, path, Block::Document, None);
            }
        }
    });
}

fn authors(xml: &[u8], names: &mut BTreeSet<String>) {
    walk(xml, |step| {
        let mut name = |n: &str| {
            if names.len() < MOST_NAMES && !n.trim().is_empty() {
                names.insert(n.trim().to_owned());
            }
        };
        match step {
            Step::Open(_, tag, attributes) => {
                let key = match tag {
                    "p:cmAuthor" | "p188:author" => "name",
                    "person" => "displayName",
                    _ => "w:author",
                };
                if let Some((_, n)) = attributes.iter().find(|(k, _)| k == key) {
                    name(n);
                }
            }
            Step::Text([.., tag], words) if tag == "author" => name(words),
            Step::Text(..) => {}
        }
    });
}

fn open_document(zip: &Archive<'_>, out: &mut Out) {
    let Some(meta) = zip.file("meta.xml") else { return };
    let all = properties(&meta, out);
    let names = [
        ("meta:initial-creator", Detail::Author),
        ("dc:creator", Detail::ChangedBy),
        ("meta:creation-date", Detail::Created),
        ("dc:date", Detail::Modified),
        ("meta:print-date", Detail::Printed),
        ("meta:generator", Detail::Software),
        ("dc:title", Detail::Title),
        ("dc:subject", Detail::Subject),
        ("dc:description", Detail::Description),
        ("meta:keyword", Detail::Keywords),
        ("meta:editing-cycles", Detail::Revisions),
    ];
    add(out, &all, &names);
    walk(&meta, |step| {
        if let Step::Open(_, "meta:template", attributes) = step
            && let Some((_, path)) = attributes.iter().find(|(k, _)| k == "xlink:href")
        {
            out.add(Detail::Template, path, Block::Document, None);
        }
    });
    // Authors of comments and tracked changes.
    let Some(content) = zip.file("content.xml") else {
        return;
    };
    let mut people = BTreeSet::new();
    walk(&content, |step| {
        if let Step::Text([.., name], words) = step
            && name == "dc:creator"
            && people.len() < MOST_NAMES
        {
            people.insert(words.to_owned());
        }
    });
    for p in people {
        out.add(Detail::CommentedBy, &p, Block::Text, None);
    }
}
