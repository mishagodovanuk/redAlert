//! HTTP adapter against a local server.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed test should stop")]

use flate2::{Compression, write::GzEncoder};
use osint_engine::{Dns, Http, HttpReply, HttpRequest, Network, Route, Secret, SecretStore, SourceError};
use osint_model::{Problem, RequestMethod};
use osint_platform::{SessionKeys, Web, keys};
use std::{io::Write, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::mpsc,
};

/// Serves one connection and returns the request.
async fn server(answer: Vec<u8>) -> (u16, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = mpsc::channel(1);
    tokio::spawn(async move {
        let (mut s, _) = listener.accept().await.unwrap();
        let mut asked = Vec::new();
        while !asked.windows(4).any(|w| w == b"\r\n\r\n") {
            let mut part = [0; 4096];
            let n = s.read(&mut part).await.unwrap();
            asked.extend_from_slice(&part[..n]);
        }
        tx.send(String::from_utf8(asked).unwrap()).await.unwrap();
        // The client may close early.
        let _ = s.write_all(&answer).await;
    });
    (port, rx)
}

fn answer(head: &str, body: &[u8]) -> Vec<u8> {
    let head = format!("HTTP/1.1 {head}\r\nContent-Length: {}\r\n\r\n", body.len());
    [head.as_bytes(), body].concat()
}

fn get(url: String, allow_local: bool) -> HttpRequest {
    HttpRequest {
        method: RequestMethod::Get,
        url,
        headers: vec![("X-Key".to_owned(), "k".to_owned())],
        body: None,
        allow_local,
        largest: 100_000,
    }
}

async fn ask(answer: Vec<u8>) -> Result<HttpReply, SourceError> {
    let (port, _asked) = server(answer).await;
    let url = format!("http://127.0.0.1:{port}/a?key=hidden");
    Web::new().unwrap().send(get(url, true)).await
}

fn zipped(size: usize) -> Vec<u8> {
    let mut z = GzEncoder::new(Vec::new(), Compression::best());
    z.write_all(&vec![b' '; size]).unwrap();
    z.finish().unwrap()
}

#[tokio::test]
async fn a_reply_is_passed_on() {
    let (port, mut asked) = server(answer("200 OK", b"hello")).await;
    let url = format!("http://127.0.0.1:{port}/a?b=c");
    let reply = Web::new().unwrap().send(get(url, true)).await.unwrap();
    assert_eq!((reply.status, reply.body.as_slice()), (200, b"hello".as_slice()));
    let asked = asked.recv().await.unwrap().to_ascii_lowercase();
    assert!(asked.starts_with("get /a?b=c http/1.1\r\n"));
    assert!(asked.contains("x-key: k\r\n") && asked.contains("user-agent: osint-graph/"));
    assert!(!asked.contains("referer") && !asked.contains("cookie"));
}

#[tokio::test]
async fn a_source_can_name_the_user_in_place_of_the_app() {
    let (port, mut asked) = server(answer("200 OK", b"")).await;
    let mut q = get(format!("http://127.0.0.1:{port}/"), true);
    q.headers
        .push(("User-Agent".to_owned(), "Sample admin@sample.example".to_owned()));
    Web::new().unwrap().send(q).await.unwrap();
    let asked = asked.recv().await.unwrap().to_ascii_lowercase();
    assert!(asked.contains("user-agent: sample admin@sample.example\r\n"));
    assert_eq!(asked.matches("user-agent:").count(), 1);
}

#[tokio::test]
async fn size_is_counted_after_unpacking() {
    let gzip = "200 OK\r\nContent-Encoding: gzip";
    assert_eq!(
        ask(answer(gzip, &zipped(100_000))).await.unwrap().body.len(),
        100_000
    );
    let bomb = zipped(50_000_000);
    assert!(bomb.len() < 100_000, "it looks small");
    assert_eq!(
        ask(answer(gzip, &bomb)).await.unwrap_err().problem,
        Problem::ReplyTooLarge
    );
}

#[tokio::test]
async fn redirects_are_reported_and_not_followed() {
    let reply = ask(answer("302 Found\r\nLocation: http://127.0.0.1:1/x", b""))
        .await
        .unwrap();
    assert_eq!(
        (reply.status, reply.location.as_deref()),
        (302, Some("http://127.0.0.1:1/x"))
    );
}

