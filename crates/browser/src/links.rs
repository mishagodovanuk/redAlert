//! Registration of the native messaging host.

use crate::{ADDON, HOST};
use osint_engine::{Browser, BrowserLinks};
use std::{fs, io, path::PathBuf};

#[derive(Debug, Clone)]
enum Place {
    System,
    /// Folder no browser reads, for instances with their own data folder.
    Apart(PathBuf),
    #[cfg(all(test, windows))]
    Registry(String),
}

/// Strips the `\\?\` prefix, which browsers can't handle.
fn plain(path: PathBuf) -> PathBuf {
    let simple = path
        .to_str()
        .and_then(|p| p.strip_prefix(r"\\?\"))
        .filter(|p| p.as_bytes().get(1) == Some(&b':'));
    simple.map(PathBuf::from).unwrap_or(path)
}

#[derive(Debug, Clone)]
pub struct Links {
    program: PathBuf,
    folder: PathBuf,
    addon: Option<PathBuf>,
    place: Place,
}

impl Links {
    /// Registers this executable. `folder` is its data folder, `addon` the bundled add-on.
    pub fn new(folder: PathBuf, addon: Option<PathBuf>) -> io::Result<Self> {
        Ok(Self {
            program: plain(std::env::current_exe()?),
            folder,
            addon: addon.filter(|a| a.join("manifest.json").is_file()).map(plain),
            place: Place::System,
        })
    }

    /// Writes to the data folder instead, where no browser looks.
    #[must_use]
    pub fn apart(mut self) -> Self {
        self.place = Place::Apart(self.folder.join("browsers"));
        self
    }

    fn text(&self) -> io::Result<Vec<u8>> {
        // Non-Unicode paths can't be represented in the manifest.
        let program = self.program.to_str().ok_or(io::ErrorKind::InvalidFilename)?;
        Ok(serde_json::to_vec_pretty(&serde_json::json!({
            "name": HOST,
            "description": "OSINT Graph",
            "path": program,
            "type": "stdio",
            "allowed_origins": [format!("chrome-extension://{ADDON}/")],
        }))?)
    }

    /// Manifest path and the registry key pointing to it (Windows).
    fn at(&self, browser: Browser) -> io::Result<(PathBuf, Option<String>)> {
        let file = format!("{HOST}.json");
        let own = |browser: Browser| match browser {
            Browser::Chrome => "chrome",
            Browser::Edge => "edge",
        };
        Ok(match &self.place {
            Place::Apart(folder) => (folder.join(own(browser)).join(file), None),
            #[cfg(all(test, windows))]
            Place::Registry(prefix) => (
                self.folder.join("browsers").join(own(browser)).join(file),
                Some(format!(r"{prefix}\{}\{HOST}", own(browser))),
            ),
            #[cfg(windows)]
            Place::System => {
                let vendor = match browser {
                    Browser::Chrome => r"Google\Chrome",
                    Browser::Edge => r"Microsoft\Edge",
                };
                (
                    self.folder.join("browsers").join(own(browser)).join(file),
                    Some(format!(r"Software\{vendor}\NativeMessagingHosts\{HOST}")),
                )
            }
            #[cfg(target_os = "macos")]
            Place::System => {
                let name = match browser {
                    Browser::Chrome => "Google/Chrome",
                    Browser::Edge => "Microsoft Edge",
                };
                let base = dirs::data_dir().ok_or(io::ErrorKind::NotFound)?;
                (base.join(name).join("NativeMessagingHosts").join(file), None)
            }
            #[cfg(not(any(windows, target_os = "macos")))]
            Place::System => {
                let name = match browser {
                    Browser::Chrome => "google-chrome",
                    Browser::Edge => "microsoft-edge",
                };
                let base = dirs::config_dir().ok_or(io::ErrorKind::NotFound)?;
                (base.join(name).join("NativeMessagingHosts").join(file), None)
            }
        })
    }

    fn connected(&self, browser: Browser) -> io::Result<bool> {
        let (file, entry) = self.at(browser)?;
        let leads_there = match entry {
            Some(entry) => registry::get(&entry).is_some_and(|v| Some(v.as_str()) == file.to_str()),
            None => true,
        };
        // May belong to another copy or an older version.
        Ok(leads_there && fs::read(file)? == self.text()?)
    }
}

impl BrowserLinks for Links {
    fn is_connected(&self, browser: Browser) -> bool {
        self.connected(browser).unwrap_or(false)
    }

    fn connect(&self, browser: Browser, on: bool) -> io::Result<()> {
        let (file, entry) = self.at(browser)?;
        if on {
            if let Some(folder) = file.parent() {
                fs::create_dir_all(folder)?;
            }
            fs::write(&file, self.text()?)?;
            if let Some(entry) = entry {
                registry::set(&entry, file.to_str().ok_or(io::ErrorKind::InvalidFilename)?)?;
            }
            return Ok(());
        }
        if let Some(entry) = entry {
            registry::remove(&entry)?;
        }
        match fs::remove_file(file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    fn addon(&self) -> Option<PathBuf> {
        self.addon.clone()
    }
}

#[cfg(windows)]
mod registry {
    use std::io;
    use windows_registry::CURRENT_USER;

    pub fn get(path: &str) -> Option<String> {
        CURRENT_USER.open(path).ok()?.get_string("").ok()
    }

    pub fn set(path: &str, text: &str) -> io::Result<()> {
        let entry = CURRENT_USER.create(path).map_err(io::Error::other)?;
        entry.set_string("", text).map_err(io::Error::other)
    }

    /// Removes our entry only.
    pub fn remove(path: &str) -> io::Result<()> {
        if CURRENT_USER.open(path).is_err() {
            return Ok(());
        }
        CURRENT_USER.remove_tree(path).map_err(io::Error::other)
    }
}

#[cfg(not(windows))]
mod registry {
    use std::io;

    pub fn get(_: &str) -> Option<String> {
        None
    }
    pub fn set(_: &str, _: &str) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    pub fn remove(_: &str) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed test should stop")]

    use super::*;

    #[test]
    fn a_path_can_be_used_in_a_browser() {
        for (path, wanted) in [
            (r"\\?\C:\Програми\addon", r"C:\Програми\addon"),
            (r"C:\a", r"C:\a"),
            (r"\\?\UNC\server\a", r"\\?\UNC\server\a"),
            ("/opt/a", "/opt/a"),
        ] {
            assert_eq!(plain(PathBuf::from(path)), PathBuf::from(wanted));
        }
    }

    fn try_out(links: &Links) {
        let state = || Browser::ALL.map(|b| links.is_connected(b));
        assert_eq!(state(), [false, false]);
        links.connect(Browser::Edge, false).unwrap();
        links.connect(Browser::Edge, true).unwrap();
        assert_eq!(state(), [false, true], "only the one that was asked for");
        let (file, _) = links.at(Browser::Edge).unwrap();
        let said: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(said["allowed_origins"].as_array().unwrap().len(), 1);
        assert_eq!(said["path"], links.program.to_str().unwrap());
        fs::write(&file, "{}").unwrap();
        assert_eq!(state(), [false, false], "it says something else now");
        links.connect(Browser::Edge, true).unwrap();
        links.connect(Browser::Edge, false).unwrap();
        links.connect(Browser::Edge, false).unwrap();
        assert_eq!(state(), [false, false]);
        assert!(!file.exists());
    }

    #[test]
    fn a_copy_apart_never_reaches_a_browser() {
        let folder = tempfile::tempdir().unwrap();
        let links = Links::new(folder.path().to_owned(), Some(folder.path().to_owned()))
            .unwrap()
            .apart();
        assert_eq!(links.addon(), None, "there is no add-on in it");
        let (file, entry) = links.at(Browser::Chrome).unwrap();
        assert!(file.starts_with(folder.path()) && entry.is_none());
        try_out(&links);
    }

    #[cfg(windows)]
    #[test]
    fn the_registry_leads_to_the_file() {
        let folder = tempfile::tempdir().unwrap();
        let mut links = Links::new(folder.path().to_owned(), None).unwrap();
        // Test location, removed afterwards.
        let prefix = format!(r"Software\OSINT Graph test {}", std::process::id());
        links.place = Place::Registry(prefix.clone());
        try_out(&links);
        windows_registry::CURRENT_USER.remove_tree(&prefix).unwrap();
    }
}
