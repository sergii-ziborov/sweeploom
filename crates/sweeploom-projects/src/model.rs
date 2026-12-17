//! The persisted registry model.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::identity::Identity;
use crate::kind::Kind;
use crate::observation::{Covered, VolumeHint};
use crate::paths::same_path;

/// File format version. A file with another version is set aside as `.bad`.
pub const VERSION: u32 = 1;

/// A project's key: assigned once, survives moves and re-links.
pub type ProjectKey = u64;

/// Every project this PC has seen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Registry {
    /// File format version ([`VERSION`]).
    #[serde(default)]
    pub version: u32,
    /// The projects, in insertion order.
    #[serde(default)]
    pub projects: Vec<Project>,
    /// The latest coverage per walked root (informational; capped).
    #[serde(default)]
    pub coverage: Vec<Covered>,
    /// Paths the user chose to ignore; nothing at or below them is registered.
    #[serde(default)]
    pub ignored: Vec<PathBuf>,
    /// The next key to hand out.
    #[serde(default = "first_key")]
    pub next_key: ProjectKey,
}

/// Why a project is Missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MissingWhy {
    /// The folder is gone while its volume is mounted.
    Gone,
    /// The folder exists but holds no project marker any more.
    NotAProject,
}

/// Why a project cannot be checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Why {
    /// Its volume is not mounted, or another volume sits at its mount root.
    DriveAbsent,
    /// The path could not be read (access denied or an I/O error).
    NoAccess,
}

/// Where a project stands. "Moved" is an event and a badge on a Present project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    /// On disk at `path`.
    Present,
    /// Not on disk at `path` while its volume is mounted.
    Missing(MissingWhy),
    /// Gone for good (a complete scan or `missing_days` confirmed it); pruned after retention.
    Deleted,
    /// Cannot be checked now; never turns into Missing or Deleted by itself.
    Unreachable(Why),
}

/// What happened to a project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum EventKind {
    /// First registered.
    Found,
    /// Re-linked automatically from `from` (unique identity match).
    Moved {
        /// The old path.
        from: PathBuf,
    },
    /// Re-linked by the user from `from`.
    Relinked {
        /// The old path.
        from: PathBuf,
    },
    /// Its volume came back under another mount root (drive letter change).
    Relabeled {
        /// The old path.
        from: PathBuf,
        /// The new path.
        to: PathBuf,
    },
    /// Went Missing.
    Missing,
    /// Became Deleted.
    Deleted,
    /// Present again after Missing, Deleted or Unreachable.
    Back,
    /// Became Unreachable.
    Unreachable,
    /// A new advisory was seen for this project (written by later packages).
    NewAdvisory {
        /// The advisory id.
        id: String,
    },
    /// An event written by a newer version.
    #[serde(other)]
    Other,
}

/// One event with its time (unix seconds).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// Unix seconds.
    pub at: u64,
    /// What happened.
    #[serde(flatten)]
    pub kind: EventKind,
}

/// A path the project used to live at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PastPath {
    /// The old path.
    pub path: PathBuf,
    /// When it stopped being the project's path (unix seconds).
    pub until: u64,
}

/// A nested marker directory that belongs to a project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    /// Path relative to the project root.
    pub rel: PathBuf,
    /// Its kinds.
    #[serde(default)]
    pub kinds: Vec<Kind>,
}

/// A lockfile signature: never its contents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockRef {
    /// Path relative to the project root, e.g. `frontend/package-lock.json`.
    pub rel: PathBuf,
    /// Size in bytes.
    #[serde(default)]
    pub size: u64,
    /// Modification time (unix seconds).
    #[serde(default)]
    pub mtime: u64,
}

