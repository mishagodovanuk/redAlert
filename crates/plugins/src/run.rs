//! Runs a process, exchanges lines with it and kills its process tree at the end.

use osint_engine::{ScriptEnd, ScriptJob, Secret, SourceError};
use osint_model::Problem;
use process_wrap::tokio::{ChildWrapper, CommandWrap, KillOnDrop};
use serde::Deserialize;
use std::{
    borrow::Cow,
    env, io,
    process::Stdio,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    process::{ChildStdin, Command},
    sync::{mpsc, oneshot},
    time::{Instant, sleep_until, timeout},
};

/// Grace period to exit after `cancel` or `done`.
const GRACE: Duration = Duration::from_secs(2);
/// Bytes of stderr to keep.
const ERRORS: usize = 4 << 10;

/// Environment variables passed on. Everything else stays here, as other programs keep keys there.
const PASSED_ON: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "TMPDIR",
    "TEMP",
    "TMP",
    "SystemRoot",
    "SystemDrive",
    "windir",
    "ComSpec",
    "PATHEXT",
    "USERPROFILE",
    "HOMEDRIVE",
    "HOMEPATH",
    "APPDATA",
    "LOCALAPPDATA",
    "ProgramData",
    "ProgramFiles",
    "NUMBER_OF_PROCESSORS",
    "PROCESSOR_ARCHITECTURE",
];
/// Python: UTF-8, unbuffered, and no `.pyc` files, which would change the fingerprint of the folder.
const SETTINGS: &[(&str, &str)] = &[
    ("PYTHONUTF8", "1"),
    ("PYTHONUNBUFFERED", "1"),
    ("PYTHONDONTWRITEBYTECODE", "1"),
];

/// Process tree, killed on drop.
struct Tree(Box<dyn ChildWrapper>);

impl Drop for Tree {
    fn drop(&mut self) {
        // Fails if everything has exited already.
        let _ = self.0.start_kill();
    }
}

fn command(job: &ScriptJob) -> CommandWrap {
    let mut command = Command::new(&job.program);
    command
        .args(&job.arguments)
        .current_dir(&job.folder)
        .env_clear()
        .envs(PASSED_ON.iter().filter_map(|k| Some((k, env::var_os(k)?))))
        .envs(SETTINGS.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut command = CommandWrap::from(command);
    command.wrap(KillOnDrop);
    #[cfg(windows)]
    {
        use process_wrap::tokio::{CreationFlags, JobObject};
        const NO_WINDOW: u32 = 0x0800_0000;
        command.wrap(CreationFlags(NO_WINDOW)).wrap(JobObject);
    }
    #[cfg(unix)]
    command.wrap(process_wrap::tokio::ProcessGroup::leader());
    command
}

/// Only the message type matters here.
#[derive(Deserialize)]
struct Head<'a> {
    #[serde(rename = "type", borrow)]
    kind: Cow<'a, str>,
}

#[derive(Debug, Default)]
struct Lines {
    /// Start of the incomplete line.
    start: usize,
    /// Searched for a newline up to here.
    seen: usize,
    number: usize,
    ready: bool,
    done: bool,
}

impl Lines {
    /// Returns the complete lines, or everything at EOF.
    fn read(&mut self, said: &[u8], all: bool) -> Result<(), SourceError> {
        while !self.done {
            let next = said[self.seen..].iter().position(|b| *b == b'\n');
            let end = match next {
                Some(i) => self.seen + i,
                None if all && self.start < said.len() => said.len(),
                None => {
                    self.seen = said.len();
                    return Ok(());
                }
            };
            self.number += 1;
            let line = said[self.start..end].trim_ascii();
            if !line.is_empty() {
                let bad = |_| SourceError::with(Problem::BadReply, self.number.to_string());
                let head: Head<'_> = serde_json::from_slice(line).map_err(bad)?;
                self.ready |= head.kind == "ready";
                self.done |= matches!(&*head.kind, "done" | "error");
            }
            self.start = (end + 1).min(said.len());
            self.seen = self.start;
        }
        Ok(())
    }
}

/// Writes lines until the channel closes, then closes stdin.
async fn write(mut to: ChildStdin, mut lines: mpsc::Receiver<Secret>) {
    while let Some(line) = lines.recv().await {
        let sent = async {
            to.write_all(line.reveal().as_bytes()).await?;
            to.write_all(b"\n").await?;
            to.flush().await
        };
        if sent.await.is_err() {
            return; // it stopped reading, its output and exit code tell the rest
        }
    }
}

