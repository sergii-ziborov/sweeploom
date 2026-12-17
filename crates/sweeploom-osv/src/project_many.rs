//! Packages from several project folders at once, with a fair package cap and
//! a record of which project uses which package.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::model::Package;
use crate::project::{self, ProjectOptions};

/// Distinct packages one project check may send.
pub(crate) const MAX_PACKAGES: usize = 6000;
/// Per-project notes shown before the rest are summed up.
const MAX_PROJECT_NOTES: usize = 12;
const CHOOSE: &str = "Choose a project containing a lockfile such as Cargo.lock, package-lock.json, yarn.lock, pnpm-lock.yaml, poetry.lock, composer.lock, or Gemfile.lock, or exact pins in requirements.txt.";

pub(crate) struct Many {
    /// Distinct packages, at most the cap.
    pub packages: Vec<Package>,
    /// For each package, the project folders that use it.
    pub used_in: Vec<Vec<PathBuf>>,
    pub notes: Vec<String>,
    /// Some project had packages left out by the cap.
    pub cut: bool,
}

type Key = (String, String, String);

fn key(pkg: &Package) -> Key {
    (pkg.ecosystem.clone(), pkg.name.clone(), pkg.version.clone())
}

pub(crate) fn collect(roots: &[PathBuf], options: &ProjectOptions) -> Result<Many, String> {
    collect_with(roots, MAX_PACKAGES, options)
}

pub(crate) fn collect_with(
    roots: &[PathBuf],
    cap: usize,
    options: &ProjectOptions,
) -> Result<Many, String> {
    let mut seen = HashSet::new();
    let roots: Vec<&PathBuf> = roots.iter().filter(|root| seen.insert(*root)).collect();
    // Another root of this check is left to its own read, not read again as a member.
    let claimed: HashSet<PathBuf> = roots.iter().map(|root| (*root).clone()).collect();
    let single = roots.len() == 1;
    if roots.is_empty() || (single && !roots[0].is_dir()) {
        return Err("The project folder is unavailable.".to_owned());
    }
    let mut projects: Vec<(&Path, Vec<Package>)> = Vec::new();
    let mut notes = Vec::new();
    let mut files = Vec::new();
    let (mut extra_notes, mut with_locks) = (0, 0);
    for root in roots {
        if !root.is_dir() {
            notes.push(format!("{} is unavailable and was skipped.", label(root)));
            continue;
        }
        let read = project::read_root(root, options, &claimed);
        for note in read.notes {
            if notes.len() < MAX_PROJECT_NOTES || single {
                notes.push(if single {
                    note
                } else {
                    format!("{}: {note}", label(root))
                });
            } else {
                extra_notes += 1;
            }
        }
        with_locks += usize::from(!read.files.is_empty());
        files.extend(read.files);
        projects.push((root, distinct(read.packages)));
    }
    if extra_notes > 0 {
        notes.push(format!("{extra_notes} more notes were left out."));
    }
    notes.insert(0, summary(single, &files, with_locks, projects.len()));
    let (packages, used_in, cut) = select(&projects, cap, &mut notes);
    Ok(Many {
        packages,
        used_in,
        notes,
        cut,
    })
}

fn summary(single: bool, files: &[String], with_locks: usize, folders: usize) -> String {
    if files.is_empty() {
        CHOOSE.to_owned()
    } else if single {
        format!("Read {}", files.join(", "))
    } else {
        format!(
            "Read {} lockfiles in {with_locks} of {folders} folders",
            files.len()
        )
    }
}

fn label(root: &Path) -> String {
    root.file_name()
        .and_then(|name| name.to_str())
        .map_or_else(|| root.display().to_string(), str::to_owned)
}

fn distinct(packages: Vec<Package>) -> Vec<Package> {
    let mut seen = HashSet::new();
    packages
        .into_iter()
        .filter(|pkg| seen.insert(key(pkg)))
        .collect()
}

/// Take packages round-robin across projects until `cap` distinct ones are
/// chosen, so one large project cannot use up the budget of the others. A
/// package a second project shares costs nothing.
fn select(
    projects: &[(&Path, Vec<Package>)],
    cap: usize,
    notes: &mut Vec<String>,
) -> (Vec<Package>, Vec<Vec<PathBuf>>, bool) {
    let mut index: HashMap<Key, usize> = HashMap::new();
    let mut packages: Vec<Package> = Vec::new();
    let rounds = projects
        .iter()
        .map(|(_, list)| list.len())
        .max()
        .unwrap_or(0);
    for round in 0..rounds {
        for (_, list) in projects {
            let Some(pkg) = list.get(round) else {
                continue;
            };
            if packages.len() < cap && !index.contains_key(&key(pkg)) {
                index.insert(key(pkg), packages.len());
                packages.push(pkg.clone());
            }
        }
    }
    let mut used_in = vec![Vec::new(); packages.len()];
    let mut cut: Vec<&Path> = Vec::new();
    for (root, list) in projects {
        let mut left_out = false;
        for pkg in list {
            match index.get(&key(pkg)) {
                Some(&at) => used_in[at].push(root.to_path_buf()),
                None => left_out = true,
            }
        }
        if left_out {
            cut.push(root);
        }
    }
    if let Some(first) = cut.first() {
        notes.push(format!(
            "Stopped after {cap} distinct packages. Projects checked only in part: {}, starting with {}.",
            cut.len(),
            label(first)
        ));
    }
    (packages, used_in, !cut.is_empty())
}

#[cfg(test)]
#[path = "project_many_tests.rs"]
mod tests;
