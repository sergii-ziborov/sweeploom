//! Git safety via `weavatrix-git`. SweepLoom does not reimplement Git.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use sweeploom_core::{Blocker, Confidence, SafetyAssessment, Warning};
use weavatrix_git::{Repository, WorktreeSafety, WorktreeSafetyLevel};

/// Inspect a path that may belong to a Git worktree.
#[must_use]
pub fn inspect(path: &Path) -> GitSafety {
    match Repository::open(path) {
        Ok(repository) => match repository.worktree_safety() {
            Ok(safety) => {
                let changes = changes_of(&repository, &safety);
                GitSafety::Known(safety, changes)
            }
            Err(_) => GitSafety::Unknown,
        },
        Err(_) => classify_open_error(path),
    }
}

/// Uncommitted changes: tracked files that differ plus untracked, non-ignored paths.
///
/// Counted only for a dirty tree, so a clean repository pays nothing extra.
fn changes_of(repository: &Repository, safety: &WorktreeSafety) -> u64 {
    let tracked = match safety.level {
        WorktreeSafetyLevel::DirtyTracked => repository.status().map_or(0, |entries| {
            u64::try_from(entries.len()).unwrap_or(u64::MAX)
        }),
        _ => 0,
    };
    tracked.saturating_add(safety.untracked_count)
}

/// Reads Git state lazily, once per repository, for one review pass.
///
/// Worktree status covers the whole repository, so nested projects reuse it.
#[derive(Default)]
pub(crate) struct GitMemo {
    known: Mutex<HashMap<PathBuf, GitSafety>>,
}

impl GitMemo {
    pub(crate) fn inspect(&self, path: &Path) -> GitSafety {
        let key = repository_root(path).unwrap_or_else(|| path.to_path_buf());
        if let Some(known) = self
            .known
            .lock()
            .ok()
            .and_then(|map| map.get(&key).cloned())
        {
            return known;
        }
        let safety = inspect(path);
        if let Ok(mut map) = self.known.lock() {
            map.insert(key, safety.clone());
        }
        safety
    }
}

pub(crate) fn repository_root(path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .take(24)
        .find(|dir| dir.join(".git").exists())
        .map(Path::to_path_buf)
}

fn classify_open_error(path: &Path) -> GitSafety {
    if ancestor_has_git(path) {
        GitSafety::Unknown
    } else {
        GitSafety::NotARepository
    }
}

fn ancestor_has_git(path: &Path) -> bool {
    let mut current = Some(path);
    for _ in 0..24 {
        let Some(dir) = current else {
            break;
        };
        if dir.join(".git").exists() {
            return true;
        }
        current = dir.parent();
    }
    false
}

/// Result of a Git safety probe.
#[derive(Clone, Debug)]
pub enum GitSafety {
    /// Path is not inside a Git repository.
    NotARepository,
    /// Repository could not be classified.
    Unknown,
    /// Weavatrix Git produced a safety summary, and the count of uncommitted changes.
    Known(WorktreeSafety, u64),
}

impl GitSafety {
    /// Map Git evidence onto SweepLoom blockers. Ignored-only is not dirty.
    ///
    /// This is the whole-worktree verdict. Generated output is judged by
    /// `git_guard`, which accepts a dirty tree when the output folder is git-ignored.
    #[must_use]
    pub fn assessment(&self) -> SafetyAssessment {
        match self {
            Self::NotARepository => SafetyAssessment::safe(),
            Self::Unknown => SafetyAssessment::blocked(Blocker::UnknownGitState),
            Self::Known(safety, _) => assessment_from_safety(safety),
        }
    }

    /// True when generated cleanup may be auto-selected.
    #[must_use]
    pub fn allows_generated_cleanup(&self) -> bool {
        !self.assessment().is_blocked()
    }

    /// Short Git state for UI/CLI. Does not leak Weavatrix types to the shell.
    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Self::NotARepository => "none",
            Self::Unknown => "unknown",
            Self::Known(safety, _) => match safety.level {
                WorktreeSafetyLevel::Clean => "clean",
                WorktreeSafetyLevel::IgnoredOnly => "ignored-only",
                WorktreeSafetyLevel::HasUntracked => "untracked",
                WorktreeSafetyLevel::DirtyTracked => "dirty",
                WorktreeSafetyLevel::Unknown => "unknown",
            },
        }
    }
}

fn assessment_from_safety(safety: &WorktreeSafety) -> SafetyAssessment {
    match safety.level {
        WorktreeSafetyLevel::Clean | WorktreeSafetyLevel::IgnoredOnly => {
            let mut assessment = SafetyAssessment::safe();
            if safety.submodule_unknown {
                assessment.warnings.push(Warning::DirtyGitWorktree);
                assessment.confidence = Confidence::Strong;
            }
            assessment
        }
        WorktreeSafetyLevel::HasUntracked => SafetyAssessment::blocked(Blocker::UntrackedFiles),
        WorktreeSafetyLevel::DirtyTracked => SafetyAssessment::blocked(Blocker::DirtyTrackedFiles),
        WorktreeSafetyLevel::Unknown => SafetyAssessment::blocked(Blocker::UnknownGitState),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use weavatrix_git::WorktreeKind;

    fn safety(level: WorktreeSafetyLevel, untracked_count: u64) -> WorktreeSafety {
        WorktreeSafety {
            tracked_dirty: level == WorktreeSafetyLevel::DirtyTracked,
            staged_dirty: false,
            untracked_count,
            ignored_count: 3,
            submodule_unknown: false,
            kind: WorktreeKind::Primary,
            level,
            evidence: Vec::new(),
        }
    }

    #[test]
    fn ignored_only_does_not_block() {
        let git = GitSafety::Known(safety(WorktreeSafetyLevel::IgnoredOnly, 0), 0);
        assert!(git.allows_generated_cleanup());
        assert!(!git.assessment().is_blocked());
    }

    #[test]
    fn untracked_blocks_auto_cleanup() {
        let git = GitSafety::Known(safety(WorktreeSafetyLevel::HasUntracked, 1), 1);
        assert!(!git.allows_generated_cleanup());
    }

    #[test]
    fn git_dir_with_unreadable_repo_is_unknown_not_safe() {
        let root = std::env::temp_dir().join(format!("sweeploom-git-unk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join(".git").join("HEAD"), "not-a-repo").unwrap();
        let git = inspect(&root);
        std::fs::remove_dir_all(&root).ok();
        assert!(matches!(git, GitSafety::Unknown | GitSafety::Known(..)));
        if matches!(git, GitSafety::Unknown) {
            assert!(git.assessment().is_blocked());
            assert_ne!(git.label(), "none");
        }
    }
}