async fn keep_end(mut from: impl AsyncRead + Unpin, end: Arc<Mutex<Vec<u8>>>) {
    let mut buffer = [0; 4096];
    while let Ok(n @ 1..) = from.read(&mut buffer).await {
        let mut end = end.lock().unwrap_or_else(PoisonError::into_inner);
        end.extend_from_slice(&buffer[..n]);
        if end.len() > 2 * ERRORS {
            // Cut at a line start, so no partial key escapes redaction.
            let from = end.len() - ERRORS;
            let line = end[from..].iter().position(|b| *b == b'\n');
            let cut = line.map_or(end.len(), |i| from + i + 1);
            end.drain(..cut);
        }
    }
}

/// Runs a script. If the receiver is dropped, it gets `cancel` and is killed shortly after.
pub(crate) async fn run(job: ScriptJob) -> ScriptEnd {
    let (waiting, gone) = oneshot::channel::<()>();
    let end = tokio::spawn(work(job, gone)).await;
    drop(waiting);
    end.unwrap_or_else(|e| failed(e.to_string()))
}

fn failed(why: String) -> ScriptEnd {
    ScriptEnd {
        problem: Some(SourceError::with(Problem::ScriptFailed, why)),
        ..ScriptEnd::default()
    }
}

async fn work(job: ScriptJob, mut gone: oneshot::Receiver<()>) -> ScriptEnd {
    let until = Instant::now() + job.patience;
    let mut tree = match command(&job).spawn() {
        Ok(child) => Tree(child),
        Err(e) => return failed(e.to_string()),
    };
    let child = &mut tree.0;
    let pipes = child
        .stdin()
        .take()
        .zip(child.stdout().take())
        .zip(child.stderr().take());
    let Some(((input, mut output), errors)) = pipes else {
        return failed(String::new());
    };
    let (say, lines) = mpsc::channel(4);
    let writer = tokio::spawn(write(input, lines));
    let kept = Arc::new(Mutex::new(Vec::new()));
    let listener = tokio::spawn(keep_end(errors, Arc::clone(&kept)));

    let tell = |line: Secret| drop(say.try_send(line)); // capacity covers every line we send
    tell(Secret::new(job.hello));
    let mut run = Some(job.run);
    let mut said = Vec::new();
    let mut read = Lines::default();
    let mut problem = None;
    let sleep = sleep_until(until);
    tokio::pin!(sleep);
    let mut buffer = vec![0; 64 << 10];
    while !read.done {
        let stop = tokio::select! {
            n = output.read(&mut buffer) => {
                let n = n.unwrap_or(0);
                said.extend_from_slice(&buffer[..n]);
                let checked = read.read(&said, n == 0);
                if said.len() > job.most {
                    problem = Some(Problem::ReplyTooLarge.into());
                    break;
                }
                if let Err(e) = checked {
                    problem = problem.or(Some(e));
                    break;
                }
                if read.ready && let Some(run) = run.take() {
                    tell(run);
                }
                if n == 0 {
                    break;
                }
                continue;
            }
            () = &mut sleep => Problem::TimedOut,
            _ = &mut gone, if problem.is_none() => Problem::Cancelled,
        };
        if problem.is_some() {
            break; // time limit reached
        }
        problem = Some(stop.into());
        tell(Secret::new(r#"{"type":"cancel"}"#.to_owned()));
        sleep.as_mut().reset(Instant::now() + GRACE);
    }
    // Closing stdin is a stop signal too.
    drop(say);
    let status = if problem.is_none() {
        timeout(GRACE, tree.0.wait()).await.ok().and_then(io::Result::ok)
    } else {
        None
    };
    drop(tree);
    writer.abort();
    let _ = timeout(GRACE, listener).await;
    let errors = kept.lock().unwrap_or_else(PoisonError::into_inner);
    let errors = String::from_utf8_lossy(&errors).trim().to_owned();
    if problem.is_none() && !read.done {
        let code = status.and_then(|s| s.code()).map(|c| c.to_string());
        let last = errors
            .lines()
            .last()
            .map(|l| l.trim().chars().take(300).collect());
        let why: Vec<String> = code.into_iter().chain(last).collect();
        problem = Some(SourceError::with(Problem::ScriptFailed, why.join(": ")));
    }
    if problem.is_some() && !read.done {
        // Drop a truncated line. It is useless and may contain part of a key.
        said.truncate(read.start);
    }
    ScriptEnd {
        said,
        errors,
        problem,
    }
}
