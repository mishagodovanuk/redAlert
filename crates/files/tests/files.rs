//! Metadata of `fixtures/files`, and robustness against broken files.
#![allow(clippy::unwrap_used, reason = "a failed test should stop")]

use osint_engine::{Block, Detail, FileNote, FileRead, FileReader, LARGEST_FILE};
use osint_files::{Reader, read};
use proptest::prelude::*;
use std::{fmt::Write, io::Write as _, path::Path, time::Duration};

fn fixture(name: &str) -> Vec<u8> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/files");
    std::fs::read(folder.join(name)).unwrap()
}

fn lines(r: &FileRead) -> String {
    r.details.iter().fold(String::new(), |mut all, d| {
        let part = d
            .part
            .map_or(String::new(), |p| format!("{} ", r.parts[p as usize].name));
        let block = serde_json::to_value(d.block).unwrap();
        writeln!(
            all,
            "{part}{} [{}] {}",
            d.detail.name(),
            block.as_str().unwrap(),
            d.value
        )
        .unwrap();
        all
    })
}

#[test]
fn a_photo_says_where_when_and_with_what() {
    let r = read(&fixture("photo.jpg"));
    assert_eq!(r.media.as_deref(), Some("image/jpeg"));
    assert_eq!(
        lines(&r),
        "taken_at [exif] 50.450100, 30.523400
gps_accuracy [exif] 9
view_direction [exif] 123.5
altitude [exif] 179
gps_time [exif] 2026-05-01T10:20:31Z
taken [exif] 2026-05-01T13:20:30
modified [xmp] 2026-05-03T09:00:00+03:00
camera [exif] Example One
camera_serial [exif] EX-000123
lens [exif] Example 35mm
software [exif] Example Camera 1.2
author [exif] Ada Example
camera_owner [exif] Борис Приклад
description [iptc] A street in spring
credit [iptc] Example Agency
software [xmp] Example Editor 5
keywords [xmp] street, spring & sun
location [xmp] Kyiv, Ukraine
"
    );
    assert!(r.notes.is_empty(), "{:?}", r.notes);
}

#[test]
fn a_picture_without_details_is_fine() {
    let r = read(&fixture("plain.jpg"));
    assert!(r.details.is_empty() && r.notes.is_empty(), "{r:?}");
}

#[test]
fn a_document_names_people_and_the_pictures_in_it() {
    let r = read(&fixture("report.docx"));
    assert_eq!(
        lines(&r),
        "author [document] Ada Example
changed_by [document] Admin
created [document] 2026-05-02T07:00:00Z
modified [document] 2026-05-04T09:30:00Z
printed [document] 2026-05-04T08:00:00Z
title [document] Звіт & план
revisions [document] 4
software [document] Example Writer 16.0000
made_at [document] Example Ltd
editing_minutes [document] 42
template [document] file:///\\\\files.example\\sales\\letter.dotx
commented_by [text] Ada Example
commented_by [text] Boris Example
commented_by [text] Clara Example
word/media/image1.jpeg taken_at [exif] -10.500000, -20.000000
word/media/image1.jpeg taken [exif] 2026-03-01T10:00:00+02:00
word/media/image1.jpeg camera [exif] Example Phone
"
    );
    assert_eq!(r.parts.len(), 1, "the other picture says nothing");
    assert!(r.notes.is_empty(), "{:?}", r.notes);
    let r = read(&fixture("notes.odt"));
    assert_eq!(
        r.media.as_deref(),
        Some("application/vnd.oasis.opendocument.text")
    );
    assert_eq!(
        lines(&r),
        "author [document] Ada Example
changed_by [document] Clara Example
created [document] 2026-05-01T10:00:00
modified [document] 2026-05-02T11:00:00
software [document] Example Office 7
template [document] /home/ada/letter.ott
commented_by [text] Boris Example
"
    );
}

#[test]
fn a_pdf_says_the_same_packed_or_not() {
    let r = read(&fixture("paper.pdf"));
    assert_eq!(
        lines(&r),
        "author [document] Ada (A.) Example
software [document] Example PDF 3
created [document] 2026-05-02T10:00:00+03:00
title [document] Звіт
made_at [document] Example Ltd
software [xmp] Example Writer
1.jpg taken_at [exif] -10.500000, -20.000000
1.jpg taken [exif] 2026-03-01T10:00:00+02:00
1.jpg camera [exif] Example Phone
"
    );
    assert!(r.notes.is_empty(), "{:?}", r.notes);
    assert_eq!(read(&fixture("packed.pdf")), r);
}

#[test]
fn a_protected_pdf_says_only_that() {
    let r = read(&fixture("protected.pdf"));
    assert!(r.details.is_empty());
    assert_eq!(r.notes, [FileNote::Protected].into());
}

#[test]
fn what_is_not_understood_is_said() {
    for b in [&b"hello"[..], b"", b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1"] {
        assert_eq!(read(b).notes, [FileNote::UnknownType].into());
    }
}

