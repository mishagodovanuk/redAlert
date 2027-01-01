//! Maltego graph parsing.
#![allow(clippy::unwrap_used, reason = "a failed test should stop")]

use osint_engine::{GraphTrouble, MOST_GRAPH_ITEMS};
use osint_files::read_graph;
use proptest::prelude::*;
use std::path::Path;

fn fixture(name: &str) -> Vec<u8> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/graphs");
    std::fs::read(folder.join(name)).unwrap()
}

#[test]
fn an_archive_and_its_export_say_the_same() {
    let r = read_graph(&fixture("case.mtgx"));
    assert_eq!(r, read_graph(&fixture("case.graphml")));
    assert_eq!(
        (r.graphs, r.items.len(), r.links.len(), r.loose),
        (1, 12, 5, 1),
        "one link leads to nothing"
    );
    assert!(!r.partly && r.trouble.is_none());
    let start = &r.items[0];
    assert_eq!(start.kind, "maltego.Domain");
    assert_eq!(start.note.as_deref(), Some("Where it began"));
    assert_eq!(start.at, Some((0.0, 0.0)));
    let texts: Vec<_> = start
        .properties
        .iter()
        .map(|p| (p.name.as_str(), p.label.as_str(), p.value.as_str(), p.hidden))
        .collect();
    assert_eq!(
        texts,
        [
            ("fqdn", "Domain Name", "Example.com", false),
            ("whois-info", "WHOIS Info", "Example Registrar & Co", false),
            ("inner", "Inner", "not shown", true),
        ]
    );
    // The first edge comes before its nodes.
    assert_eq!((r.links[0].from, r.links[0].to), (0, 1));
    assert_eq!(r.links[0].properties[0].value, "To IP Address [DNS]");
    assert_eq!(r.items[8].main.as_deref(), Some("person.name"));
    assert_eq!(r.items[10].properties[0].value, "");
}

#[test]
fn a_file_without_a_graph_says_why() {
    for (name, why) in [
        ("other.graphml", GraphTrouble::NotMaltego),
        ("newer.mtgl", GraphTrouble::Index),
        ("locked.mtgx", GraphTrouble::Protected),
        ("../files/report.docx", GraphTrouble::NoGraph),
        ("../files/photo.jpg", GraphTrouble::NoGraph),
    ] {
        let r = read_graph(&fixture(name));
        assert_eq!(r.trouble, Some(why), "{name}");
        assert!(r.items.is_empty() && r.links.is_empty(), "{name}");
    }
    assert_eq!(read_graph(b"").trouble, Some(GraphTrouble::NoGraph));
}

fn with(inside: &str) -> Vec<u8> {
    format!("<graphml><graph>{inside}</graph></graphml>").into_bytes()
}

#[test]
fn too_much_is_left_out_and_said() {
    let one = r#"<node id="n"><data><m:MaltegoEntity type="maltego.Phrase"/></data></node>"#;
    let r = read_graph(&with(&one.repeat(MOST_GRAPH_ITEMS + 5)));
    assert_eq!(r.items.len(), MOST_GRAPH_ITEMS);
    assert!(r.partly);

    // A dropped property also drops its value.
    let text = |name: &str, value: &str| {
        format!(r#"<m:Property name="{name}"><m:Value>{value}</m:Value></m:Property>"#)
    };
    let mut many: String = (0..200).map(|i| text(&format!("p{i}"), "")).collect();
    many.push_str(&text("last", "wrong place"));
    let item = |inside: &str| {
        with(&format!(
            r#"<node id="n"><m:MaltegoEntity type="t">{inside}</m:MaltegoEntity></node>"#
        ))
    };
    let r = read_graph(&item(&many));
    assert!(r.partly);
    assert!(r.items[0].properties.iter().all(|p| p.value.is_empty()));

    let r = read_graph(&item(&text("long", &"x".repeat(5000))));
    assert!(r.partly && r.items[0].properties[0].value.is_empty());
    assert!(read_graph(&with(one)[..40]).trouble.is_some());

    // Names count towards the limit. Each of them compresses to a few bytes.
    let name = "n".repeat(200);
    let heavy: String = (0..200)
        .map(|_| format!(r#"<m:Property name="{name}" displayName="{name}"/>"#))
        .collect();
    let nodes = format!(r#"<node id="n"><m:MaltegoEntity type="t">{heavy}</m:MaltegoEntity></node>"#);
    let r = read_graph(&with(&nodes.repeat(500)));
    assert!(r.partly);
    assert!(serde_json::to_vec(&r).unwrap().len() < 64 << 20);
}

proptest! {
    #[test]
    fn no_change_to_a_file_does_harm(at in 0usize..6000, byte: u8, cut in 0usize..6000) {
        for name in ["case.mtgx", "case.graphml"] {
            let mut file = fixture(name);
            let n = file.len();
            file[at % n] = byte;
            file.truncate(n - cut % n);
            let r = read_graph(&file);
            for l in &r.links {
                prop_assert!((l.from as usize) < r.items.len() && (l.to as usize) < r.items.len());
            }
            prop_assert_eq!(r.items.is_empty(), r.trouble.is_some());
        }
    }
}
