//! Desktop shell. Forwards commands between the webview and `osint-api`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ask;

use osint_api::{Api, ApiError, BrowserReply, ErrorCode, LARGEST_BROWSER_MESSAGE, Response};
use osint_browser::{Door, Links};
use osint_engine::{
    BrowserLinks, Consent, Engine, FileReader, Http, Kinds, Library, Network, Ports, ReplyCache, ScriptHost,
};
use osint_files::Reader;
use osint_kinds::AllKinds;
use osint_library::LibraryFile;
use osint_platform::{Web, keys};
use osint_plugins::Scripts;
use osint_store::{CaseFolder, ListFile, ReplyFile};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};
use tauri::{AppHandle, Manager, RunEvent, State, UserAttentionType, WebviewWindow, WindowEvent};

/// Single entry point for all operations. Async, so slow I/O doesn't freeze the window.
#[tauri::command]
async fn call(api: State<'_, Api>, request: serde_json::Value) -> Result<Response, ApiError> {
    api.call(request).await
}

/// Opens a page of a source in the browser.
///
/// The URL is built here and never taken from the webview, so injected content can't use it to exfiltrate
/// data.
#[tauri::command]
async fn open_page(
    api: State<'_, Api>,
    source: String,
    input: Option<serde_json::Value>,
    page: serde_json::Value,
) -> Result<(), ApiError> {
    let request = serde_json::json!({ "op": "source.link", "args": { "source": source, "input": input, "page": page } });
    match api.call(request).await? {
        Response::SourceLink(url) => open_in_browser(url),
        _ => Err(ErrorCode::NotAllowed.into()),
    }
}

/// Opens the homepage of the tile provider.
#[tauri::command]
async fn open_credit(api: State<'_, Api>) -> Result<(), ApiError> {
    match api.call(serde_json::json!({ "op": "map.get" })).await? {
        Response::MapGet(map) => open_in_browser(map.credit_page.unwrap_or_default()),
        _ => Err(ErrorCode::NotAllowed.into()),
    }
}

/// Opens an address from the reply of a source, such as the official entry of a list.
#[tauri::command]
async fn open_claim(api: State<'_, Api>, claim: serde_json::Value) -> Result<(), ApiError> {
    match api
        .call(serde_json::json!({ "op": "claim.page", "args": { "claim": claim } }))
        .await?
    {
        Response::ClaimPage(url) => open_in_browser(url),
        _ => Err(ErrorCode::NotAllowed.into()),
    }
}

/// Opens the page with all versions of the app.
#[tauri::command]
async fn open_releases(api: State<'_, Api>) -> Result<(), ApiError> {
    match api.call(serde_json::json!({ "op": "app.page" })).await? {
        Response::AppPage(url) => open_in_browser(url),
        _ => Err(ErrorCode::NotAllowed.into()),
    }
}

fn open_in_browser(url: String) -> Result<(), ApiError> {
    if url.starts_with("https://") || url.starts_with("http://") {
        return open::that_detached(url).map_err(|_| ErrorCode::NotAllowed.into());
    }
    Err(ErrorCode::NotAllowed.into())
}

#[derive(Default)]
struct Unsaved {
    is: AtomicBool,
    /// The page has been asked to close and hasn't answered yet.
    asked: AtomicBool,
}

impl Unsaved {
    /// Whether to wait for the page before closing. If it ignored the last request, it is stuck, so close
    /// anyway.
    fn holds(&self) -> bool {
        self.is.load(Relaxed) && !self.asked.swap(true, Relaxed)
    }
    /// Any message proves that the page is responsive.
    fn set(&self, on: bool) {
        self.is.store(on, Relaxed);
        self.asked.store(false, Relaxed);
    }
}

/// Reports unsaved changes. If there are any, closing asks the page first.
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "commands get their arguments this way"
)]
fn keep_open(unsaved: State<'_, Unsaved>, on: bool) {
    unsaved.set(on);
}

/// Closes without asking.
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "commands get their arguments this way"
)]
fn close_window(window: WebviewWindow) -> Result<(), ApiError> {
    window.destroy().map_err(|_| ErrorCode::NotAllowed.into())
}

/// Data folder of a separate test instance, `None` for the normal app.
fn own_folder() -> Option<PathBuf> {
    std::env::var_os("OSINT_CASES")
        .filter(|f| !f.is_empty())
        .map(PathBuf::from)
}

