//! The project check job: a folder of repos is split into its projects, then
//! OSV is asked once for every distinct package version they name.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use sweeploom_osv::{OsvCache, Report};
use sweeploom_platform::UserLocations;
use sweeploom_storage::{DiscoverLimits, discover_projects_with, is_project_marker_name};

/// Project folders one check may read.
const MAX_PROJECTS: usize = 2048;
/// Folders named in a "Used in" tooltip before the rest are counted.
const SHOWN: usize = 8;

/// Check the chosen folder, or every project inside it when it is not a
/// project itself.
pub(super) fn run(folder: &Path, locations: &UserLocations) -> Result<Report, String> {
    let roots = project_roots(folder, &discover);
    let path = cache_path(locations);
    let mut cache = OsvCache::load(&path);
    let mut report = sweeploom_osv::check_projects_cached(&roots, &mut cache)?;
    if let Err(error) = cache.save(&path) {
        report
            .notes
            .push(format!("Could not save the OSV cache: {error}"));
        report.partial = true;
    }
    if roots.len() > 1 {
        report.notes.insert(
            0,
            format!(
                "Found {} project folders under {}.",
                roots.len(),
                folder.display()
            ),
        );
    }
    Ok(report)
}

pub(super) fn cache_path(locations: &UserLocations) -> PathBuf {
    locations.cache.as_ref().map_or_else(
        || locations.app_data.join("osv.json"),
        |cache| cache.join("sweeploom/osv.json"),
    )
}

fn discover(folder: &Path) -> Vec<PathBuf> {
    discover_projects_with(
        &[folder.to_path_buf()],
        MAX_PROJECTS,
        &DiscoverLimits::review(),
        &AtomicBool::new(false),
        &|_| {},
    )
}

/// `folder` when it holds a lockfile or a project marker, plus every nested
/// project `discover` finds. Falls back to `folder` when it finds none (the
/// check then explains what to choose).
pub(super) fn project_roots(
    folder: &Path,
    discover: &dyn Fn(&Path) -> Vec<PathBuf>,
) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if sweeploom_osv::has_lockfile(folder) || has_marker(folder) {
        roots.push(folder.to_path_buf());
    }
    for found in discover(folder) {
        if !roots.contains(&found) {
            roots.push(found);
        }
    }
    if roots.is_empty() {
        roots.push(folder.to_path_buf());
    }
    roots
}

fn has_marker(folder: &Path) -> bool {
    std::fs::read_dir(folder).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(is_project_marker_name)
        })
    })
}

/// "repoA, repoB" for a tooltip: the folders relative to the chosen folder, or
/// the chosen folder's own name when it is the project.
pub(super) fn used_in(projects: &[PathBuf], base: &Path) -> String {
    let name = |path: &PathBuf| match path.strip_prefix(base) {
        Ok(rest) if rest.as_os_str().is_empty() => base_name(base),
        Ok(rest) => rest.to_string_lossy().replace('\\', "/"),
        Err(_) => base_name(path),
    };
    let mut names: Vec<String> = projects.iter().take(SHOWN).map(name).collect();
    if projects.len() > SHOWN {
        names.push(format!("and {} more", projects.len() - SHOWN));
    }
    names.join(", ")
}

fn base_name(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .map_or_else(|| path.display().to_string(), str::to_owned)
}

#[cfg(test)]
#[path = "advisories_job_tests.rs"]
mod tests;
