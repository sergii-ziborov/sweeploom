//! Read resolved dependencies from a project selected in SweepLoom.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use crate::lang_parse::composer_doc;
use crate::model::{Package, push};

#[path = "project_npm.rs"]
mod npm;

const MAX_FILE_BYTES: u64 = 12 * 1024 * 1024;
const FILES: [&str; 4] = [
    "Cargo.lock",
    "package-lock.json",
    "composer.lock",
    "requirements.txt",
];

pub(crate) fn collect(root: &Path) -> Result<(Vec<Package>, Vec<String>), String> {
    if !root.is_dir() {
        return Err("The project folder is unavailable.".to_owned());
    }
    let mut packages = Vec::new();
    let mut notes = Vec::new();
    let mut found = Vec::new();
    for name in FILES {
        let Some(text) = read(root, name)? else {
            continue;
        };
        let previous = packages.len();
        let complete = match name {
            "Cargo.lock" => cargo(&text, &mut packages),
            "package-lock.json" => npm::collect(&text, &mut packages),
            "composer.lock" => composer(&text, &mut packages),
            _ => requirements(&text, &mut packages),
        };
        if !complete {
            notes.push(format!("Some entries in {name} were skipped. Check compatible lockfiles and use exact versions."));
        }
        if packages.len() > previous {
            found.push(name);
        }
    }
    if found.is_empty() {
        notes.push("Choose a project containing Cargo.lock, package-lock.json, composer.lock, or exact pins in requirements.txt.".to_owned());
    } else {
        notes.insert(0, format!("Read {}", found.join(", ")));
    }
    Ok((packages, notes))
}

fn read(root: &Path, name: &str) -> Result<Option<String>, String> {
    let path = root.join(name);
    let metadata = match std::fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Could not inspect {name}: {error}")),
    };
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
        return Err(format!("{name} must be a regular file under 12 MiB."));
    }
    let file = File::open(path).map_err(|error| format!("Could not open {name}: {error}"))?;
    let mut text = String::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|error| format!("Could not read {name}: {error}"))?;
    if text.len() as u64 > MAX_FILE_BYTES {
        return Err(format!("{name} is larger than 12 MiB."));
    }
    Ok(Some(text))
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

fn composer(text: &str, out: &mut Vec<Package>) -> bool {
    let Ok(doc) = serde_json::from_str::<serde_json::Value>(text) else {
        return false;
    };
    for key in ["packages", "packages-dev"] {
        if let Some(items) = doc.get(key) {
            for (name, version) in composer_doc(&items.to_string()) {
                push(out, &name, &version, "Packagist", "composer.lock");
            }
        }
    }
    true
}

fn requirements(text: &str, out: &mut Vec<Package>) -> bool {
    let mut complete = true;
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if line.is_empty() || line.starts_with("--hash=") {
            continue;
        }
        let Some((name, version)) = line.split_once("==") else {
            complete = false;
            continue;
        };
        let name = name.split('[').next().unwrap_or(name).trim();
        let version = version
            .split([';', ' ', '\t', '\\'])
            .next()
            .unwrap_or_default();
        if name.is_empty()
            || !name
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || "-_.".contains(ch))
            || !version.starts_with(|ch: char| ch.is_ascii_digit())
            || version.contains(['*', '=', ',', '<', '>', '!', '@'])
        {
            complete = false;
            continue;
        }
        push(
            out,
            &name.to_ascii_lowercase().replace('_', "-"),
            version,
            "PyPI",
            "requirements.txt",
        );
    }
    complete
}

#[cfg(test)]
#[path = "project_tests.rs"]
mod tests;