/// Native messaging host, started by the browser. Forwards one message and exits without opening a window.
fn relay(app: &str, ours: bool) -> std::io::Result<()> {
    if !ours {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    let folder = own_folder()
        .map(|f| f.join(".library"))
        .or_else(|| osint_browser::home(app));
    let answer = |r: BrowserReply| r.write();
    osint_browser::relay(
        folder.as_deref(),
        LARGEST_BROWSER_MESSAGE,
        &answer(BrowserReply::Closed),
        &answer(BrowserReply::TooLarge),
    )
}

/// Listens for the browser add-on. Optional, everything else works without it.
fn hear_browsers(app: &AppHandle, folder: PathBuf) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let Ok(door) = Door::open(&folder) else { return };
        let hear = move |message: &[u8]| {
            let reply = app.state::<Api>().from_browser(message);
            if reply == BrowserReply::Waiting
                && let Some(window) = app.get_webview_window("main")
            {
                // The user is in the browser, so only flash the taskbar.
                let _ = window.request_user_attention(Some(UserAttentionType::Informational));
            }
            reply.write()
        };
        let _ = door.answer(LARGEST_BROWSER_MESSAGE, hear).await;
    });
}

fn main() -> tauri::Result<()> {
    // Child process for reading a file. No window.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == osint_files::ARGUMENT)
    {
        return osint_files::serve().map_err(Into::into);
    }
    let context = tauri::generate_context!();
    if let Some(ours) = osint_browser::asked_by(std::env::args_os().nth(1).as_deref()) {
        return relay(&context.config().identifier, ours).map_err(Into::into);
    }
    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            call,
            open_page,
            open_claim,
            open_credit,
            open_releases,
            keep_open,
            close_window
        ])
        .build(context)?;
    let own = own_folder();
    let (folder, cache_folder, data) = match own.clone() {
        Some(f) => (f.clone(), f.join(".cache"), f.join(".library")),
        // Separate folders, because Documents is often synced to a cloud.
        _ => (
            app.path().document_dir()?.join("OSINT Graph"),
            app.path().app_cache_dir()?,
            app.path().app_data_dir()?,
        ),
    };
    // The cache is optional.
    let cache = ReplyFile::open(&cache_folder.join("replies.sqlite"));
    let map_cache = ReplyFile::open(&cache_folder.join("map.sqlite"));
    // Cases still work without the library or network. Source operations report what is missing.
    let library = LibraryFile::open(&data.join("library.sqlite"));
    let web = Web::new().ok().map(Arc::new);
    // Only list sources need it.
    let lists = ListFile::open(&cache_folder.join("lists.sqlite"));
    let kinds = web.clone().map(|web| AllKinds::new(web.clone(), web));
    let kinds = match (kinds, lists) {
        (Some(k), Ok(l)) => Some(k.with_lists(Arc::new(l))),
        (k, _) => k,
    };
    let session = std::env::var_os("OSINT_KEYS").is_some_and(|k| k == "session");
    let addon = app.path().resource_dir().ok().map(|r| r.join("addon"));
    // An AppImage is mounted at a new path each time, so a browser couldn't find it again.
    let fixed = std::env::var_os("APPIMAGE").is_none();
    let browsers = Links::new(data.clone(), addon)
        .ok()
        .filter(|_| fixed)
        .map(|links| {
            // The browser would start the normal app, which doesn't use this folder.
            if own.is_some() { links.apart() } else { links }
        });
    app.manage(Unsaved::default());
    // Before `run`, as windows may call commands immediately.
    app.manage(Api::new(Engine::new(Ports {
        map_cache: map_cache.ok().map(|c| Arc::new(c) as Arc<dyn ReplyCache>),
        cache: cache.ok().map(|c| Arc::new(c) as Arc<dyn ReplyCache>),
        cases: Some(Box::new(CaseFolder::new(folder))),
        library: library.ok().map(|l| Arc::new(l) as Arc<dyn Library>),
        kinds: kinds.map(|k| Arc::new(k) as Arc<dyn Kinds>),
        http: web.clone().map(|w| w as Arc<dyn Http>),
        network: web.map(|w| w as Arc<dyn Network>),
        secrets: Some(keys(session)),
        reader: Reader::this_program()
            .ok()
            .map(|r| Arc::new(r) as Arc<dyn FileReader>),
        scripts: Some(Arc::new(Scripts) as Arc<dyn ScriptHost>),
        consent: Some(Arc::new(ask::Window(app.handle().clone())) as Arc<dyn Consent>),
        browsers: browsers.map(|b| Arc::new(b) as Arc<dyn BrowserLinks>),
        ..Ports::default()
    })));
    hear_browsers(app.handle(), data);
    app.run(|app, event| {
        if let RunEvent::WindowEvent {
            label,
            event: WindowEvent::CloseRequested { api, .. },
            ..
        } = event
            && app.state::<Unsaved>().holds()
            && let Some(window) = app.get_webview_window(&label)
            && window.eval("dispatchEvent(new Event('close-asked'))").is_ok()
        {
            api.prevent_close();
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Unsaved;

    #[test]
    fn a_stuck_page_cannot_keep_the_window_open() {
        let u = Unsaved::default();
        assert!(!u.holds());
        u.set(true);
        assert!(u.holds());
        assert!(!u.holds(), "it did not answer");
        u.set(true);
        assert!(u.holds(), "it answered, and the user stayed");
        u.set(false);
        assert!(!u.holds());
    }
}
