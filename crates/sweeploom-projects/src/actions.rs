//! User actions: pin, forget, ignore, manual re-link, and pruning of old Deleted entries.

use std::fmt;
use std::path::{Path, PathBuf};

use crate::model::{EventKind, Project, ProjectKey, Registry, State};
use crate::observation::Policy;
use crate::paths::{is_under, same_path};

/// Pin or unpin a project. A pinned Deleted entry is never pruned. Returns false when the key
/// is unknown.
pub fn pin(reg: &mut Registry, key: ProjectKey, on: bool) -> bool {
    let Some(at) = reg.index_of(key) else {
        return false;
    };
    reg.projects[at].pinned = on;
    true
}

/// Remove a project from the registry (nothing on disk is touched). References to it as a
/// parent or a suggestion are cleared.
pub fn forget(reg: &mut Registry, key: ProjectKey) -> Option<Project> {
    let at = reg.index_of(key)?;
    let gone = reg.projects.remove(at);
    for p in &mut reg.projects {
        if p.parent == Some(key) {
            p.parent = None;
        }
        p.suggest.retain(|k| *k != key);
    }
    Some(gone)
}

/// Forget a project and ignore its path: nothing at or below it is registered again.
pub fn forget_and_ignore(reg: &mut Registry, key: ProjectKey) -> bool {
    let Some(gone) = forget(reg, key) else {
        return false;
    };
    reg.ignored.retain(|p| !same_path(p, &gone.path));
    reg.ignored.push(gone.path);
    let over = reg.ignored.len().saturating_sub(crate::MAX_IGNORED);
    reg.ignored.drain(..over);
    true
}

/// Stop ignoring `path`. Returns whether it was ignored.
pub fn unignore(reg: &mut Registry, path: &Path) -> bool {
    let before = reg.ignored.len();
    reg.ignored.retain(|p| !same_path(p, path));
    reg.ignored.len() != before
}

/// `path` is at or below an ignored path.
#[must_use]
pub fn is_ignored(reg: &Registry, path: &Path) -> bool {
    reg.ignored.iter().any(|ignored| is_under(path, ignored))
}

/// Why a manual re-link was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelinkError {
    /// One of the keys is unknown.
    NoSuchProject,
    /// Both keys are the same project.
    SameProject,
    /// The entry to re-link is not Missing or Deleted.
    NotMissing,
    /// The target is not Present.
    TargetNotPresent,
}

impl fmt::Display for RelinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoSuchProject => "no such project",
            Self::SameProject => "a project cannot be re-linked to itself",
            Self::NotMissing => "only a Missing or Deleted project can be re-linked",
            Self::TargetNotPresent => "the target project is not present",
        })
    }
}

impl std::error::Error for RelinkError {}

/// The user's "Re-link…": the Missing or Deleted entry `missing` takes over the Present entry
/// `target` (its path and facts); `missing` keeps its key, history and first-seen time, and
/// `target` is removed. To re-link to a folder that is not registered yet, observe it first.
pub fn relink(
    reg: &mut Registry,
    missing: ProjectKey,
    target: ProjectKey,
    now: u64,
) -> Result<(), RelinkError> {
    if missing == target {
        return Err(RelinkError::SameProject);
    }
    let m = reg.get(missing).ok_or(RelinkError::NoSuchProject)?;
    let t = reg.get(target).ok_or(RelinkError::NoSuchProject)?;
    if !matches!(m.state, State::Missing(_) | State::Deleted) {
        return Err(RelinkError::NotMissing);
    }
    if t.state != State::Present {
        return Err(RelinkError::TargetNotPresent);
    }
    for p in &mut reg.projects {
        if p.parent == Some(target) {
            p.parent = Some(missing);
        }
    }
    let t = forget(reg, target).ok_or(RelinkError::NoSuchProject)?;
    let at = reg.index_of(missing).ok_or(RelinkError::NoSuchProject)?;
    let p = &mut reg.projects[at];
    let from: PathBuf = std::mem::replace(&mut p.path, t.path);
    p.push_past(from.clone(), now);
    p.name = t.name;
    p.kinds = t.kinds;
    p.members = t.members;
    p.members_truncated = t.members_truncated;
    p.parent = t.parent.filter(|k| *k != missing);
    p.locks = t.locks;
    p.identity = t.identity;
    p.volume = t.volume;
    p.first_seen = p.first_seen.min(t.first_seen);
    p.last_seen = p.last_seen.max(t.last_seen);
    crate::merge::set_state(p, State::Present, now);
    p.push_event(now, EventKind::Relinked { from });
    Ok(())
}

/// Remove Deleted entries older than the retention period, unless pinned. Returns their keys.
pub fn prune(reg: &mut Registry, now: u64, policy: &Policy) -> Vec<ProjectKey> {
    let keep_for = policy.deleted_retention_days * crate::DAY;
    let old: Vec<ProjectKey> = reg
        .projects
        .iter()
        .filter(|p| {
            p.state == State::Deleted && !p.pinned && now.saturating_sub(p.state_since) >= keep_for
        })
        .map(|p| p.key)
        .collect();
    for key in &old {
        forget(reg, *key);
    }
    old
}
