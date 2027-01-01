//! Maltego graphs. Links must have both ends, and an empty result must have a reason.
#![no_main]

use libfuzzer_sys::fuzz_target;
use osint_engine::{MOST_GRAPH_ITEMS, MOST_GRAPH_LINKS};

fuzz_target!(init: osint_fuzz::keep_crashes(), |file: &[u8]| {
    let read = osint_files::read_graph(file);
    assert!(read.items.len() <= MOST_GRAPH_ITEMS && read.links.len() <= MOST_GRAPH_LINKS);
    assert_eq!(read.items.is_empty(), read.trouble.is_some());
    for l in &read.links {
        assert!((l.from as usize) < read.items.len() && (l.to as usize) < read.items.len());
    }
    assert!(read.items.iter().all(|i| i.graph < read.graphs && i.at.is_none_or(|(x, y)| x.is_finite() && y.is_finite())));
});
