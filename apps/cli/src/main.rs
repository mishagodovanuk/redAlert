//! Command-line shell. Takes JSON operations and prints one JSON answer per line.
//!
//! ```text
//! osint-cli --cases ./cases '{"op":"case.create","args":{"name":"First"}}' '{"op":"case.info"}'
//! osint-cli --cases ./cases < operations.txt
//! ```
//!
//! The case folder can also be set with `OSINT_CASES`. The source library is stored next to the cases.
//! `--folder <path>` is where `script.template` writes its files.
//! `OSINT_KEYS=session` keeps keys in memory instead of the keychain.

use osint_api::Api;
use osint_engine::{
    Consent, Engine, FileReader, Http, Kinds, Language, Library, Network, Pending, Ports, ReplyCache,
    ScriptHost, ScriptLook,
};
use osint_files::Reader;
use osint_kinds::AllKinds;
use osint_library::LibraryFile;
use osint_platform::{Web, keys};
use osint_plugins::Scripts;
use osint_store::{CaseFolder, ListFile, ReplyFile};
use std::{
    env,
    ffi::OsString,
    io::{self, Write},
    path::{self, Path, PathBuf},
    process::ExitCode,
    sync::Arc,
};

/// Anyone who can run the CLI can run programs anyway, so no extra prompt.
struct Asked {
    folder: Option<PathBuf>,
}

impl Consent for Asked {
    fn script<'a>(&'a self, _: &'a ScriptLook, _: Language) -> Pending<'a, bool> {
        Box::pin(async { true })
    }

    fn folder(&self, _: Language) -> Pending<'_, Option<PathBuf>> {
        if self.folder.is_none() {
            let _ = writeln!(io::stderr(), "choose a folder with --folder");
        }
        Box::pin(async { self.folder.clone() })
    }
}

/// Wires up the adapters, all in one folder.
fn ports(folder: &Path, asked: Asked) -> io::Result<Ports> {
    // The cache is optional.
    let cache = ReplyFile::open(&folder.join(".cache").join("replies.sqlite"));
    let map_cache = ReplyFile::open(&folder.join(".cache").join("map.sqlite"));
    let library = LibraryFile::open(&folder.join(".library").join("library.sqlite"));
    let web = Arc::new(Web::new().map_err(io::Error::other)?);
    let mut kinds = AllKinds::new(web.clone(), web.clone());
    // Only list sources need it.
    if let Ok(lists) = ListFile::open(&folder.join(".cache").join("lists.sqlite")) {
        kinds = kinds.with_lists(Arc::new(lists));
    }
    Ok(Ports {
        cases: Some(Box::new(CaseFolder::new(folder.to_owned()))),
        library: Some(Arc::new(library.map_err(io::Error::other)?) as Arc<dyn Library>),
        kinds: Some(Arc::new(kinds) as Arc<dyn Kinds>),
        http: Some(web.clone() as Arc<dyn Http>),
        network: Some(web as Arc<dyn Network>),
        secrets: Some(keys(env::var_os("OSINT_KEYS").is_some_and(|k| k == "session"))),
        map_cache: map_cache.ok().map(|c| Arc::new(c) as Arc<dyn ReplyCache>),
        cache: cache.ok().map(|c| Arc::new(c) as Arc<dyn ReplyCache>),
        reader: Reader::this_program()
            .ok()
            .map(|r| Arc::new(r) as Arc<dyn FileReader>),
        scripts: Some(Arc::new(Scripts) as Arc<dyn ScriptHost>),
        consent: Some(Arc::new(asked) as Arc<dyn Consent>),
        ..Ports::default()
    })
}

/// Runs an operation and prints the answer. Returns whether it succeeded.
async fn answer(api: &Api, text: &str) -> io::Result<bool> {
    // Let the API reject invalid JSON, for uniform errors.
    let request = serde_json::from_str(text).unwrap_or_default();
    let (line, ok) = match api.call(request).await {
        Ok(v) => (serde_json::to_string(&v)?, true),
        Err(e) => (serde_json::to_string(&e)?, false),
    };
    let mut out = io::stdout().lock();
    writeln!(out, "{line}")?;
    out.flush()?;
    Ok(ok)
}

/// Removes an option and its value from the start of the arguments.
fn option(args: &mut Vec<OsString>, name: &str) -> io::Result<Option<OsString>> {
    if args.first().is_none_or(|a| a != name) {
        return Ok(None);
    }
    if args.len() < 2 {
        return Err(io::Error::other(format!("{name} needs a folder")));
    }
    Ok(args.drain(..2).next_back())
}

fn run() -> io::Result<bool> {
    let mut args: Vec<OsString> = env::args_os().skip(1).collect();
    let folder = option(&mut args, "--cases")?.or_else(|| env::var_os("OSINT_CASES"));
    let asked = Asked {
        folder: option(&mut args, "--folder")?.map(path::absolute).transpose()?,
    };
    let api = match folder {
        Some(f) if !f.is_empty() => Api::new(Engine::new(ports(&PathBuf::from(f), asked)?)),
        _ => Api::default(),
    };
    // Multi-threaded, so jobs continue while we wait for input.
    let runtime = tokio::runtime::Runtime::new()?;
    let mut all_ok = true;
    if args.is_empty() {
        for line in io::stdin().lines() {
            let line = line?;
            if !line.trim().is_empty() {
                all_ok &= runtime.block_on(answer(&api, line.trim_start_matches('\u{feff}')))?;
            }
        }
    }
    for text in args {
        all_ok &= runtime.block_on(answer(&api, &text.to_string_lossy()))?;
    }
    Ok(all_ok)
}

fn main() -> ExitCode {
    // Child process for reading a file.
    let done = if env::args_os().nth(1).is_some_and(|a| a == osint_files::ARGUMENT) {
        osint_files::serve().map(|()| true)
    } else {
        run()
    };
    match done {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            let _ = writeln!(io::stderr(), "{e}");
            ExitCode::FAILURE
        }
    }
}