const FILES: [&str; 7] = [
    "photo.jpg",
    "plain.jpg",
    "report.docx",
    "notes.odt",
    "paper.pdf",
    "packed.pdf",
    "protected.pdf",
];

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, ..ProptestConfig::default() })]

    /// Mutated files must terminate and only return valid values.
    #[test]
    fn a_damaged_file_does_no_harm(
        which in 0..FILES.len(),
        cut in 0.0..1.0f64,
        changes in prop::collection::vec((0.0..1.0f64, any::<u8>()), 0..12),
    ) {
        let mut b = fixture(FILES[which]);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss, reason = "a place in a small file")]
        let at = |f: f64, n: usize| ((n as f64) * f) as usize;
        for (f, to) in changes {
            let i = at(f, b.len());
            b[i] = to;
        }
        b.truncate(b.len() - at(cut * cut * cut, b.len()));
        let r = read(&b);
        for d in &r.details {
            prop_assert!(!d.value.trim().is_empty());
            prop_assert!(d.part.is_none_or(|p| (p as usize) < r.parts.len()));
            prop_assert!(!d.detail.is_time() || d.value.as_bytes()[4] == b'-');
        }
    }
}

/// Decompression bombs and reference cycles.
#[test]
fn a_bomb_does_not_go_off() {
    use flate2::{Compression, write::ZlibEncoder};
    let mut z = ZlibEncoder::new(Vec::new(), Compression::best());
    let zeros = vec![b' '; 1 << 20];
    for _ in 0..300 {
        z.write_all(&zeros).unwrap();
    }
    let bomb = z.finish().unwrap();
    let mut pdf = b"%PDF-1.7\n".to_vec();
    for n in 1..=20 {
        write!(
            pdf,
            "{n} 0 obj\n<< /Type /ObjStm /N 9 /First 9 /Filter /FlateDecode /Length {} >>\nstream\n",
            bomb.len()
        )
        .unwrap();
        pdf.extend(&bomb);
        pdf.extend(b"\nendstream\nendobj\n");
    }
    pdf.extend(b"30 0 obj 31 0 R endobj 31 0 obj 30 0 R endobj trailer << /Info 30 0 R /Root 31 0 R >>");
    let r = read(&pdf);
    assert_eq!(r.notes, [FileNote::Partly].into());

    let deep = [
        b"%PDF-1.7 1 0 obj ".to_vec(),
        b"[".repeat(1 << 20),
        b" trailer ".to_vec(),
        b"<</A".repeat(1 << 18),
    ]
    .concat();
    assert!(read(&deep).details.is_empty());
    let digits = [
        b"%PDF-1.7 ".to_vec(),
        b"1 0 obj ".repeat(1 << 18),
        b"9".repeat(1 << 20),
        b"obj".repeat(1 << 18),
    ]
    .concat();
    assert!(read(&digits).details.is_empty());
}

// These tests start this test binary as the child process, running one of the ignored tests at the end.

fn helper(test: &str, patience: u64) -> Reader {
    let arguments = ["--exact", test, "--ignored", "--nocapture"]
        .map(Into::into)
        .to_vec();
    Reader::new(
        std::env::current_exe().unwrap(),
        arguments,
        Duration::from_secs(patience),
    )
}

async fn stopped(test: &str, bytes: Vec<u8>) {
    let (sha256, r) = helper(test, 3).read(bytes).await;
    assert_eq!(sha256.len(), 64, "the file can still be named");
    assert_eq!(r.notes, [FileNote::Stopped].into(), "{test}");
    assert!(r.details.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reader_that_breaks_hangs_or_floods_harms_nobody() {
    let large = vec![0; 8 << 20];
    tokio::join!(
        stopped("it_ends", large.clone()),
        stopped("it_hangs", large.clone()),
        stopped("it_floods", large.clone()),
        stopped("it_talks_nonsense", large),
        stopped("there_is_none", vec![1]),
    );
    let nobody = Reader::new("no such program".into(), Vec::new(), Duration::from_secs(1));
    assert_eq!(nobody.read(vec![1]).await.1.notes, [FileNote::Stopped].into());
}

#[test]
#[ignore = "only started by another test"]
fn it_ends() {
    std::process::abort();
}

#[test]
#[ignore = "only started by another test"]
fn it_hangs() {
    std::thread::sleep(Duration::from_secs(60));
}

#[test]
#[ignore = "only started by another test"]
fn it_floods() {
    let mut out = std::io::stdout().lock();
    while out.write_all(&[b'['; 1 << 16]).is_ok() {}
}

#[test]
#[ignore = "only started by another test"]
fn it_talks_nonsense() {
    let _ = osint_files::serve();
}

#[test]
fn blocks_and_details_keep_their_names() {
    // Used by existing cases.
    assert_eq!(serde_json::to_value(Block::Exif).unwrap(), "exif");
    assert_eq!(
        serde_json::to_value(Detail::TakenAt).unwrap(),
        Detail::TakenAt.name()
    );
    assert_eq!(LARGEST_FILE, 50 << 20);
}