/// One registered project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    /// Stable key.
    pub key: ProjectKey,
    /// Canonical path (no `\\?\` prefix).
    pub path: PathBuf,
    /// Display name (manifest name, else folder name).
    #[serde(default)]
    pub name: String,
    /// Kinds of the root and its members.
    #[serde(default)]
    pub kinds: Vec<Kind>,
    /// Nested marker directories (capped at [`crate::MAX_MEMBERS`]).
    #[serde(default)]
    pub members: Vec<Member>,
    /// More members existed than were kept.
    #[serde(default)]
    pub members_truncated: bool,
    /// The enclosing repository, for a nested repo (submodule, vendored repo).
    #[serde(default)]
    pub parent: Option<ProjectKey>,
    /// Lockfile signatures of the root and its members.
    #[serde(default)]
    pub locks: Vec<LockRef>,
    /// Identity used to recognise the project after a move.
    #[serde(default)]
    pub identity: Identity,
    /// The volume the project was registered on.
    #[serde(default)]
    pub volume: Option<VolumeHint>,
    /// Current state.
    pub state: State,
    /// When `state` last changed (unix seconds).
    #[serde(default)]
    pub state_since: u64,
    /// When it went Missing; kept while Deleted, cleared when Present or Unreachable.
    #[serde(default)]
    pub missing_since: Option<u64>,
    /// First registered (unix seconds).
    #[serde(default)]
    pub first_seen: u64,
    /// Last confirmed on disk (unix seconds).
    #[serde(default)]
    pub last_seen: u64,
    /// Older paths, newest last (capped at [`crate::MAX_PAST_PATHS`]).
    #[serde(default)]
    pub past_paths: Vec<PastPath>,
    /// Events, newest last (capped at [`crate::MAX_EVENTS`]).
    #[serde(default)]
    pub events: Vec<Event>,
    /// Pinned: a Deleted entry is never pruned.
    #[serde(default)]
    pub pinned: bool,
    /// For a Missing entry: Present projects that may be it (ambiguous or weak matches).
    #[serde(default)]
    pub suggest: Vec<ProjectKey>,
}

impl Project {
    pub(crate) fn push_event(&mut self, at: u64, kind: EventKind) {
        self.events.push(Event { at, kind });
        let over = self.events.len().saturating_sub(crate::MAX_EVENTS);
        self.events.drain(..over);
    }

    pub(crate) fn push_past(&mut self, path: PathBuf, until: u64) {
        self.past_paths.push(PastPath { path, until });
        let over = self.past_paths.len().saturating_sub(crate::MAX_PAST_PATHS);
        self.past_paths.drain(..over);
    }

    /// The path it moved from, while the "Moved" badge lasts (`badge_days` after the move).
    #[must_use]
    pub fn moved_from(&self, now: u64, badge_days: u64) -> Option<&Path> {
        if self.state != State::Present {
            return None;
        }
        self.events.iter().rev().find_map(|e| match &e.kind {
            EventKind::Moved { from } | EventKind::Relinked { from }
                if now.saturating_sub(e.at) < badge_days * crate::DAY =>
            {
                Some(from.as_path())
            }
            _ => None,
        })
    }
}

impl Registry {
    /// The project with `key`.
    #[must_use]
    pub fn get(&self, key: ProjectKey) -> Option<&Project> {
        self.projects.iter().find(|p| p.key == key)
    }

    /// The project registered at `path`.
    #[must_use]
    pub fn by_path(&self, path: &Path) -> Option<&Project> {
        self.projects.iter().find(|p| same_path(&p.path, path))
    }

    pub(crate) fn index_of(&self, key: ProjectKey) -> Option<usize> {
        self.projects.iter().position(|p| p.key == key)
    }

    pub(crate) fn alloc_key(&mut self) -> ProjectKey {
        let used = self.projects.iter().map(|p| p.key).max().unwrap_or(0);
        let key = self.next_key.max(used + 1).max(1);
        self.next_key = key + 1;
        key
    }
}

fn first_key() -> ProjectKey {
    1
}

impl Default for Registry {
    fn default() -> Self {
        Self {
            version: VERSION,
            projects: Vec::new(),
            coverage: Vec::new(),
            ignored: Vec::new(),
            next_key: first_key(),
        }
    }
}
