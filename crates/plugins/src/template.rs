//! Script templates that ship with the app.

use crate::look;
use osint_engine::{ScriptTemplate, TemplateTrouble, WrittenTemplate};
use std::{
    env,
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    path::Path,
};

type Files = &'static [(&'static str, &'static str)];

/// The record of the source in every template.
const SOURCE: &str = "source.yaml";

macro_rules! files {
    ($($folder:literal / $name:literal),+ $(,)?) => {
        &[$(($name, include_str!(concat!("../../../scripts/python/", $folder, "/", $name)))),+]
    };
}

fn files(which: ScriptTemplate) -> Files {
    match which {
        ScriptTemplate::Empty => files![
            "template" / "main.py",
            "template" / "osint_script.py",
            "template" / "source.yaml",
        ],
        ScriptTemplate::OwnTable => files![
            "own-table" / "main.py",
            "own-table" / "osint_script.py",
            "own-table" / "source.yaml",
            "own-table" / "table.csv",
        ],
        ScriptTemplate::PageTitle => files![
            "page-title" / "main.py",
            "page-title" / "osint_script.py",
            "page-title" / "source.yaml",
        ],
    }
}

/// Only names that exist on this system by default.
const INTERPRETERS: &[&str] = if cfg!(windows) {
    &["python", "python3", "py"]
} else {
    &["python3", "python"]
};

pub(crate) fn write(which: ScriptTemplate, folder: &Path) -> Result<WrittenTemplate, TemplateTrouble> {
    let files = files(which);
    let taken: Vec<String> = files
        .iter()
        .filter(|(name, _)| fs::symlink_metadata(folder.join(name)).is_ok())
        .map(|(name, _)| (*name).to_owned())
        .collect();
    if !taken.is_empty() {
        return Err(TemplateTrouble::Taken(taken));
    }
    let mut made = Vec::new();
    for (name, text) in files {
        let path = folder.join(name);
        // Fails if the file appeared since the check.
        let trouble = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                made.push(path);
                match file.write_all(text.as_bytes()).and_then(|()| file.sync_all()) {
                    Ok(()) => continue,
                    Err(_) => TemplateTrouble::Unwritable,
                }
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                TemplateTrouble::Taken(vec![(*name).to_owned()])
            }
            Err(_) => TemplateTrouble::Unwritable,
        };
        for path in made {
            let _ = fs::remove_file(path);
        }
        return Err(trouble);
    }
    let source = files.iter().find(|(name, _)| *name == SOURCE);
    Ok(WrittenTemplate {
        files: files.iter().map(|(name, _)| (*name).to_owned()).collect(),
        source: source.map(|(_, text)| (*text).to_owned()).unwrap_or_default(),
        program: look::interpreter(
            INTERPRETERS,
            "PythonSoftwareFoundation.",
            env::var_os("PATH").as_deref(),
        ),
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed test should stop")]

    use super::*;

    const ALL: [(ScriptTemplate, &str); 3] = [
        (ScriptTemplate::Empty, "template"),
        (ScriptTemplate::OwnTable, "own-table"),
        (ScriptTemplate::PageTitle, "page-title"),
    ];

    fn names(folder: &Path) -> Vec<String> {
        let mut all: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(Result::unwrap)
            .filter(|e| e.file_type().unwrap().is_file())
            .map(|e| e.file_name().into_string().unwrap())
            .collect();
        all.sort();
        all
    }

    #[test]
    fn every_file_of_a_template_is_written_as_it_is() {
        for (which, name) in ALL {
            let dir = tempfile::tempdir().unwrap();
            let to = dir.path().join("Мої скрипти 1");
            fs::create_dir(&to).unwrap();
            let written = write(which, &to).unwrap();
            let from = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../scripts/python")
                .join(name);
            assert_eq!(names(&from), names(&to));
            assert_eq!(written.files, names(&to));
            for file in &written.files {
                assert_eq!(
                    fs::read(from.join(file)).unwrap(),
                    fs::read(to.join(file)).unwrap(),
                    "{file}"
                );
            }
            assert!(written.source.contains("kind: script"));
        }
    }

    #[test]
    fn nothing_is_overwritten_and_nothing_is_left_half_done() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("source.yaml"), "mine").unwrap();
        assert_eq!(
            write(ScriptTemplate::Empty, dir.path()),
            Err(TemplateTrouble::Taken(vec!["source.yaml".to_owned()]))
        );
        assert_eq!(names(dir.path()), ["source.yaml"]);
        assert_eq!(
            fs::read_to_string(dir.path().join("source.yaml")).unwrap(),
            "mine"
        );
        assert_eq!(
            write(ScriptTemplate::Empty, &dir.path().join("missing")),
            Err(TemplateTrouble::Unwritable)
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_without_the_right_to_write_stays_empty() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).unwrap();
        // Root may write anyway.
        if fs::write(dir.path().join("probe"), "").is_err() {
            assert_eq!(
                write(ScriptTemplate::Empty, dir.path()),
                Err(TemplateTrouble::Unwritable)
            );
            assert!(names(dir.path()).is_empty());
        }
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn an_interpreter_is_found_by_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let places = env::join_paths([dir.path()]).unwrap();
        let look = || look::interpreter(&["first", "second"], "Publisher.", Some(&places));
        assert_eq!(look(), None);
        let program = dir.path().join(format!("second{}", env::consts::EXE_SUFFIX));
        fs::copy(env::current_exe().unwrap(), program).unwrap();
        assert_eq!(look().as_deref(), Some("second"));
    }
}
