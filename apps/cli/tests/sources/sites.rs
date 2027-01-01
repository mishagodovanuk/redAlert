//! Site checks with made-up sites and names.

use super::*;

const NAME: &str = "olena_prykladenko";
const SITE: &str = "https://guild.example";

/// A site with profiles under `/u/`.
fn site(rules: &Value) -> Value {
    let mut site = json!({"page": "https://guild.example/u/{{input.value}}"});
    site.as_object_mut()
        .unwrap()
        .extend(rules.as_object().unwrap().clone());
    json!({
        "name": "Guild", "kind": "site",
        "input": {"types": ["username"], "pattern": "^[a-z0-9_]{3,20}$"},
        "requests": [{"id": "main", "url": "https://guild.example/u/{{input.value}}"}],
        "site": site,
        "mapping": [
            {"id": "account", "each": "$", "value": "$.page", "type": "account", "relation": "has_account", "confidence": "possible"},
            {"each": "$", "value": "$.site", "property": "site", "from": "account", "confidence": "possible"},
        ],
        "limits": {"retries": 0},
    })
}

/// Looks up a name on a site with these responses for the name and for anything else.
async fn check(rules: Value, theirs: HttpReply, others: HttpReply) -> (Lab, Value) {
    let lab = Lab::new().await;
    lab.net.page(SITE, others);
    lab.net.page(&format!("{SITE}/u/{NAME}"), theirs);
    let id = lab.add(site(&rules)).await;
    let end = lab.run(&id, "username", NAME).await;
    (lab, end)
}

fn moved() -> HttpReply {
    to(302, "https://guild.example/")
}

#[tokio::test]
async fn an_account_is_found_in_each_way_a_site_can_say_so() {
    let page = || ok("<title>Olena</title> Joined in 2020");
    let ways = [
        (json!({}), page(), status(404)),
        (
            json!({"missing_texts": ["No such member"]}),
            page(),
            ok("<h1>no such member</h1>"),
        ),
        (json!({"found_texts": ["joined in"]}), page(), ok("Welcome")),
        (json!({"moved_is_missing": true}), page(), moved()),
    ];
    for (rules, theirs, others) in ways {
        let shown = rules.to_string();
        let (lab, end) = check(rules, theirs, others).await;
        assert_eq!(end["outcome"], "found", "{shown}: {end}");
        let account = format!("{SITE}/u/{NAME}");
        assert_eq!(lab.links().await, [format!("{NAME} has_account {account}")]);
        assert_eq!(lab.properties(&account).await, ["site=Guild"]);
        let links = lab.call("link.list", json!({})).await;
        let claims = lab.call("link.claims", json!({"link": links[0]["id"]})).await;
        assert_eq!(claims[0]["confidence"], "possible", "the same name is no proof");
        // The page and the name used for verification are kept.
        let reply = lab.call("claim.reply", json!({"claim": claims[0]["id"]})).await;
        let reply = reply.to_string();
        assert!(
            reply.contains("Joined in 2020") && reply.contains("not_found"),
            "{reply}"
        );
        let asked = lab.net.asked();
        assert_eq!(asked.len(), 2, "once for the name and once for nobody");
        assert!(asked[0].url.ends_with(NAME) && !asked[1].url.contains(NAME));
    }
}

#[tokio::test]
async fn no_account_is_one_request_and_no_result() {
    for (rules, theirs) in [
        (json!({}), status(404)),
        (json!({}), status(410)),
        (json!({"missing_texts": ["No such member"]}), ok("No such member")),
        (json!({"moved_is_missing": true}), moved()),
    ] {
        let (lab, end) = check(rules, theirs, ok("anything")).await;
        assert_eq!(end["outcome"], "nothing_found", "{end}");
        assert!(lab.links().await.is_empty());
        assert_eq!(lab.net.asked().len(), 1);
    }
}

#[tokio::test]
async fn a_site_that_finds_everybody_is_not_believed() {
    let home = "<h1>Please sign in</h1>";
    let (lab, end) = check(json!({}), ok(home), ok(home)).await;
    assert_eq!(end["outcome"], "could_not_check", "{end}");
    assert_eq!(end["problem"], "finds_anything", "{end}");
    assert!(lab.links().await.is_empty(), "nothing gets into the case");
}

