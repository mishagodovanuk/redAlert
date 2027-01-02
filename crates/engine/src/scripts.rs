//! Port and approval flow for user scripts.
//!
//! Scripts run with the user's full rights, so an approval only covers one fingerprint: command, credential
//! and the content of every file in the folder.

use crate::{Engine, Library, LibraryError, Pending, Secret, SourceError};
use osint_model::{Language, SourceKind, SourceRecord};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::task::spawn_blocking;

const NAMES: usize = 100;

/// Why a script can't be started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ScriptTrouble {
    /// Missing or not set.
    NoFolder,
    NoProgram,
    /// Batch files: `cmd.exe` argument escaping can't be made safe.
    BatchFile,
    TooLarge,
    /// The folder contains a symlink or junction, whose target could change unnoticed.
    HasLinks,
    Unreadable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptFacts {
    pub program: PathBuf,
    pub files: Vec<String>,
    /// Fingerprint of the command and all files.
    pub mark: String,
}

/// Script folders that ship with the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ScriptTemplate {
    Empty,
    OwnTable,
    PageTitle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenTemplate {
    pub files: Vec<String>,
    /// The source record as YAML, without the folder.
    pub source: String,
    /// Name of an interpreter in `PATH`.
    pub program: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemplateTrouble {
    /// These files exist already. Nothing was written.
    Taken(Vec<String>),
    Unwritable,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum TemplateAnswer {
    /// No folder was chosen.
    Cancelled,
    Taken {
        folder: String,
        files: Vec<String>,
    },
    Unwritable {
        folder: String,
    },
    Saved {
        folder: String,
        files: Vec<String>,
        /// Not in the library yet.
        record: Box<SourceRecord>,
        interpreter_found: bool,
    },
}

#[derive(Debug)]
pub struct ScriptJob {
    pub program: PathBuf,
    pub arguments: Vec<String>,
    pub folder: PathBuf,
    pub hello: String,
    /// Sent after the handshake. May contain a key.
    pub run: Secret,
    pub patience: Duration,
    pub most: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScriptEnd {
    pub said: Vec<u8>,
    /// Tail of stderr.
    pub errors: String,
    /// Set if it didn't finish normally.
    pub problem: Option<SourceError>,
}

pub trait ScriptHost: Send + Sync {
    /// Resolves the command without starting it.
    fn look(&self, rules: &osint_model::ScriptRules) -> Result<ScriptFacts, ScriptTrouble>;
    /// Runs a script. Dropping the future kills the whole process tree.
    fn run(&self, job: ScriptJob) -> Pending<'_, ScriptEnd>;
    /// Writes all files of a template or none. Never overwrites.
    fn write_template(
        &self,
        which: ScriptTemplate,
        folder: &Path,
    ) -> Result<WrittenTemplate, TemplateTrouble>;
}

/// Native prompt. Nothing rendered in the webview can answer it.
pub trait Consent: Send + Sync {
    fn script<'a>(&'a self, look: &'a ScriptLook, language: Language) -> Pending<'a, bool>;
    /// Folder for a new script, `None` if the user cancelled.
    fn folder(&self, language: Language) -> Pending<'_, Option<PathBuf>>;
}

/// Script details for the approval prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ScriptLook {
    pub name: String,
    /// Resolved path, or the configured name if it wasn't found.
    pub program: String,
    pub arguments: Vec<String>,
    pub folder: Option<String>,
    pub files: Vec<String>,
    pub file_count: usize,
    pub credential: Option<String>,
    /// Fingerprint of the above, `None` if it can't be started.
    pub mark: Option<String>,
    pub allowed: bool,
    pub changed: bool,
    pub trouble: Option<ScriptTrouble>,
}

/// The credential is part of the fingerprint.
fn whole_mark(facts: &ScriptFacts, record: &SourceRecord) -> String {
    let key = record.auth.as_ref().map_or("", |a| a.credential.as_str());
    format!("{} {key}", facts.mark)
}

pub(crate) fn look(
    host: &dyn ScriptHost,
    library: &dyn Library,
    id: &str,
    record: &SourceRecord,
) -> Result<(ScriptLook, Option<ScriptFacts>), LibraryError> {
    let rules = record.script.as_ref().ok_or(LibraryError::NotAllowed)?;
    let mut out = ScriptLook {
        name: record.name.clone(),
        program: rules.program.clone(),
        arguments: rules.arguments.clone(),
        folder: rules.folder.clone(),
        files: Vec::new(),
        file_count: 0,
        credential: record.auth.as_ref().map(|a| a.credential.clone()),
        mark: None,
        allowed: false,
        changed: false,
        trouble: None,
    };
    let before = library.script_mark(id)?;
    let facts = match host.look(rules) {
        Ok(f) => f,
        Err(e) => {
            out.trouble = Some(e);
            out.changed = before.is_some();
            return Ok((out, None));
        }
    };
    let mark = whole_mark(&facts, record);
    out.program = facts.program.to_string_lossy().into_owned();
    out.file_count = facts.files.len();
    out.files = facts.files.iter().take(NAMES).cloned().collect();
    out.allowed = before.as_ref() == Some(&mark);
    out.changed = before.is_some() && !out.allowed;
    out.mark = Some(mark);
    Ok((out, Some(facts)))
}

impl Engine {
    /// Current state of a source's script and its approval.
    pub async fn look_at_script(&self, id: &str) -> Result<ScriptLook, LibraryError> {
        let library = self.library_shared()?;
        let host = Arc::clone(self.scripts.as_ref().ok_or(LibraryError::NotAllowed)?);
        let id = id.to_owned();
        // Hashes every file in the folder.
        let looked = spawn_blocking(move || {
            let entry = library.get(&id)?;
            if entry.record.kind != SourceKind::Script {
                return Err(LibraryError::NotAllowed);
            }
            look(&*host, &*library, &id, &entry.record).map(|(l, _)| l)
        });
        looked.await.map_err(|e| LibraryError::Storage(Box::new(e)))?
    }

    /// Prompts the user to approve the script. `mark` is the fingerprint they were shown.
    pub async fn allow_script(
        &self,
        id: &str,
        mark: &str,
        language: Language,
    ) -> Result<ScriptLook, LibraryError> {
        let consent = self.consent.as_ref().ok_or(LibraryError::NotAllowed)?;
        // One prompt at a time. A pile of them invites a careless yes.
        let _asking = self.asking.try_lock().map_err(|_| LibraryError::NotAllowed)?;
        let seen = self.look_at_script(id).await?;
        if seen.mark.as_deref() != Some(mark) {
            return Err(LibraryError::Changed);
        }
        if seen.allowed || !consent.script(&seen, language).await {
            return Ok(seen);
        }
        // If the script changed while the prompt was open, the fingerprint no longer matches.
        self.library()?.allow_script(id, Some(mark))?;
        self.look_at_script(id).await
    }

    /// Writes a template to a folder the user picks in a native dialog. Adds and approves nothing.
    pub async fn start_script(
        &self,
        which: ScriptTemplate,
        language: Language,
    ) -> Result<TemplateAnswer, LibraryError> {
        let consent = self.consent.as_ref().ok_or(LibraryError::NotAllowed)?;
        let host = Arc::clone(self.scripts.as_ref().ok_or(LibraryError::NotAllowed)?);
        let library = self.library_shared()?;
        let _asking = self.asking.try_lock().map_err(|_| LibraryError::NotAllowed)?;
        let Some(path) = consent.folder(language).await else {
            return Ok(TemplateAnswer::Cancelled);
        };
        // The record can only hold paths that are valid Unicode.
        let Some(folder) = path.to_str().map(str::to_owned) else {
            let folder = path.to_string_lossy().into_owned();
            return Ok(TemplateAnswer::Unwritable { folder });
        };
        let done = spawn_blocking(move || {
            let written = match host.write_template(which, &path) {
                Ok(w) => w,
                Err(TemplateTrouble::Taken(files)) => return Ok(TemplateAnswer::Taken { folder, files }),
                Err(TemplateTrouble::Unwritable) => return Ok(TemplateAnswer::Unwritable { folder }),
            };
            let mut record = library.read_yaml(&written.source)?;
            let interpreter_found = written.program.is_some();
            if let Some(rules) = record.script.as_mut() {
                rules.folder = Some(folder.clone());
                if let Some(program) = written.program {
                    rules.program = program;
                }
            }
            Ok(TemplateAnswer::Saved {
                folder,
                files: written.files,
                record: Box::new(record),
                interpreter_found,
            })
        });
        done.await.map_err(|e| LibraryError::Storage(Box::new(e)))?
    }

    pub async fn forbid_script(&self, id: &str) -> Result<ScriptLook, LibraryError> {
        self.library()?.allow_script(id, None)?;
        self.look_at_script(id).await
    }
}
