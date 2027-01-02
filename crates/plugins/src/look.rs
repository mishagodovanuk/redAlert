//! Resolves a script command and computes its fingerprint.

use osint_engine::{ScriptFacts, ScriptTrouble};
use osint_model::ScriptRules;
use sha2::{Digest, Sha256};
use std::{
    env,
    ffi::OsStr,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

const FILES: usize = 5000;
const BYTES: u64 = 200 << 20;
const DEPTH: usize = 32;

/// Length-prefixed, so different lists can't give the same hash.
fn part(hash: &mut Sha256, bytes: &[u8]) {
    hash.update((bytes.len() as u64).to_le_bytes());
    hash.update(bytes);
}

fn is_batch(path: &Path) -> bool {
    let end = path.extension().unwrap_or_default();
    ["bat", "cmd"].iter().any(|e| end.eq_ignore_ascii_case(e))
}

/// On Windows only `.exe` files.
#[cfg(windows)]
fn starts(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        && fs::symlink_metadata(path).is_ok_and(|m| !m.is_dir())
}

#[cfg(not(windows))]
fn starts(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// The path as given or with `.exe` appended.
fn as_file(path: PathBuf) -> Option<PathBuf> {
    if starts(&path) {
        return Some(path);
    }
    let mut longer = path.into_os_string();
    longer.push(env::consts::EXE_SUFFIX);
    Some(PathBuf::from(longer)).filter(|p| starts(p))
}

/// Resolves the program. Bare names are only searched in `PATH`, never in the script folder, where a planted
/// file could take their place.
fn find(program: &str, folder: &Path, places: Option<&OsStr>) -> Result<PathBuf, ScriptTrouble> {
    let named = Path::new(program);
    if is_batch(named) {
        return Err(ScriptTrouble::BatchFile);
    }
    if program.trim().is_empty() {
        return Err(ScriptTrouble::NoProgram);
    }
    let path = program.contains('/') || program.contains(std::path::MAIN_SEPARATOR);
    if path || named.is_absolute() {
        return as_file(folder.join(named)).ok_or(ScriptTrouble::NoProgram);
    }
    let places = places.map(|p| env::split_paths(p).collect()).unwrap_or_default();
    let places: Vec<PathBuf> = places;
    let found: Vec<PathBuf> = places
        .into_iter()
        .filter(|p| p.is_absolute())
        .filter_map(|p| as_file(p.join(named)))
        .collect();
    // App execution aliases (Microsoft Store) are skipped if there is a real file.
    let real = found.iter().find(|p| File::open(p).is_ok());
    real.or_else(|| found.first())
        .cloned()
        .ok_or(ScriptTrouble::NoProgram)
}

/// An app execution alias can't be opened. The one that ships with Windows only points to the store, one of
/// an installed package has the folder of the package beside it.
fn is_installed(path: &Path, publisher: &str) -> bool {
    File::open(path).is_ok()
        || path
            .parent()
            .and_then(|p| fs::read_dir(p).ok())
            .is_some_and(|all| {
                all.flatten()
                    .any(|e| e.file_name().to_string_lossy().starts_with(publisher))
            })
}

/// The first of these names that is installed.
pub(crate) fn interpreter(names: &[&str], publisher: &str, places: Option<&OsStr>) -> Option<String> {
    let found = names
        .iter()
        .find(|name| find(name, Path::new(""), places).is_ok_and(|p| is_installed(&p, publisher)));
    found.map(|name| (*name).to_owned())
}

/// Files of a folder in a stable order.
fn files(folder: &Path) -> Result<Vec<PathBuf>, ScriptTrouble> {
    let odd = |_: io::Error| ScriptTrouble::Unreadable;
    let mut out = Vec::new();
    let mut open = vec![(folder.to_owned(), 0)];
    let mut seen = 0;
    while let Some((dir, depth)) = open.pop() {
        for entry in fs::read_dir(dir).map_err(odd)? {
            let entry = entry.map_err(odd)?;
            let kind = entry.file_type().map_err(odd)?;
            seen += 1;
            if seen > FILES || depth > DEPTH {
                return Err(ScriptTrouble::TooLarge);
            }
            if kind.is_symlink() {
                return Err(ScriptTrouble::HasLinks);
            }
            if kind.is_dir() {
                open.push((entry.path(), depth + 1));
            } else if kind.is_file() {
                out.push(entry.path());
            } else {
                return Err(ScriptTrouble::Unreadable);
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Hashes a file. `left` is the remaining size budget.
fn content(hash: &mut Sha256, path: &Path, left: &mut u64) -> Result<(), ScriptTrouble> {
    let mut file = File::open(path).map_err(|_| ScriptTrouble::Unreadable)?;
    let mut own = Sha256::new();
    let mut buffer = vec![0; 64 << 10];
    loop {
        let n = match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(ScriptTrouble::Unreadable),
        };
        *left = left.checked_sub(n as u64).ok_or(ScriptTrouble::TooLarge)?;
        own.update(&buffer[..n]);
    }
    part(hash, &own.finalize());
    Ok(())
}

pub(crate) fn look(rules: &ScriptRules) -> Result<ScriptFacts, ScriptTrouble> {
    look_in(rules, env::var_os("PATH").as_deref())
}

fn look_in(rules: &ScriptRules, places: Option<&OsStr>) -> Result<ScriptFacts, ScriptTrouble> {
    let folder = rules.folder.as_deref().map(Path::new);
    let folder = folder
        .filter(|f| f.is_absolute() && f.is_dir())
        .ok_or(ScriptTrouble::NoFolder)?;
    let program = find(&rules.program, folder, places)?;
    if is_batch(&program) {
        return Err(ScriptTrouble::BatchFile);
    }
    let mut hash = Sha256::new();
    for text in [
        b"script 1".as_slice(),
        rules.program.as_bytes(),
        program.as_os_str().as_encoded_bytes(),
    ] {
        part(&mut hash, text);
    }
    match File::open(&program) {
        Ok(_) => content(&mut hash, &program, &mut BYTES.clone())?,
        // Some executables can't be read. Hash only their name then.
        Err(_) => part(&mut hash, b""),
    }
    part(&mut hash, &(rules.arguments.len() as u64).to_le_bytes());
    for a in &rules.arguments {
        part(&mut hash, a.as_bytes());
    }
    part(&mut hash, folder.as_os_str().as_encoded_bytes());
    let mut left = BYTES;
    let mut names = Vec::new();
    for file in files(folder)? {
        let name = file.strip_prefix(folder).unwrap_or(&file);
        part(&mut hash, name.as_os_str().as_encoded_bytes());
        content(&mut hash, &file, &mut left)?;
        names.push(name.to_string_lossy().replace('\\', "/"));
    }
    Ok(ScriptFacts {
        program,
        files: names,
        mark: hash.finalize().iter().map(|b| format!("{b:02x}")).collect(),
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed test should stop")]

    use super::*;

    fn set_up() -> (tempfile::TempDir, ScriptRules) {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join(format!("tool{}", env::consts::EXE_SUFFIX));
        fs::copy(env::current_exe().unwrap(), &program).unwrap();
        let folder = dir.path().join("script");
        fs::create_dir_all(folder.join("part")).unwrap();
        fs::write(folder.join("main.py"), "print(1)").unwrap();
        fs::write(folder.join("part/more.py"), "x = 1").unwrap();
        let rules = ScriptRules {
            program: program.to_str().unwrap().to_owned(),
            arguments: vec!["main.py".to_owned()],
            folder: Some(folder.to_str().unwrap().to_owned()),
        };
        (dir, rules)
    }

    #[test]
    fn any_change_gives_another_mark_and_undoing_it_the_same() {
        let (dir, rules) = set_up();
        let folder = dir.path().join("script");
        let first = look(&rules).unwrap();
        assert_eq!(first.files, ["main.py", "part/more.py"]);
        assert_eq!(look(&rules).unwrap(), first);
        let mark = || look(&rules).unwrap().mark;

        fs::write(folder.join("part/more.py"), "x = 2").unwrap();
        assert_ne!(mark(), first.mark, "a file with the same length");
        fs::write(folder.join("part/more.py"), "x = 1").unwrap();
        assert_eq!(mark(), first.mark);
        fs::write(folder.join("new"), "").unwrap();
        assert_ne!(mark(), first.mark, "an empty new file");
        fs::rename(folder.join("new"), folder.join("newer")).unwrap();
        fs::remove_file(folder.join("newer")).unwrap();
        fs::rename(folder.join("main.py"), folder.join("main2.py")).unwrap();
        assert_ne!(mark(), first.mark, "another name");
        fs::rename(folder.join("main2.py"), folder.join("main.py")).unwrap();
        assert_eq!(mark(), first.mark);

        let other = |change: &dyn Fn(&mut ScriptRules)| {
            let mut r = rules.clone();
            change(&mut r);
            look(&r).unwrap().mark
        };
        assert_ne!(other(&|r| r.arguments.push(String::new())), first.mark);
        assert_ne!(other(&|r| r.arguments[0] = "main.p".to_owned()), first.mark);
        let mut program = fs::OpenOptions::new().append(true).open(&rules.program).unwrap();
        io::Write::write_all(&mut program, b"more").unwrap();
        drop(program);
        assert_ne!(mark(), first.mark, "another program with the same name");
    }

    #[test]
    fn what_cannot_be_started_says_why() {
        let (dir, rules) = set_up();
        let trouble = |change: &dyn Fn(&mut ScriptRules)| {
            let mut r = rules.clone();
            change(&mut r);
            look(&r).unwrap_err()
        };
        assert_eq!(trouble(&|r| r.folder = None), ScriptTrouble::NoFolder);
        assert_eq!(
            trouble(&|r| r.folder = Some("script".into())),
            ScriptTrouble::NoFolder
        );
        assert_eq!(
            trouble(&|r| r.program = "no-such-program-here".into()),
            ScriptTrouble::NoProgram
        );
        assert_eq!(
            trouble(&|r| r.program = "./main.py".into()),
            ScriptTrouble::NoProgram
        );
        assert_eq!(trouble(&|r| r.program = String::new()), ScriptTrouble::NoProgram);
        assert_eq!(
            trouble(&|r| r.program = "run.BAT".into()),
            ScriptTrouble::BatchFile
        );
        for i in 0..FILES {
            fs::write(dir.path().join("script").join(i.to_string()), "").unwrap();
        }
        assert_eq!(trouble(&|_| ()), ScriptTrouble::TooLarge);
    }

    #[test]
    fn a_bare_name_is_never_taken_from_the_folder() {
        let (dir, mut rules) = set_up();
        let name = format!("tool{}", env::consts::EXE_SUFFIX);
        fs::copy(dir.path().join(&name), dir.path().join("script").join(&name)).unwrap();
        rules.program = "tool".to_owned();
        assert_eq!(look_in(&rules, None), Err(ScriptTrouble::NoProgram));
        let relative = OsStr::new(".");
        assert_eq!(look_in(&rules, Some(relative)), Err(ScriptTrouble::NoProgram));
        let found = look_in(&rules, Some(dir.path().as_os_str())).unwrap();
        assert_eq!(found.program, dir.path().join(&name));
        rules.program = "./tool".to_owned();
        let own = look_in(&rules, None).unwrap().program;
        assert_eq!(
            fs::canonicalize(own).unwrap(),
            fs::canonicalize(dir.path().join("script").join(&name)).unwrap()
        );
    }

    #[test]
    fn links_are_refused() {
        let (dir, rules) = set_up();
        let link = dir.path().join("script").join("link");
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.path(), link).unwrap();
        #[cfg(windows)]
        {
            // Junctions don't need special rights.
            let made = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .arg(&link)
                .arg(dir.path())
                .output();
            assert!(made.unwrap().status.success());
        }
        assert_eq!(look(&rules).unwrap_err(), ScriptTrouble::HasLinks);
    }
}
