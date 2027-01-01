//! Case import. Accepted cases must survive a round trip.
#![no_main]

use libfuzzer_sys::{Corpus, fuzz_target};
use osint_engine::{
    Case, CaseData, ExportOptions, Separator, SystemClock, Table, export_table, preview_table,
};
use osint_store::SqliteCase;
use std::sync::Arc;

const ALL: ExportOptions = ExportOptions {
    notes: true,
    replies: true,
    captures: true,
};

fuzz_target!(init: osint_fuzz::keep_crashes(), |text: &str| -> Corpus {
    // Wrapped in a valid frame, so more input reaches the inner parts.
    let whole = format!(r#"{{"format":"osint-graph-case","version":1,"case":{text}}}"#);
    let _ = CaseData::read(text);
    let Ok(data) = CaseData::read(&whole) else { return Corpus::Reject };
    let Ok(case) = SqliteCase::from_data(Arc::new(SystemClock), &data) else { return Corpus::Keep };
    let out = case.export(ALL).unwrap();
    let again = SqliteCase::from_data(Arc::new(SystemClock), &CaseData::read(&out.write().unwrap()).unwrap()).unwrap();
    assert_eq!(again.export(ALL).unwrap(), out);
    for entity in case.entities(None, u32::MAX).unwrap() {
        for capture in case.entity(entity.id).unwrap().captures {
            case.capture(capture.id).unwrap();
        }
    }
    for table in [Table::Entities, Table::Links, Table::Facts] {
        let text = export_table(&case, table, Separator::Comma).unwrap();
        preview_table(Some(&case), &text, None, None).unwrap();
    }
    Corpus::Keep
});
