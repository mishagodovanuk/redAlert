//! Online map tiles: opt-in, cached, and purged when turned off.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a failed test should stop")]

use osint_engine::{
    Clock, Engine, Http, HttpReply, HttpRequest, LibraryError, OnlineMap, Pending, Ports, Problem, Secret,
    SourceError, TileAt,
};
use osint_library::LibraryFile;
use osint_store::{CaseFolder, ReplyFile};
use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicI64, Ordering::SeqCst},
    },
    time::Duration,
};

const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\n made up";
const DAY: i64 = 24 * 60 * 60 * 1000;

#[derive(Default)]
struct Service {
    asked: Mutex<Vec<HttpRequest>>,
    answer: Mutex<Option<HttpReply>>,
    door: tokio::sync::Mutex<()>,
}
struct Wire(Arc<Service>);
impl Http for Wire {
    fn send(&self, q: HttpRequest) -> Pending<'_, Result<HttpReply, SourceError>> {
        self.0.asked.lock().unwrap().push(q);
        Box::pin(async {
            drop(self.0.door.lock().await);
            let answer = self.0.answer.lock().unwrap().clone();
            answer.ok_or_else(|| Problem::Unavailable.into())
        })
    }
}
struct Time(AtomicI64);
impl Clock for Time {
    fn now(&self) -> i64 {
        self.0.load(SeqCst)
    }
}

struct Lab {
    engine: Arc<Engine>,
    service: Arc<Service>,
    time: Arc<Time>,
    folder: tempfile::TempDir,
}

fn start(folder: &Path, service: &Arc<Service>, time: &Arc<Time>) -> Arc<Engine> {
    Arc::new(Engine::new(Ports {
        cases: Some(Box::new(CaseFolder::new(folder.join("cases")))),
        library: Some(Arc::new(
            LibraryFile::open(&folder.join("library.sqlite")).unwrap(),
        )),
        http: Some(Arc::new(Wire(Arc::clone(service)))),
        map_cache: Some(Arc::new(ReplyFile::open(&folder.join("map.sqlite")).unwrap())),
        clock: Some(Arc::clone(time) as Arc<dyn Clock>),
        ..Ports::default()
    }))
}

fn lab() -> Lab {
    let folder = tempfile::tempdir().unwrap();
    let service = Arc::new(Service::default());
    *service.answer.lock().unwrap() = Some(reply(200, PICTURE));
    let time = Arc::new(Time(AtomicI64::new(100 * DAY)));
    let engine = start(folder.path(), &service, &time);
    Lab {
        engine,
        service,
        time,
        folder,
    }
}

fn reply(status: u16, body: &[u8]) -> HttpReply {
    HttpReply {
        status,
        body: body.to_vec(),
        ..HttpReply::default()
    }
}

fn service() -> OnlineMap {
    OnlineMap {
        on: true,
        address: "https://tiles.example/{z}/{x}/{y}.png".to_owned(),
        credit: "Somebody".to_owned(),
        credit_page: None,
        deepest: 19,
    }
}

const AT: TileAt = TileAt { z: 3, x: 4, y: 2 };

impl Lab {
    fn asked(&self) -> usize {
        self.service.asked.lock().unwrap().len()
    }
    fn answers(&self, r: Option<HttpReply>) {
        *self.service.answer.lock().unwrap() = r;
    }
    fn later(&self, ms: i64) {
        self.time.0.fetch_add(ms, SeqCst);
    }
}

