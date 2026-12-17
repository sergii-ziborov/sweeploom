//! Read resolved dependencies from a project selected in SweepLoom.
//!
//! A lockfile that is too large, a symbolic link, or unreadable is a note for
//! that file. It never stops the other lockfiles or the other projects.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use crate::model::{Package, push};

#[path = "project_npm.rs"]
mod npm;
#[path = "project_other.rs"]
mod other;

const MAX_FILE_BYTES: u64 = 12 * 1024 * 1024;
const FILES: [&str; 4] = [
    "Cargo.lock",
    "package-lock.json",
    "composer.lock",
    "requirements.txt",
];

/// What was read at the root of one project folder.
pub(crate) struct Lockfiles {
    pub packages: Vec<Package>,
    /// Lockfiles that named at least one package.
    pub files: Vec<&'static str>,
    pub notes: Vec<String>,
}

/// True when `root` holds a lockfile SweepLoom reads.
pub(crate) fn has_lockfile(root: &Path) -> bool {
    FILES
        .iter()
        .any(|name| std::fs::symlink_metadata(root.join(name)).is_ok())
}

/// Read the lockfiles at the root of `root`. Never fails: what could not be
/// read is a note.
pub(crate) fn read_root(root: &Path) -> Lockfiles {
    let mut found = Lockfiles {
        packages: Vec::new(),
        files: Vec::new(),
        notes: Vec::new(),
    };
    for name in FILES {
        let text = match open(root, name) {
            Opened::Missing => continue,
            Opened::Skipped(note) => {
                found.notes.push(note);
                continue;
            }
            Opened::Text(text) => text,
        };
        let previous = found.packages.len();
        let complete = match name {
            "Cargo.lock" => cargo(&text, &mut found.packages),
            "package-lock.json" => npm::collect(&text, &mut found.packages, &mut found.notes),
            "composer.lock" => other::composer(&text, &mut found.packages, &mut found.notes),
            _ => other::requirements(&text, &mut found.packages, &mut found.notes),
        };
        if !complete {
            found.notes.push(format!("Some entries in {name} were skipped. Check compatible lockfiles and use exact versions."));
        }
        if found.packages.len() > previous {
            found.files.push(name);
        }
    }
    found
}

enum Opened {
    Missing,
    Skipped(String),
    Text(String),
}

fn open(root: &Path, name: &str) -> Opened {
    let path = root.join(name);
    let metadata = match std::fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Opened::Missing,
        Err(error) => return Opened::Skipped(format!("{name} was not read: {error}.")),
    };
    if metadata.file_type().is_symlink() {
        return Opened::Skipped(format!("{name} is a symbolic link and was not followed."));
    }
    if !metadata.is_file() {
        return Opened::Skipped(format!("{name} is not a regular file and was not read."));
    }
    if metadata.len() > MAX_FILE_BYTES {
        return Opened::Skipped(format!("{name} is larger than 12 MiB and was not read."));
    }
    let mut text = String::new();
    let read =
        File::open(&path).and_then(|file| file.take(MAX_FILE_BYTES + 1).read_to_string(&mut text));
    match read {
        Err(error) => Opened::Skipped(format!("{name} was not read: {error}.")),
        Ok(_) if text.len() as u64 > MAX_FILE_BYTES => {
            Opened::Skipped(format!("{name} is larger than 12 MiB and was not read."))
        }
        Ok(_) => Opened::Text(text),
    }
}

fn cargo(text: &str, out: &mut Vec<Package>) -> bool {
    let Ok(doc) = text.parse::<toml::Table>() else {
        return false;
    };
    let Some(packages) = doc.get("package").and_then(toml::Value::as_array) else {
        return false;
    };
    for package in packages {
        let Some(source) = package.get("source").and_then(toml::Value::as_str) else {
            continue;
        };
        if !matches!(
            source.trim_end_matches('/'),
            "registry+https://github.com/rust-lang/crates.io-index"
                | "registry+https://index.crates.io"
        ) {
            continue;
        }
        if let (Some(name), Some(version)) = (
            package.get("name").and_then(toml::Value::as_str),
            package.get("version").and_then(toml::Value::as_str),
        ) {
            push(out, name, version, "crates.io", "Cargo.lock");
        }
    }
    true
}

#[cfg(test)]
#[path = "project_tests.rs"]
mod tests;
