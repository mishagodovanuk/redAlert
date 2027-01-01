//! Local channel between the relay process and the running app.

use crate::frame;
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::Semaphore,
    time::timeout,
};

const NOTE: &str = "browser.json";
pub const PATIENCE: Duration = Duration::from_secs(30);
/// Connections handled in parallel. Each may hold a large picture.
const AT_ONCE: usize = 2;
/// Pause after a failed connection.
const PAUSE: Duration = Duration::from_millis(500);

#[derive(Debug, Serialize, Deserialize)]
struct Note {
    door: String,
}

#[derive(Debug)]
pub struct Door {
    #[cfg(windows)]
    first: tokio::net::windows::named_pipe::NamedPipeServer,
    #[cfg(unix)]
    listener: tokio::net::UnixListener,
    #[cfg(windows)]
    name: String,
}

/// Random name, so no other process can squat it. Short on Unix, where the whole path of a socket is limited to
/// 104 bytes on macOS, and the folder belongs to the user anyway.
fn new_name() -> io::Result<String> {
    use std::fmt::Write;
    let mut random = [0; if cfg!(windows) { 16 } else { 4 }];
    getrandom::fill(&mut random).map_err(io::Error::other)?;
    let start = if cfg!(windows) { "osint-graph-" } else { "door-" };
    Ok(random.iter().fold(start.to_owned(), |mut name, b| {
        let _ = write!(name, "{b:02x}");
        name
    }))
}

fn write_note(folder: &Path, door: String) -> io::Result<()> {
    let text = serde_json::to_vec(&Note { door })?;
    // Write and rename, so nobody reads a partial file.
    let draft = folder.join(format!("{NOTE}.new"));
    fs::write(&draft, text)?;
    fs::rename(draft, folder.join(NOTE))
}

fn read_note(folder: &Path) -> io::Result<String> {
    let note: Note = serde_json::from_slice(&fs::read(folder.join(NOTE))?)?;
    Ok(note.door)
}

impl Door {
    /// Opens the channel and writes its name to a file in `folder`. With several instances the last one wins.
    /// Requires a Tokio runtime.
    #[cfg(windows)]
    pub fn open(folder: &Path) -> io::Result<Self> {
        let name = format!(r"\\.\pipe\{}", new_name()?);
        // By default other local users can connect to read but not write, so they can't send a message.
        // Remote clients are rejected.
        let first = tokio::net::windows::named_pipe::ServerOptions::new()
            .first_pipe_instance(true)
            .create(&name)?;
        write_note(folder, name.clone())?;
        Ok(Self { first, name })
    }

    /// Opens the channel and writes its name to a file in `folder`. With several instances the last one wins.
    /// Requires a Tokio runtime.
    #[cfg(unix)]
    pub fn open(folder: &Path) -> io::Result<Self> {
        use std::os::unix::fs::PermissionsExt;
        // Stale socket of a crashed instance.
        if let Ok(old) = read_note(folder)
            && std::os::unix::net::UnixStream::connect(&old).is_err()
            && Path::new(&old).parent() == Some(folder)
        {
            let _ = fs::remove_file(old);
        }
        let path = folder.join(new_name()?);
        let listener = tokio::net::UnixListener::bind(&path)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        write_note(folder, path.display().to_string())?;
        Ok(Self { listener })
    }

    /// Serves one message per connection for the lifetime of the app.
    pub async fn answer(
        self,
        most: usize,
        hear: impl Fn(&[u8]) -> Vec<u8> + Send + Sync + 'static,
    ) -> io::Result<()> {
        let hear = Arc::new(hear);
        let places = Arc::new(Semaphore::new(AT_ONCE));
        #[cfg(windows)]
        let mut next = self.first;
        loop {
            let place = Arc::clone(&places)
                .acquire_owned()
                .await
                .map_err(io::Error::other)?;
            #[cfg(windows)]
            let guest = next_guest(&mut next, &self.name).await;
            #[cfg(unix)]
            let guest = self.listener.accept().await.map(|(guest, _)| guest);
            // E.g. out of handles. Must not end the channel.
            let Ok(guest) = guest else {
                tokio::time::sleep(PAUSE).await;
                continue;
            };
            let hear = Arc::clone(&hear);
            tokio::spawn(async move {
                let _ = timeout(PATIENCE, one(guest, most, &*hear)).await;
                drop(place);
            });
        }
    }
}

