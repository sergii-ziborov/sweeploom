//! The batch body that runs on the "sweeploom-watch-files" thread: the meta
//! pass (exe facts, project roots), then one bounded listing.

use std::path::Path;
use std::time::SystemTime;

use sweeploom_core::ProcessKey;
use sweeploom_procio::Listing;

use super::super::memory::{ExeMeta, ms};
use super::super::places::{Places, normalize_versions};
use super::super::rules_file::keep;
use super::{Job, META_MAX, Reply, Runner};
/// The batch body: meta pass first, then one listing.
pub(crate) fn run(job: Job, places: &Places, runner: Runner) -> Reply {
    let mut reply = Reply {
        hot: job.hot,
        ..Reply::default()
    };
    for (canon, real) in job.meta.exes.iter().take(META_MAX) {
        reply.exes.push((canon.clone(), exe_meta(real)));
    }
    let left = META_MAX.saturating_sub(reply.exes.len());
    for (canon, real) in job.meta.roots.iter().take(left) {
        reply.roots.push((canon.clone(), in_project(real, places)));
    }
    let mut sink = |key: ProcessKey, listing: Listing| match listing {
        Listing::Files { items, .. } => {
            reply
                .extra
                .push((key, super::super::activity::extra(&items, places)));
            reply.lists.push((key, keep(items, places)));
        }
        Listing::Denied(_) | Listing::Unsupported(_) | Listing::Gone => reply.not_covered += 1,
    };
    runner(&job.keys, &job.limits, &mut sink);
    reply
}

fn exe_meta(path: &Path) -> ExeMeta {
    let meta = std::fs::metadata(path).ok();
    let exists = path.try_exists().ok();
    ExeMeta {
        created_ms: meta.and_then(|meta| meta.created().ok()).map(ms),
        exists,
        sibling: exists == Some(false) && sibling_version(path),
        checked_ms: ms(SystemTime::now()),
    }
}

/// Another version folder of the same product holds the same file name.
fn sibling_version(path: &Path) -> bool {
    let (Some(name), Some(dir)) = (path.file_name(), path.parent()) else {
        return false;
    };
    let (Some(dir_name), Some(up)) = (dir.file_name(), dir.parent()) else {
        return false;
    };
    let dir_name = dir_name.to_string_lossy().to_lowercase();
    let product = normalize_versions(&dir_name, '/');
    if product == dir_name {
        return false;
    }
    let Ok(entries) = std::fs::read_dir(up) else {
        return false;
    };
    entries.flatten().take(256).any(|entry| {
        let other = entry.file_name().to_string_lossy().to_lowercase();
        other != dir_name
            && normalize_versions(&other, '/') == product
            && entry.path().join(name).exists()
    })
}

/// A project marker in the folder or one of its parents below home.
fn in_project(dir: &Path, places: &Places) -> bool {
    const MARKERS: &[&str] = &[
        ".git",
        "Cargo.toml",
        "package.json",
        "pyproject.toml",
        "go.mod",
        ".hg",
        "pom.xml",
        "build.gradle",
    ];
    let mut at = Some(dir);
    for _ in 0..8 {
        let Some(here) = at else {
            return false;
        };
        if places.canon(here) == places.home || here.parent().is_none() {
            return false;
        }
        if MARKERS.iter().any(|marker| here.join(marker).exists()) {
            return true;
        }
        at = here.parent();
    }
    false
}
