//! Read resolved dependencies from a project selected in SweepLoom.
//!
//! The lockfiles of a project are the ones in its folder and in its members
//! (see [`walk`]). A lockfile that is too large, a symbolic link, a cloud-only
//! placeholder, or unreadable is a note for that file; so is one that does not
//! parse. Neither stops the other lockfiles or the other projects. Only the
//! names in [`LOCKFILE_NAMES`] are ever opened.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::model::{Package, push};

#[path = "project_build.rs"]
mod build;
#[path = "project_bun.rs"]
mod bun;
#[path = "project_go.rs"]
mod go;
#[path = "project_npm.rs"]
mod npm;
#[path = "project_other.rs"]
mod other;
#[path = "project_pnpm.rs"]
mod pnpm;
#[path = "project_py.rs"]
mod py;
#[path = "project_read.rs"]
mod read;
#[path = "project_ruby.rs"]
mod ruby;
#[path = "project_walk.rs"]
mod walk;
#[path = "project_yarn.rs"]
mod yarn;

/// Every file name read from a project. This is the canonical list: the
/// storage crate's walk reports a superset (it also tracks lockfiles this crate
/// does not read yet), and a test keeps the two in step.
pub const LOCKFILE_NAMES: [&str; 16] = [
    "Cargo.lock",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "bun.lock",
    "composer.lock",
    "poetry.lock",
    "uv.lock",
    "pdm.lock",
    "Pipfile.lock",
    "requirements.txt",
    "go.sum",
    "Gemfile.lock",
    "packages.lock.json",
    "gradle.lockfile",
];

/// What a check reads beyond the defaults.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectOptions {
    /// Go module prefixes that are private (`github.com/acme`, `*.corp.example`).
    /// `None` leaves go.sum unread: a module path names a repository, so Go is
    /// checked only once the owner has said which paths are private.
    pub go_private: Option<Vec<String>>,
}

impl ProjectOptions {
    /// Options that read go.sum, skipping modules under the prefixes in `list`
    /// (separated by commas, spaces or new lines). An empty list leaves Go off.
    #[must_use]
    pub fn with_go_private(list: &str) -> Self {
        let prefixes = go::patterns(list);
        Self {
            go_private: (!prefixes.is_empty()).then_some(prefixes),
        }
    }
}

/// What was read in one project: its folder and its members.
pub(crate) struct Lockfiles {
    pub packages: Vec<Package>,
    /// Lockfiles that named at least one package, as paths below the project
    /// folder (`package-lock.json`, `frontend/package-lock.json`).
    pub files: Vec<String>,
    pub notes: Vec<String>,
}

/// True when `name` is a file name SweepLoom reads.
pub(crate) fn is_listed(name: &str) -> bool {
    LOCKFILE_NAMES.contains(&name)
}

/// True when `root` holds a lockfile SweepLoom reads.
pub(crate) fn has_lockfile(root: &Path) -> bool {
    LOCKFILE_NAMES
        .iter()
        .any(|name| std::fs::symlink_metadata(root.join(name)).is_ok())
}

/// Read the lockfiles of the project at `root` and of its members. A folder in
/// `claimed` is another project of the same check and is left to it. Never
/// fails: what could not be read is a note.
pub(crate) fn read_root(
    root: &Path,
    options: &ProjectOptions,
    claimed: &HashSet<PathBuf>,
) -> Lockfiles {
    let mut found = Lockfiles {
        packages: Vec::new(),
        files: Vec::new(),
        notes: Vec::new(),
    };
    let (dirs, cut) = walk::lock_dirs(root, claimed);
    for dir in dirs {
        for name in dir.names {
            let label = format!("{}{name}", dir.prefix);
            if name == "go.sum" && options.go_private.is_none() {
                found.notes.push(format!(
                    "{label} was not read: a Go module path can name a private repository. Set private module prefixes to check Go."
                ));
                continue;
            }
            match read::open(&dir.path, name, &label) {
                read::Opened::Missing | read::Opened::Refused => {}
                read::Opened::Skipped(note) => found.notes.push(note),
                read::Opened::Text(text) => parse(name, &label, &text, options, &mut found),
            }
        }
    }
    found.notes.extend(cut);
    found
}

/// Parse one lockfile into `found`. A package's source and every note name the
/// file by its path below the project, not by its bare name.
fn parse(name: &str, label: &str, text: &str, options: &ProjectOptions, found: &mut Lockfiles) {
    let (packages, notes) = (found.packages.len(), found.notes.len());
    let (out, log) = (&mut found.packages, &mut found.notes);
    let complete = match name {
        "Cargo.lock" => cargo(text, out),
        "package-lock.json" | "npm-shrinkwrap.json" => npm::collect(name, text, out, log),
        "yarn.lock" => yarn::collect(text, out, log),
        "pnpm-lock.yaml" => pnpm::collect(text, out, log),
        "bun.lock" => bun::collect(text, out, log),
        "composer.lock" => other::composer(text, out, log),
        "poetry.lock" => py::poetry(text, out, log),
        "uv.lock" => py::uv(text, out, log),
        "pdm.lock" => py::pdm(text, out, log),
        "Pipfile.lock" => py::pipfile(text, out, log),
        "go.sum" => go::collect(text, options.go_private.as_deref().unwrap_or(&[]), out, log),
        "Gemfile.lock" => ruby::collect(text, out, log),
        "packages.lock.json" => build::nuget(text, out, log),
        "gradle.lockfile" => build::gradle(text, out, log),
        _ => other::requirements(text, out, log),
    };
    if !complete {
        found.notes.push(format!("Some entries in {label} were skipped. Check compatible lockfiles and use exact versions."));
    }
    if label != name {
        for note in &mut found.notes[notes..] {
            if let Some(rest) = note.strip_prefix(name) {
                *note = format!("{label}{rest}");
            }
        }
    }
    if found.packages.len() > packages {
        for package in &mut found.packages[packages..] {
            package.source = label.to_owned();
        }
        found.files.push(label.to_owned());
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
#[cfg(test)]
#[path = "project_tests_js.rs"]
mod tests_js;
#[cfg(test)]
#[path = "project_tests_members.rs"]
mod tests_members;
#[cfg(test)]
#[path = "project_tests_misc.rs"]
mod tests_misc;
#[cfg(test)]
#[path = "project_tests_py.rs"]
mod tests_py;
