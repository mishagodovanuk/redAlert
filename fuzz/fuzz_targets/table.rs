//! CSV import. The guessed plan must be valid and stable.
#![no_main]

use libfuzzer_sys::fuzz_target;
use osint_engine::{Column, preview_table};

fuzz_target!(init: osint_fuzz::keep_crashes(), |text: &str| {
    let Ok(first) = preview_table(None, text, None, None) else { return };
    if !first.plan.columns.contains(&Column::Value) {
        return assert_eq!(first.total, 0);
    }
    let names_fit = first.plan.columns.iter().all(|c| !matches!(c, Column::Property { name } if name.len() > 200));
    match preview_table(None, text, Some(first.plan.clone()), None) {
        Ok(again) => assert_eq!(again, first),
        Err(_) => assert!(!names_fit),
    }
});