/// Waits for a connection and replaces the pipe instance it took.
#[cfg(windows)]
async fn next_guest(
    next: &mut tokio::net::windows::named_pipe::NamedPipeServer,
    name: &str,
) -> io::Result<tokio::net::windows::named_pipe::NamedPipeServer> {
    if let Err(e) = next.connect().await {
        // A client that already left keeps the instance busy until it is reset.
        let _ = next.disconnect();
        return Err(e);
    }
    let after = tokio::net::windows::named_pipe::ServerOptions::new().create(name)?;
    Ok(std::mem::replace(next, after))
}

async fn one(
    mut guest: impl AsyncRead + AsyncWrite + Unpin,
    most: usize,
    hear: &(impl Fn(&[u8]) -> Vec<u8> + Sync),
) -> io::Result<()> {
    let message = frame::read(&mut guest, most).await?;
    let reply = hear(&message);
    frame::write(&mut guest, &reply).await?;
    // Wait for the peer to close, otherwise unread data may be discarded.
    let _ = frame::read(&mut guest, 0).await;
    Ok(())
}

/// Sends a message to the running app and returns its answer.
pub async fn knock(folder: &Path, message: &[u8], most: usize) -> io::Result<Vec<u8>> {
    let door = read_note(folder)?;
    #[cfg(windows)]
    let mut app = {
        // All pipe instances may be busy for a moment.
        const BUSY: i32 = 231;
        if !door.starts_with(r"\\.\pipe\") {
            return Err(io::ErrorKind::InvalidData.into());
        }
        loop {
            match tokio::net::windows::named_pipe::ClientOptions::new().open(&door) {
                Err(e) if e.raw_os_error() == Some(BUSY) => {
                    tokio::time::sleep(Duration::from_millis(50)).await
                }
                other => break other?,
            }
        }
    };
    #[cfg(unix)]
    let mut app = tokio::net::UnixStream::connect(door).await?;
    frame::write(&mut app, message).await?;
    frame::read(&mut app, most).await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed test should stop")]

    use super::*;

    #[tokio::test(flavor = "multi_thread")]
    async fn messages_arrive_one_after_the_other_and_at_once() {
        let folder = tempfile::tempdir().unwrap();
        let missing = knock(folder.path(), b"x", 100).await;
        assert!(missing.is_err(), "nobody opened a door");
        let door = Door::open(folder.path()).unwrap();
        let open = tokio::spawn(door.answer(4 << 20, |m| m.len().to_string().into_bytes()));
        for n in [0, 1, 3 << 20] {
            let answer = knock(folder.path(), &vec![7; n], 100).await.unwrap();
            assert_eq!(answer, n.to_string().as_bytes());
        }
        assert!(
            knock(folder.path(), &vec![7; 5 << 20], 100).await.is_err(),
            "too long"
        );
        let all: Vec<_> = (1..=8_usize)
            .map(|n| {
                let folder = folder.path().to_owned();
                tokio::spawn(async move { (n, knock(&folder, &vec![7; n], 100).await.unwrap()) })
            })
            .collect();
        for one in all {
            let (n, answer) = one.await.unwrap();
            assert_eq!(answer, n.to_string().as_bytes());
        }
        open.abort();
        let _ = open.await;
        assert!(
            knock(folder.path(), b"x", 100).await.is_err(),
            "the note is old, the app is gone"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn guests_who_leave_at_once_do_not_end_it() {
        let folder = tempfile::tempdir().unwrap();
        let door = Door::open(folder.path()).unwrap();
        let open = tokio::spawn(door.answer(100, |m| m.to_vec()));
        let name = read_note(folder.path()).unwrap();
        for _ in 0..50 {
            #[cfg(windows)]
            drop(tokio::net::windows::named_pipe::ClientOptions::new().open(&name));
            #[cfg(unix)]
            drop(tokio::net::UnixStream::connect(&name).await);
        }
        assert_eq!(knock(folder.path(), b"x", 100).await.unwrap(), b"x");
        open.abort();
    }

    #[tokio::test]
    async fn a_note_cannot_lead_elsewhere() {
        let folder = tempfile::tempdir().unwrap();
        for door in [r"\\other.example\pipe\x", r"C:\secret.txt", ""] {
            write_note(folder.path(), door.to_owned()).unwrap();
            assert!(knock(folder.path(), b"x", 100).await.is_err());
        }
    }
}
