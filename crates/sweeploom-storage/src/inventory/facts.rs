//! What an Explorer walk learns about projects at no extra syscall: the marker and lockfile
//! names already in each directory listing, and which subtrees it read to the end.
//!
//! Nothing here opens a file. Names, sizes and mtimes come from the listing the walk makes
//! anyway. The registry turns these facts into projects; the walk itself keeps no state about
//! them beyond the report fields below, which are stripped before a scan is archived (see
//! [`InventoryReport::take_project_scan`]).

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::node::InventoryReport;

/// Lockfile names the registry reads (exactly these names, nothing else), besides the
/// `requirements*.txt` pattern. `sweeploom-osv` reads a subset; a test there keeps the two in step.
pub const LOCKFILE_NAMES: &[&str] = &[
    "Cargo.lock",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "bun.lock",
    "poetry.lock",
    "uv.lock",
    "Pipfile.lock",
    "pdm.lock",
    "go.sum",
    "composer.lock",
    "Gemfile.lock",
    "packages.lock.json",
    "gradle.lockfile",
    "pubspec.lock",
    "mix.lock",
    "Package.resolved",
];

/// True for a lockfile the registry tracks: a name from [`LOCKFILE_NAMES`] or `requirements*.txt`.
#[must_use]
pub fn is_lockfile_name(name: &str) -> bool {
    // The extension rejects almost every file name before any list is compared.
    match name.rsplit_once('.').map(|(_, ext)| ext) {
        Some("txt") => name.starts_with("requirements"),
        Some("lock" | "lockfile" | "json" | "yaml" | "sum" | "resolved") => {
            LOCKFILE_NAMES.contains(&name)
        }
        _ => false,
    }
}

/// A lockfile seen in a listing: its signature, never its contents.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockFact {
    /// File name.
    pub name: String,
    /// Size in bytes.
    #[serde(default)]
    pub size: u64,
    /// Modification time, unix seconds (0 when unknown).
    #[serde(default)]
    pub mtime: u64,
}

/// One folder that holds a project marker.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectFacts {
    /// The folder.
    pub path: PathBuf,
    /// Marker names in it (`Cargo.toml`, `.git`, `App.csproj`), sorted.
    #[serde(default)]
    pub markers: Vec<String>,
    /// Lockfiles in it, sorted by name.
    #[serde(default)]
    pub locks: Vec<LockFact>,
}

/// A subtree the walk covered and whether it read all of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WalkedSubtree {
    /// The subtree root.
    pub root: PathBuf,
    /// Every folder below `root` was listed without an error and the walk was not capped
    /// inside it.
    #[serde(default)]
    pub complete: bool,
}

/// The registry's share of a finished walk, taken out of the report so it is not archived.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectScan {
    /// The scan root.
    pub root: PathBuf,
    /// When the walk finished (unix seconds).
    pub at: u64,
    /// Every folder with a marker, path order.
    pub facts: Vec<ProjectFacts>,
    /// More marker folders existed than the report keeps.
    pub truncated: bool,
    /// The root, and when it is incomplete, the complete subtrees inside it.
    pub subtrees: Vec<WalkedSubtree>,
}

impl ProjectScan {
    /// The scan has no facts and covered nothing worth reporting.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.facts.is_empty() && self.subtrees.is_empty()
    }
}

impl InventoryReport {
    /// Move the project facts, the truncation flag and the covered subtrees out of the report.
    /// Call it before the report is archived or kept: the report is left without them.
    #[must_use]
    pub fn take_project_scan(&mut self) -> ProjectScan {
        ProjectScan {
            root: self.root.clone(),
            at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_secs()),
            facts: std::mem::take(&mut self.project_facts),
            truncated: std::mem::take(&mut self.projects_truncated),
            subtrees: std::mem::take(&mut self.walked),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lockfile_names_match_exactly_and_by_requirements_pattern() {
        for name in LOCKFILE_NAMES {
            assert!(is_lockfile_name(name), "{name}");
        }
        for name in [
            "requirements.txt",
            "requirements-dev.txt",
            "requirements_ci.txt",
        ] {
            assert!(is_lockfile_name(name), "{name}");
        }
        for name in [
            "Cargo.toml",
            "cargo.lock.bak",
            "notes.txt",
            "package.json",
            "lock",
            "requirements",
            "my-requirements.txt",
        ] {
            assert!(!is_lockfile_name(name), "{name}");
        }
    }

    #[test]
    fn lockfile_allow_list_never_names_a_secret_file() {
        for name in LOCKFILE_NAMES {
            let lower = name.to_ascii_lowercase();
            for bad in [".pem", ".key", ".p12", ".pfx", ".kdbx", ".env"] {
                assert!(!lower.ends_with(bad), "{name}");
            }
            assert!(!lower.starts_with("id_"), "{name}");
        }
        for name in [
            "id_rsa",
            "id_ed25519",
            "server.pem",
            "tls.key",
            "a.p12",
            "b.pfx",
        ] {
            assert!(!is_lockfile_name(name), "{name}");
        }
    }

    #[test]
    fn facts_types_round_trip_and_tolerate_missing_fields() {
        let facts = ProjectFacts {
            path: PathBuf::from("/r/app"),
            markers: vec![".git".into(), "package.json".into()],
            locks: vec![LockFact {
                name: "package-lock.json".into(),
                size: 12,
                mtime: 34,
            }],
        };
        let text = serde_json::to_string(&facts).unwrap();
        assert_eq!(serde_json::from_str::<ProjectFacts>(&text).unwrap(), facts);
        let bare: ProjectFacts = serde_json::from_str(r#"{"path":"/x"}"#).unwrap();
        assert!(bare.markers.is_empty() && bare.locks.is_empty());
        let lock: LockFact = serde_json::from_str(r#"{"name":"go.sum"}"#).unwrap();
        assert_eq!((lock.size, lock.mtime), (0, 0));
    }
}
