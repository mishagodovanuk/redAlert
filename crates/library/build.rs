//! Embeds the default sources, recipes and rules, so that no provider names appear in the code.

use std::{
    collections::HashSet,
    env,
    fmt::Write as _,
    fs, io,
    path::{Path, PathBuf},
};

fn list(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found: Vec<PathBuf> = fs::read_dir(folder)?
        .map(|e| e.map(|e| e.path()))
        .collect::<io::Result<_>>()?;
    found.sort();
    Ok(found)
}

/// Generates a Rust array of (id, YAML).
fn embed(mut files: Vec<PathBuf>) -> io::Result<String> {
    files.retain(|f| f.extension().is_some_and(|e| e == "yaml"));
    let mut ids = HashSet::new();
    let mut code = String::from("&[\n");
    for file in files {
        println!("cargo::rerun-if-changed={}", file.display()); // the mtime of a folder doesn't change with its files
        let id = file
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if !ids.insert(id.clone()) {
            return Err(io::Error::other(format!("two defaults have the id {id}")));
        }
        let path = fs::canonicalize(&file)?;
        let _ = writeln!(code, "({id:?}, include_str!({path:?})),");
    }
    code.push(']');
    Ok(code)
}

fn main() -> io::Result<()> {
    let folder = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default()).join("../../sources");
    println!("cargo::rerun-if-changed={}", folder.display());
    // Runnable sources first, then the folders of links.
    let mut files = list(&folder)?;
    let mut folders: Vec<PathBuf> = files.iter().filter(|f| f.is_dir()).cloned().collect();
    folders.sort();
    for folder in folders {
        println!("cargo::rerun-if-changed={}", folder.display());
        files.extend(list(&folder)?);
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap_or_default());
    fs::write(out.join("defaults.rs"), embed(files)?)?;
    for name in ["recipes", "rules"] {
        let folder = folder.join("..").join(name);
        println!("cargo::rerun-if-changed={}", folder.display());
        fs::write(out.join(name).with_extension("rs"), embed(list(&folder)?)?)?;
    }
    Ok(())
}