fn problem(r: Result<Arc<[u8]>, LibraryError>) -> Problem {
    match r {
        Err(LibraryError::Download(e)) => e.problem,
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn nobody_is_asked_before_a_yes_and_everything_is_forgotten_after_a_no() {
    let l = lab();
    assert!(matches!(l.engine.tile(AT).await, Err(LibraryError::NotAllowed)));
    assert_eq!(l.asked(), 0);

    l.engine.set_online_map(&service()).await.unwrap();
    assert_eq!(l.asked(), 0, "a yes alone asks for nothing");
    assert_eq!(&*l.engine.tile(AT).await.unwrap(), PICTURE);
    {
        let asked = l.service.asked.lock().unwrap();
        assert_eq!(asked[0].url, "https://tiles.example/3/4/2.png");
        assert!(!asked[0].allow_local && asked[0].headers.is_empty());
    }

    // Cached for a week, across restarts.
    l.engine.tile(AT).await.unwrap();
    let again = start(l.folder.path(), &l.service, &l.time);
    l.later(7 * DAY - 1);
    again.tile(AT).await.unwrap();
    assert_eq!(l.asked(), 1);
    l.later(1);
    again.tile(AT).await.unwrap();
    assert_eq!(l.asked(), 2);

    let off = OnlineMap {
        on: false,
        ..service()
    };
    again.set_online_map(&off).await.unwrap();
    assert!(again.tile(AT).await.is_err());
    again.set_online_map(&service()).await.unwrap();
    again.tile(AT).await.unwrap();
    assert_eq!(l.asked(), 3, "the kept picture is gone");
}

#[tokio::test]
async fn what_arrives_after_a_no_is_not_kept() {
    let l = lab();
    l.engine.set_online_map(&service()).await.unwrap();
    let door = l.service.door.lock().await;
    let engine = Arc::clone(&l.engine);
    let waiting = tokio::spawn(async move { engine.tile(AT).await });
    while l.asked() == 0 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    l.engine.set_online_map(&OnlineMap::default()).await.unwrap();
    drop(door);
    drop(waiting.await.unwrap());
    l.engine.set_online_map(&service()).await.unwrap();
    l.engine.tile(AT).await.unwrap();
    assert_eq!(l.asked(), 2);
}

#[tokio::test]
async fn a_service_that_refuses_is_left_alone_for_a_while() {
    let l = lab();
    l.engine.set_online_map(&service()).await.unwrap();
    l.answers(Some(HttpReply {
        retry_after: Some(Duration::from_secs(120)),
        ..reply(429, b"")
    }));
    assert_eq!(problem(l.engine.tile(AT).await), Problem::Refused);
    l.answers(Some(reply(200, PICTURE)));
    l.later(119_000);
    assert_eq!(problem(l.engine.tile(AT).await), Problem::RateLimited);
    assert_eq!(l.asked(), 1);
    l.later(1_000);
    assert!(l.engine.tile(AT).await.is_ok());

    // A single missing or invalid tile doesn't block the provider.
    for body in [reply(404, b""), reply(200, b"<html>Sign in</html>")] {
        l.answers(Some(body));
        assert_eq!(
            problem(l.engine.tile(TileAt { x: 5, ..AT }).await),
            Problem::BadReply
        );
    }
    l.answers(None);
    assert_eq!(
        problem(l.engine.tile(TileAt { x: 6, ..AT }).await),
        Problem::Unavailable
    );
    assert_eq!(l.asked(), 5);
    // Cached tiles are still available.
    assert!(l.engine.tile(AT).await.is_ok());
}

#[tokio::test]
async fn a_case_with_a_password_leaves_no_picture_on_the_disk() {
    let l = lab();
    l.engine.set_online_map(&service()).await.unwrap();
    let password = Secret::new("a long test password".to_owned());
    l.engine.create_case("Closed", Some(&password)).await.unwrap();
    l.engine.tile(AT).await.unwrap();
    l.engine.tile(AT).await.unwrap();
    assert_eq!(l.asked(), 1, "it is held in memory");
    l.engine.close_case().await.unwrap();
    l.engine.tile(AT).await.unwrap();
    assert_eq!(l.asked(), 2, "and only there");

    // Deleting a case purges the whole tile cache.
    l.engine.tile(AT).await.unwrap();
    assert_eq!(l.asked(), 2);
    l.engine.delete_case("Closed").await.unwrap();
    l.engine.tile(AT).await.unwrap();
    assert_eq!(l.asked(), 3);
}

#[tokio::test]
async fn no_more_than_six_are_asked_for_at_once() {
    let l = lab();
    l.engine.set_online_map(&service()).await.unwrap();
    let door = l.service.door.lock().await;
    let all: Vec<_> = (0..20)
        .map(|x| {
            let engine = Arc::clone(&l.engine);
            tokio::spawn(async move { engine.tile(TileAt { z: 5, x, y: 0 }).await })
        })
        .collect();
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(l.asked(), 6);
    drop(door);
    for one in all {
        assert!(one.await.unwrap().is_ok());
    }
    assert_eq!(l.asked(), 20);
}