#[tokio::test]
async fn how_long_a_reply_is_valid_is_read() {
    let fresh = async |headers: &str| {
        let head = format!("200 OK\r\n{headers}");
        ask(answer(&head, b"x")).await.unwrap().fresh_for
    };
    let seconds = |s| Some(Duration::from_secs(s));
    let sent = "Date: Wed, 21 Oct 2026 07:00:00 GMT\r\n";
    for (headers, expected) in [
        ("Cache-Control: public, max-age=600", seconds(600)),
        ("Cache-Control: max-age=600\r\nAge: 200", seconds(400)),
        ("Cache-Control: max-age=600\r\nAge: 900", seconds(0)),
        ("Cache-Control: max-age=600, no-cache", seconds(0)),
        ("Cache-Control: no-store", seconds(0)),
        ("Cache-Control: max-age=-5", None),
        ("Cache-Control: max-age=99999999999999999999999", None),
        (
            &format!("{sent}Expires: Wed, 21 Oct 2026 08:00:00 GMT"),
            seconds(3600),
        ),
        (
            &format!("{sent}Expires: Wed, 21 Oct 2026 08:00:00 GMT\r\nCache-Control: max-age=5"),
            seconds(5),
        ),
        ("Expires: 0", None),
        ("X: y", None),
    ] {
        assert_eq!(fresh(headers).await, expected, "{headers}");
    }
    let head = "304 Not Modified\r\nETag: W/\"a\"\r\nLast-Modified: Wed, 21 Oct 2026 07:28:00 GMT";
    let reply = ask(answer(head, b"")).await.unwrap();
    assert_eq!(
        (
            reply.status,
            reply.etag.as_deref(),
            reply.last_modified.as_deref()
        ),
        (304, Some("W/\"a\""), Some("Wed, 21 Oct 2026 07:28:00 GMT"))
    );
    let reply = ask(answer("200 OK\r\nLast-Modified: you-7", b"x")).await.unwrap();
    assert_eq!(reply.last_modified, None);
}

#[tokio::test]
async fn waiting_times_are_read() {
    let wait = async |text: &str| {
        let head = format!("429 Too Many\r\nRetry-After: {text}");
        ask(answer(&head, b"slow down")).await.unwrap()
    };
    let reply = wait("47").await;
    assert_eq!(
        (reply.retry_after, reply.body.as_slice()),
        (Some(Duration::from_secs(47)), b"slow down".as_slice())
    );
    assert_eq!(
        wait("Wed, 21 Oct 2015 07:28:00 GMT").await.retry_after,
        Some(Duration::ZERO)
    );
    assert_eq!(wait("soon").await.retry_after, None);
}

#[tokio::test]
async fn failures_name_the_host_and_never_the_address() {
    let cut = b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nshort".to_vec();
    for wrong in [cut, b"nonsense\r\n\r\n".to_vec(), Vec::new()] {
        let e = ask(wrong).await.unwrap_err();
        assert_eq!(e.problem, Problem::Unavailable);
        assert!(!format!("{e:?} {e}").contains("hidden"), "{e:?}");
    }
    // A truncated error page is still a response.
    let reply = ask(b"HTTP/1.1 503 Down\r\nContent-Length: 100\r\n\r\nshort".to_vec()).await;
    assert_eq!(reply.unwrap().status, 503);
}

#[tokio::test]
async fn local_addresses_are_refused_however_they_are_written() {
    let (port, mut asked) = server(answer("200 OK", b"secret")).await;
    let web = Web::new().unwrap();
    for host in [
        "127.0.0.1",
        "localhost",
        "2130706433",
        "0x7f.1",
        "[::1]",
        "[::ffff:127.0.0.1]",
        "0.0.0.0",
        "10.0.0.1",
        "169.254.169.254",
        "[fe80::1]",
        "[fd00::1]",
    ] {
        let e = web
            .send(get(format!("http://{host}:{port}/"), false))
            .await
            .unwrap_err();
        assert_eq!(e.problem, Problem::LocalAddress, "{host}");
    }
    assert!(asked.try_recv().is_err(), "nothing was sent");
    // Pooled connections must not be shared between approved and unapproved sources.
    assert!(
        web.send(get(format!("http://127.0.0.1:{port}/"), true))
            .await
            .is_ok()
    );
    let e = web
        .send(get(format!("http://localhost:{port}/"), false))
        .await
        .unwrap_err();
    assert_eq!(e.problem, Problem::LocalAddress);
}

#[tokio::test]
async fn a_broken_header_is_refused() {
    let web = Web::new().unwrap();
    let mut q = get("https://one.example/".to_owned(), false);
    q.headers = vec![("X".to_owned(), "a\r\nY: b".to_owned())];
    assert_eq!(web.send(q).await.unwrap_err().problem, Problem::NotAccepted);
}

#[test]
fn session_keys_are_kept_apart() {
    let keys = SessionKeys::default();
    keys.set("a", &Secret::new("one".to_owned())).unwrap();
    keys.set("b", &Secret::new("two".to_owned())).unwrap();
    keys.set("a", &Secret::new("three".to_owned())).unwrap();
    assert_eq!(keys.get("a").unwrap().unwrap().reveal(), "three");
    keys.delete("a").unwrap();
    keys.delete("a").unwrap();
    assert!(keys.get("a").unwrap().is_none() && keys.get("b").unwrap().is_some());
    assert!(!keys.is_lasting() && !format!("{keys:?}").contains("two"));
}

