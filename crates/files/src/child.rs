//! Parses files in a child process, so a crash or hang can't affect the app.
//!
//! The child only receives the file content: no path, case, key or environment. It still runs with the user's
//! rights, so this is crash isolation and not a sandbox.

use osint_engine::{FileNote, FileRead, FileReader, GraphRead, GraphTrouble, LARGEST_FILE, Pending};
use serde::de::DeserializeOwned;
use std::{
    ffi::OsString,
    io::{self, Read, Write},
    path::PathBuf,
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
};

/// Argument that makes a shell run [`serve`].
pub const ARGUMENT: &str = "--read-file";
/// Second argument, to read graphs instead of metadata.
const GRAPH: &str = "--graph";
const PATIENCE: Duration = Duration::from_secs(20);
const LARGEST_ANSWER: u64 = 16 << 20;
/// Graph output can be as large as a whole case.
const LARGEST_GRAPH: u64 = 64 << 20;

#[derive(Debug, Clone)]
pub struct Reader {
    program: PathBuf,
    arguments: Vec<OsString>,
    patience: Duration,
}

impl Reader {
    /// Uses the current executable, which must call [`serve`] when started with [`ARGUMENT`].
    pub fn this_program() -> io::Result<Self> {
        Ok(Self::new(
            std::env::current_exe()?,
            vec![ARGUMENT.into()],
            PATIENCE,
        ))
    }

    /// Uses another executable with the same protocol.
    #[must_use]
    pub fn new(program: PathBuf, arguments: Vec<OsString>, patience: Duration) -> Self {
        Self {
            program,
            arguments,
            patience,
        }
    }

    async fn ask<T: DeserializeOwned>(&self, bytes: &[u8], more: Option<&str>) -> Option<T> {
        let mut command = Command::new(&self.program);
        command
            .args(&self.arguments)
            .args(more)
            .env_clear()
            // Some programs don't start on Windows without it.
            .envs(std::env::var_os("SystemRoot").map(|r| ("SystemRoot", r)))
            .current_dir(std::env::temp_dir())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let mut child = command.spawn().ok()?;
        let (mut to, from) = (child.stdin.take()?, child.stdout.take()?);
        let work = async {
            let mut answer = Vec::new();
            let mut from = from.take(if more.is_some() {
                LARGEST_GRAPH
            } else {
                LARGEST_ANSWER
            });
            // Write concurrently: if the child answers before reading everything, both sides would block.
            let (sent, got) = tokio::join!(
                async {
                    let sent = to.write_all(bytes).await;
                    drop(to);
                    sent
                },
                from.read_to_end(&mut answer)
            );
            sent.and(got).ok()?;
            serde_json::from_slice(&answer).ok()
        };
        let answer = tokio::time::timeout(self.patience, work).await.ok().flatten();
        let _ = child.kill().await;
        answer
    }
}

impl FileReader for Reader {
    fn read(&self, bytes: Vec<u8>) -> Pending<'_, (String, FileRead)> {
        Box::pin(async move {
            let hashing = tokio::task::spawn_blocking(move || (crate::sha256(&bytes), bytes)).await;
            let stopped = || FileRead {
                notes: [FileNote::Stopped].into(),
                ..FileRead::default()
            };
            let Ok((sha256, bytes)) = hashing else {
                return (String::new(), stopped());
            };
            let read = self.ask(&bytes, None).await.unwrap_or_else(stopped);
            (sha256, read)
        })
    }

    fn read_graph(&self, bytes: Vec<u8>) -> Pending<'_, (String, GraphRead)> {
        Box::pin(async move {
            let hashing = tokio::task::spawn_blocking(move || (crate::sha256(&bytes), bytes)).await;
            let stopped = || GraphRead {
                trouble: Some(GraphTrouble::Stopped),
                ..GraphRead::default()
            };
            let Ok((sha256, bytes)) = hashing else {
                return (String::new(), stopped());
            };
            let read = self.ask(&bytes, Some(GRAPH)).await.unwrap_or_else(stopped);
            (sha256, read)
        })
    }
}

/// Child side: reads a file from stdin and writes the result to stdout.
pub fn serve() -> io::Result<()> {
    let mut bytes = Vec::new();
    let most = u64::try_from(LARGEST_FILE).unwrap_or(u64::MAX);
    io::stdin().lock().take(most + 1).read_to_end(&mut bytes)?;
    if bytes.len() > LARGEST_FILE {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    let answer = if std::env::args_os().any(|a| a == GRAPH) {
        serde_json::to_vec(&crate::read_graph(&bytes))?
    } else {
        serde_json::to_vec(&crate::read(&bytes))?
    };
    let mut out = io::stdout().lock();
    out.write_all(&answer)?;
    out.flush()
}
