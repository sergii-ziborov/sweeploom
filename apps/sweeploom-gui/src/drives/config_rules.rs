//! Rules the job editor and the loader apply to settings (B.3 validation rules 1, 2 and 4),
//! and the ids of new drives and jobs.
//!
//! **Interim:** package B1 owns validation in the engine crate. Until its checks are exported,
//! these keep the GUI from saving a target the engine would refuse.

use std::hash::{BuildHasher, Hasher, RandomState};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use sweeploom_drivesync::{DriveConfig, LIMITS};
use sweeploom_storage::path_file_name;

/// Names Windows reserves, with or without an extension.
const RESERVED: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];

fn components(path: &str) -> Vec<&str> {
    path.split(['/', '\\']).collect()
}

fn reserved(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or(part).to_ascii_uppercase();
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix)
            .is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']))
    };
    RESERVED.contains(&stem.as_str()) || numbered("COM") || numbered("LPT")
}

/// Why `path` cannot be a folder below the drive's root, or `None` when it can (rule 1).
pub(super) fn rel_problem(path: &str) -> Option<&'static str> {
    if path.trim().is_empty() {
        return Some("Enter a folder name.");
    }
    if path.chars().count() > 200 {
        return Some("Use at most 200 characters.");
    }
    if path.starts_with(['\\', '/']) || path.contains(':') {
        return Some(
            "Use a folder name below the drive, without a drive letter or a leading slash.",
        );
    }
    let parts = components(path);
    if parts.len() > 8 {
        return Some("Use at most 8 nested folders.");
    }
    for part in parts {
        if part.is_empty() || part == "." || part == ".." {
            return Some("Folder names cannot be empty, '.' or '..'.");
        }
        if part.eq_ignore_ascii_case(".sweeploom-sync") {
            return Some("That name is used by SweepLoom on the drive.");
        }
        if reserved(part) {
            return Some("Windows reserves that name.");
        }
        if part.ends_with(['.', ' ']) {
            return Some("A folder name cannot end with a dot or a space.");
        }
        if part
            .chars()
            .any(|c| c.is_control() || "<>\"|?*".contains(c))
        {
            return Some("Use letters, digits and ordinary punctuation only.");
        }
    }
    None
}

fn folded(path: &str) -> Vec<String> {
    components(path)
        .into_iter()
        .map(str::to_lowercase)
        .collect()
}

/// True when one target is, or lies inside, the other (rule 2: targets must be disjoint).
pub(super) fn overlaps(a: &str, b: &str) -> bool {
    let (a, b) = (folded(a), folded(b));
    let n = a.len().min(b.len());
    a[..n] == b[..n]
}

/// The first reason `drive` cannot run, shown as "Fix the settings of this drive" (rule 4).
pub(super) fn problem(drive: &DriveConfig) -> Option<String> {
    if let Some(why) = rel_problem(&drive.root_dir) {
        return Some(format!("Folder on the drive: {why}"));
    }
    if drive.jobs.len() > LIMITS.jobs {
        return Some(format!("At most {} folders per drive.", LIMITS.jobs));
    }
    let folders: Vec<_> = drive.jobs.iter().filter(|job| !job.is_vault()).collect();
    for (at, job) in folders.iter().enumerate() {
        if let Some(why) = rel_problem(&job.target) {
            return Some(format!("{}: {why}", job.name));
        }
        if job.excludes.len() > LIMITS.excludes {
            return Some(format!("{}: too many exclude patterns.", job.name));
        }
        if let Some(other) = folders[..at]
            .iter()
            .find(|o| overlaps(&o.target, &job.target))
        {
            return Some(format!("{} and {} share a folder.", other.name, job.name));
        }
    }
    None
}

/// The default target for a source folder: its name, with ` (2)`, ` (3)` on a clash.
pub(super) fn default_target(source: &Path, taken: &[&str]) -> String {
    let name = path_file_name(source);
    let base = name.trim_matches(['.', ' ']);
    let base = if base.is_empty() {
        "Folder".to_owned()
    } else {
        base.to_owned()
    };
    let clash = |name: &str| taken.iter().any(|other| overlaps(other, name));
    if !clash(&base) {
        return base;
    }
    (2..)
        .map(|n| format!("{base} ({n})"))
        .find(|name| !clash(name))
        .unwrap_or(base)
}

fn random_u64() -> u64 {
    let mut hasher = RandomState::new().build_hasher();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |span| span.as_nanos());
    hasher.write_u128(nanos);
    hasher.finish()
}

/// `d-5f2c41d0` or `j-1a2b3c4d`.
pub(super) fn new_id(prefix: char) -> String {
    format!("{prefix}-{:08x}", random_u64() as u32)
}

/// A random version-4 UUID as text, for the marker written on a drive.
pub(super) fn new_marker() -> String {
    let (hi, lo) = (random_u64(), random_u64());
    let hi = (hi & !0xF000) | 0x4000;
    let lo = (lo & 0x3FFF_FFFF_FFFF_FFFF) | 0x8000_0000_0000_0000;
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        hi >> 32,
        (hi >> 16) & 0xFFFF,
        hi & 0xFFFF,
        lo >> 48,
        lo & 0xFFFF_FFFF_FFFF
    )
}

/// Vault jobs have no folder source.
pub(super) trait JobExt {
    /// The job copies the vault file.
    fn is_vault(&self) -> bool;
}

impl JobExt for sweeploom_drivesync::Job {
    fn is_vault(&self) -> bool {
        self.source == sweeploom_drivesync::Source::Vault
    }
}