#[test]
fn asking_for_a_session_never_opens_the_keychain() {
    assert!(!keys(true).is_lasting());
}

fn through(proxy: String, names: Option<&str>) -> Web {
    let web = Web::new().unwrap();
    let route = Route {
        proxy: Some(proxy),
        dns_over_https: names.map(str::to_owned),
    };
    web.follow(&route).unwrap();
    web
}

#[tokio::test]
async fn a_proxy_gets_every_request_and_looks_up_the_names() {
    let (port, mut asked) = server(answer("200 OK", b"through")).await;
    let web = through(format!("http://127.0.0.1:{port}"), None);
    let url = "http://name.invalid/a";
    let reply = web.send(get(url.to_owned(), false)).await.unwrap();
    assert_eq!(reply.body, b"through");
    let asked = asked.recv().await.unwrap();
    assert!(
        asked.starts_with("GET http://name.invalid/a HTTP/1.1\r\n"),
        "{asked}"
    );
}

#[tokio::test]
async fn a_proxy_opens_no_way_into_the_local_network() {
    let (port, mut asked) = server(answer("200 OK", b"through")).await;
    let web = through(format!("http://127.0.0.1:{port}"), None);
    for host in ["localhost", "router", "nas.lan"] {
        let url = format!("http://{host}/a");
        let e = web.send(get(url, false)).await.unwrap_err();
        assert_eq!(e.problem, Problem::LocalAddress, "{host}");
        assert_eq!(e.detail.as_deref(), Some(format!("http://{host}").as_str()));
    }
    assert!(asked.try_recv().is_err());
    let approved = web.send(get("http://nas.lan/a".to_owned(), true)).await;
    assert_eq!(approved.unwrap().body, b"through");
}

#[tokio::test]
async fn a_socks_proxy_gets_the_name_and_not_its_address() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let asked = tokio::spawn(async move {
        let (mut s, _) = listener.accept().await.unwrap();
        let mut hello = [0; 64];
        let _ = s.read(&mut hello).await.unwrap();
        s.write_all(&[5, 0]).await.unwrap();
        let mut connect = vec![0; 256];
        let n = s.read(&mut connect).await.unwrap();
        connect.truncate(n);
        connect
    });
    let web = through(format!("socks5://127.0.0.1:{port}"), None);
    let url = "https://name.invalid/a".to_owned();
    let e = web.send(get(url, false)).await.unwrap_err();
    assert_eq!(
        e.problem,
        Problem::NotCovered,
        "it never goes out directly instead"
    );
    let asked = asked.await.unwrap();
    assert_eq!(&asked[..5], &[5, 1, 0, 3, 12], "3 is a name of 12 letters");
    assert_eq!(&asked[5..17], b"name.invalid");
}

#[tokio::test]
async fn nothing_goes_past_a_proxy_that_does_not_work() {
    let (port, mut asked) = server(answer("200 OK", b"direct")).await;
    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let nobody = closed.local_addr().unwrap().port();
    drop(closed);
    let web = through(format!("http://127.0.0.1:{nobody}"), None);
    let url = format!("http://127.0.0.1:{port}/");
    let refused = web.send(get(url.clone(), true)).await.unwrap_err();
    assert_eq!(refused.problem, Problem::NotCovered);
    let local = web.send(get(url.clone(), false)).await.unwrap_err();
    assert_eq!(
        local.problem,
        Problem::LocalAddress,
        "a proxy does not make it public"
    );
    for servers in [vec![], vec!["127.0.0.1".parse().unwrap()]] {
        let e = web.query(&servers, "example.com", "A").await.unwrap_err();
        assert_eq!(
            e.problem,
            Problem::NotCovered,
            "names would tell what is looked at"
        );
    }
    web.stop();
    let stopped = web.send(get(url.clone(), true)).await.unwrap_err();
    assert_eq!(stopped.problem, Problem::NotCovered);
    assert!(asked.try_recv().is_err(), "nobody was asked directly");

    let bad = Route {
        proxy: Some("ftp://127.0.0.1".to_owned()),
        dns_over_https: None,
    };
    assert!(web.follow(&bad).is_err());
    let still = web.send(get(url.clone(), true)).await.unwrap_err();
    assert_eq!(still.problem, Problem::NotCovered, "a bad route changes nothing");
    web.follow(&Route::default()).unwrap();
    assert_eq!(web.send(get(url, true)).await.unwrap().body, b"direct");
}

#[tokio::test]
async fn names_are_asked_through_the_proxy() {
    let (port, mut asked) = server(answer("403 No", b"")).await;
    let web = through(
        format!("http://127.0.0.1:{port}"),
        Some("https://dns.invalid/dns-query"),
    );
    let e = web.query(&[], "example.com", "A").await;
    assert!(e.is_err());
    let asked = asked.recv().await.unwrap();
    assert!(asked.starts_with("CONNECT dns.invalid:443 "), "{asked}");
    assert!(!asked.contains("example.com"));
}
