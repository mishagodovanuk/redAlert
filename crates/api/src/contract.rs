//! Contract tests run by every shell, to keep logic out of the shells.

use serde_json::Value;

const CASES: &str = include_str!("../contract-cases.json");

/// Runs all contract cases through `call`, in order.
///
/// The cases form one session on an app without case files. Expected objects may omit fields.
#[expect(
    clippy::panic,
    clippy::expect_used,
    reason = "this is a test helper, a mismatch must fail the test"
)]
pub fn check(mut call: impl FnMut(Value) -> Result<Value, Value>) {
    let cases: Vec<Value> = serde_json::from_str(CASES).expect("the case file is valid JSON");
    assert!(!cases.is_empty(), "there are contract cases");
    for case in cases {
        let (field, answer) = match call(case["request"].clone()) {
            Ok(v) => ("ok", v),
            Err(e) => ("error", e),
        };
        let expected = &case[field];
        if expected.is_null() || !covers(&answer, expected) {
            panic!("case {}: got {field} {answer}", case["name"]);
        }
    }
}

fn covers(answer: &Value, expected: &Value) -> bool {
    match (answer, expected) {
        (Value::Object(a), Value::Object(e)) => e.iter().all(|(k, v)| a.get(k).is_some_and(|x| covers(x, v))),
        (Value::Array(a), Value::Array(e)) => {
            a.len() == e.len() && a.iter().zip(e).all(|(a, e)| covers(a, e))
        }
        _ => answer == expected,
    }
}