#[tokio::test]
async fn a_refusal_is_not_the_same_as_no_account() {
    let riddle = || ok("<title>Just a moment...</title>");
    let own = json!({"blocked_texts": ["Not in your country"]});
    for (rules, theirs, problem) in [
        (json!({}), status(403), "refused"),
        (json!({}), riddle(), "refused"),
        (own.clone(), ok("not in your country"), "refused"),
        // The text takes precedence over the status.
        (
            own,
            HttpReply {
                status: 404,
                ..ok("not in your country")
            },
            "refused",
        ),
        (json!({}), status(429), "rate_limited"),
        (json!({}), status(503), "unavailable"),
        (
            json!({"found_texts": ["Joined"], "missing_texts": ["No such"]}),
            ok("New design"),
            "bad_reply",
        ),
    ] {
        let (lab, end) = check(rules, theirs, status(404)).await;
        assert_eq!(end["outcome"], "could_not_check", "{end}");
        assert_eq!(end["problem"], problem, "{end}");
        assert!(lab.links().await.is_empty());
    }
    // Found, but the verification was inconclusive.
    let (lab, end) = check(json!({}), ok("Joined"), riddle()).await;
    assert_eq!(end["outcome"], "could_not_check", "{end}");
    assert!(lab.links().await.is_empty());
}

#[tokio::test]
async fn a_name_the_site_does_not_allow_is_not_sent() {
    let lab = Lab::new().await;
    lab.net.page(SITE, ok("anything"));
    let id = lab.add(site(&json!({}))).await;
    for name in ["ab", "olena.prykladenko", "a_name_that_is_far_too_long_for_it"] {
        let end = lab.run(&id, "username", name).await;
        assert_eq!(end["problem"], "not_accepted", "{name}: {end}");
    }
    assert!(lab.net.asked().is_empty());
}

#[tokio::test]
async fn a_part_of_the_name_does_not_get_into_the_second_question() {
    let lab = Lab::new().await;
    lab.net.page(SITE, status(404));
    lab.net.page(&format!("{SITE}/u/olena"), ok("Olena"));
    let mut record = site(&json!({}));
    record["input"]["pattern"] = "^(?P<first>[a-z]+)$".into();
    record["requests"][0]["url"] = format!("{SITE}/u/{{{{input.first}}}}?n={{{{input.value}}}}").into();
    let id = lab.add(record).await;
    let end = lab.run(&id, "username", "olena").await;
    assert_eq!(end["outcome"], "found", "{end}");
    let asked = lab.net.asked();
    assert_eq!(asked.len(), 2);
    assert!(!asked[1].url.contains("olena"), "{}", asked[1].url);
}

#[tokio::test]
async fn the_users_own_name_for_nobody_is_used() {
    let (lab, end) = check(json!({"nobody": "nobody_at_all"}), ok("Joined"), status(404)).await;
    assert_eq!(end["outcome"], "found", "{end}");
    assert!(lab.net.asked()[1].url.ends_with("/nobody_at_all"));
}

#[tokio::test]
async fn what_could_not_work_is_named_before_it_is_saved() {
    let lab = Lab::new().await;
    let flaws = async |change: fn(&mut Value)| {
        let mut record = site(&json!({}));
        change(&mut record);
        let e = lab.fails("source.add", json!({"record": record})).await;
        e.to_string()
    };
    type Case = (fn(&mut Value), &'static str, &'static str);
    let cases: [Case; 9] = [
        (|r| r["site"]["page"] = json!(SITE), "site.page", "no_value"),
        (
            |r| r["requests"][0]["url"] = json!(SITE),
            "requests[0].url",
            "no_value",
        ),
        (
            |r| r["site"]["missing_texts"] = json!([" "]),
            "site.missing_texts[0]",
            "missing",
        ),
        (
            |r| r["site"]["found_texts"] = json!(["{{other}}"]),
            "site.found_texts[0]",
            "bad_placeholder",
        ),
        (
            |r| r["input"]["pattern"] = json!("^[0-9]{6}$"),
            "site.nobody",
            "missing",
        ),
        (
            |r| r["site"]["nobody"] = json!("No Body"),
            "site.nobody",
            "bad_value",
        ),
        (
            |r| r["input"]["types"] = json!(["email"]),
            "input.types",
            "bad_value",
        ),
        (|r| r["site"] = Value::Null, "site", "missing"),
        (|r| r["kind"] = json!("http"), "site", "not_for_this_kind"),
    ];
    for (change, field, flaw) in cases {
        let e = flaws(change).await;
        let has = e.contains(&format!("\"{field}\"")) && e.contains(&format!("\"{flaw}\""));
        assert!(has, "{field} {flaw}: {e}");
    }
}
