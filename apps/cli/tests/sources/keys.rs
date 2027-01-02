//! Limits of sources that share a key.
use super::*;

const A: &str = "https://a.example/";
const B: &str = "https://b.example/";

fn keyed(name: &str, page: &str, key: &str, per_day: u32) -> Value {
    let mut record = own(page);
    record["name"] = name.into();
    record["auth"] = json!({"credential": key, "place": "header", "name": "X-Key"});
    record["limits"] = json!({"retries": 0, "per_second": 100, "per_day": per_day});
    record
}

async fn add_key(lab: &Lab, name: &str) -> Value {
    let args = json!({"name": name, "secret": KEY, "hosts": [A, B]});
    lab.call("credential.add", args).await
}

/// Requests left today, and the others with the same key.
async fn left(lab: &Lab, source: &str) -> (u64, Value) {
    let mut quotas = lab.call("source.quota", json!({"sources": [source]})).await;
    let left = quotas[0]["allowances"][0]["left"].as_u64().unwrap();
    (left, quotas[0]["shared_with"].take())
}

async fn lab_with(per_day: (u32, u32)) -> (Lab, String, String) {
    let lab = Lab::new().await;
    lab.net.page(A, ok(NAMES));
    lab.net.page(B, ok(NAMES));
    add_key(&lab, "Shared").await;
    let a = lab.add(keyed("A", A, "Shared", per_day.0)).await;
    let b = lab.add(keyed("B", B, "Shared", per_day.1)).await;
    (lab, a, b)
}

#[tokio::test]
async fn sources_with_one_key_are_counted_together() {
    let (mut lab, a, b) = lab_with((5, 5)).await;
    for n in 0..3 {
        let job = lab.run(&a, "domain", &format!("a{n}.example")).await;
        assert_eq!(job["outcome"], "found", "{job}");
    }
    assert_eq!(left(&lab, &a).await, (2, json!(["B"])));
    assert_eq!(left(&lab, &b).await, (2, json!(["A"])));

    lab.api = open(lab.folder.path(), &lab.net);
    lab.call("case.open", json!({"name": "a"})).await;
    assert_eq!(left(&lab, &b).await.0, 2, "after a restart");
    let keys = lab.call("credential.list", Value::Null).await;
    let key = keys["credentials"][0]["id"].clone();
    lab.call("credential.update", json!({"credential": key, "secret": KEY}))
        .await;

    lab.net.asked();
    for (n, problem) in [
        Value::Null,
        Value::Null,
        "rate_limited".into(),
        "rate_limited".into(),
    ]
    .into_iter()
    .enumerate()
    {
        let job = lab.run(&b, "domain", &format!("b{n}.example")).await;
        assert_eq!(job["problem"], problem, "{job}");
    }
    assert_eq!(lab.net.asked().len(), 2);

    // A copy brings the key along.
    let copy = lab.add(lab.record(&a).await).await;
    assert_eq!(left(&lab, &copy).await.0, 0);

    // Each one alone, and back.
    let alone = |on: bool| json!({"credential": key, "together": on});
    lab.call("credential.update", alone(false)).await;
    assert_eq!(left(&lab, &a).await, (2, json!([])));
    assert_eq!(left(&lab, &b).await, (3, json!([])));
    assert_eq!(left(&lab, &copy).await.0, 5);
    lab.run(&b, "domain", "alone.example").await;
    lab.call("credential.update", alone(true)).await;
    assert_eq!(left(&lab, &a).await.0, 0);

    // Another key has its own count.
    add_key(&lab, "Other").await;
    let base = lab.call("source.get", json!({"source": b})).await["row"]["revision"].take();
    let args = json!({"source": b, "base": base, "record": keyed("B", B, "Other", 5)});
    lab.call("source.update", args).await;
    assert_eq!(left(&lab, &b).await, (5, json!([])));
}

#[tokio::test]
async fn a_strict_limit_does_not_shorten_the_count_of_the_others() {
    let (lab, a, b) = lab_with((1, 4)).await;
    for n in 0..3 {
        lab.run(&b, "domain", &format!("b{n}.example")).await;
    }
    assert_eq!(left(&lab, &a).await.0, 0);
    let job = lab.run(&a, "domain", "a.example").await;
    assert_eq!(job["problem"], "rate_limited");
    assert_eq!(left(&lab, &b).await.0, 1);
}

#[tokio::test]
async fn two_sources_never_both_take_the_last_request() {
    let (lab, a, b) = lab_with((1, 1)).await;
    lab.net.asked();
    let (one, other) = tokio::join!(
        lab.run(&a, "domain", "a.example"),
        lab.run(&b, "domain", "b.example")
    );
    let failed = [&one, &other].map(|j| j["problem"] == "rate_limited");
    assert!(failed[0] != failed[1], "{one} {other}");
    assert_eq!(lab.net.asked().len(), 1);
}

#[tokio::test]
async fn a_pause_holds_for_every_source_with_the_key() {
    let (lab, a, b) = lab_with((5, 5)).await;
    let busy = HttpReply {
        retry_after: Some(Duration::from_secs(3600)),
        ..status(429)
    };
    lab.net.page(A, busy);
    lab.run(&a, "domain", "a.example").await;
    lab.net.asked();
    let job = lab.run(&b, "domain", "b.example").await;
    assert_eq!(job["problem"], "rate_limited");
    assert!(lab.net.asked().is_empty());
}

#[tokio::test]
async fn an_optional_key_that_is_missing_shares_nothing() {
    let (lab, a, _) = lab_with((5, 5)).await;
    let mut record = keyed("C", A, "Nobody", 5);
    record["auth"]["optional"] = true.into();
    let c = lab.add(record).await;
    lab.run(&a, "domain", "a.example").await;
    let job = lab.run(&c, "domain", "c.example").await;
    assert_eq!(job["outcome"], "found", "{job}");
    assert_eq!(left(&lab, &c).await, (4, json!([])));
}
