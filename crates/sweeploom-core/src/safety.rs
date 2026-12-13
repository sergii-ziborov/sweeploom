//! Safety is independent of recommendation. Blockers always win.

/// How safe a destructive action is, given current evidence.
#[derive(Clone, Copy, Debug, Hash, Eq, PartialEq, Ord, PartialOrd)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum SafetyLevel {
    /// Regenerable generated/cache data with no blockers.
    Safe,
    /// Likely regenerable, but with residual uncertainty.
    LowRisk,
    /// User data or ambiguous content. Never auto-selected.
    Review,
    /// High chance of losing work.
    Dangerous,
    /// Must not be selected without removing the blocker.
    Blocked,
}

/// Why a candidate cannot be auto-acted on.
#[derive(Clone, Copy, Debug, Hash, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Blocker {
    /// A live process has cwd or a command path inside the candidate.
    ActiveProcess,
    /// Filesystem write inside the safety window.
    RecentWrite,
    /// Git reports dirty tracked files.
    DirtyTrackedFiles,
    /// Untracked user files are present.
    UntrackedFiles,
    /// Git state could not be determined.
    UnknownGitState,
    /// Candidate path escaped through a symlink.
    SymlinkEscape,
    /// Windows reparse point escape.
    ReparsePointEscape,
    /// Permission boundary would be crossed.
    PermissionBoundary,
    /// Candidate sits on another filesystem than the scan root.
    MountedFilesystemBoundary,
    /// Path, identity, or size changed after the plan was built.
    CandidateChangedAfterPlan,
    /// Explicitly protected path.
    ProtectedPath,
    /// User pinned the candidate or project.
    UserPinned,
    /// Shared build directory currently in use.
    SharedBuildDirectoryInUse,
    /// Kernel, desktop shell, security software, or unknown elevated OS process.
    SystemCriticalProcess,
    /// Required process or identity evidence is missing.
    UnknownEvidence,
    /// Path is not an authorized generated artifact.
    OutOfArtifactScope,
    /// Git tracks files inside the generated folder, so it is not pure build output.
    TrackedInOutput,
}

impl Blocker {
    /// One human phrase for "why can't I clean this". Reads after `Blocked:`.
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::ActiveProcess => "a running process is using it",
            Self::RecentWrite => {
                "files were written in the last 15 minutes, a build may be running"
            }
            Self::DirtyTrackedFiles => "uncommitted changes in project",
            Self::UntrackedFiles => "untracked files in project",
            Self::UnknownGitState => "Git state could not be read",
            Self::SymlinkEscape => "a symlink leaves the folder",
            Self::ReparsePointEscape => "a junction or reparse point leaves the folder",
            Self::PermissionBoundary => "a permission boundary would be crossed",
            Self::MountedFilesystemBoundary => "it sits on another volume",
            Self::CandidateChangedAfterPlan => "it changed after the plan was made",
            Self::ProtectedPath => "protected path",
            Self::UserPinned => "you pinned it",
            Self::SharedBuildDirectoryInUse => "a shared build directory is in use",
            Self::SystemCriticalProcess => "a system process is using it",
            Self::UnknownEvidence => "there is not enough evidence to be sure",
            Self::OutOfArtifactScope => "it is not an authorized generated folder",
            Self::TrackedInOutput => "Git tracks files inside it",
        }
    }

    /// Short UI label. Avoids Debug truncation.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ActiveProcess => "active process",
            Self::RecentWrite => "recent write",
            Self::DirtyTrackedFiles => "uncommitted git",
            Self::UntrackedFiles => "untracked files",
            Self::UnknownGitState => "git unknown",
            Self::SymlinkEscape => "symlink escape",
            Self::ReparsePointEscape => "reparse point",
            Self::PermissionBoundary => "permission boundary",
            Self::MountedFilesystemBoundary => "other volume",
            Self::CandidateChangedAfterPlan => "changed after plan",
            Self::ProtectedPath => "protected path",
            Self::UserPinned => "pinned",
            Self::SharedBuildDirectoryInUse => "shared build in use",
            Self::SystemCriticalProcess => "system process",
            Self::UnknownEvidence => "unknown evidence",
            Self::OutOfArtifactScope => "outside artifact scope",
            Self::TrackedInOutput => "tracked files inside",
        }
    }
}

/// Non-blocking caution attached to a candidate or session.
#[derive(Clone, Debug, Hash, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Warning {
    /// High rebuild cost if deleted.
    HighRebuildCost,
    /// Estimated reclaim may be smaller than RSS/logical size.
    SharedMemoryOrHardlinks,
    /// Network was recently active.
    RecentNetworkActivity,
    /// Project has uncommitted changes; termination is still allowed.
    DirtyGitWorktree,
    /// Project has this many uncommitted changes. The generated folder is
    /// git-ignored and holds no tracked file, so cleaning it cannot lose them.
    UncommittedChanges(u64),
    /// Git state could not be read, but the generated folder is git-ignored.
    GitStateUnknown,
    /// Exact byte accounting is unavailable on this platform/capability.
    NetworkRateUnavailable,
}

impl Warning {
    /// Short phrase for a chip or toolbar, such as `uncommitted changes in project`.
    #[must_use]
    pub const fn reason(&self) -> &'static str {
        match self {
            Self::HighRebuildCost => "slow to rebuild",
            Self::SharedMemoryOrHardlinks => "shared or hard-linked data",
            Self::RecentNetworkActivity => "recent network activity",
            Self::DirtyGitWorktree | Self::UncommittedChanges(_) => {
                "uncommitted changes in project"
            }
            Self::GitStateUnknown => "Git state unreadable, folder is git-ignored",
            Self::NetworkRateUnavailable => "network rate unavailable",
        }
    }

    /// Sentence for a confirmation dialog, naming `project`.
    #[must_use]
    pub fn note(&self, project: &str) -> String {
        const SAFE: &str = "Build output is regenerable; your source files are not touched.";
        match self {
            Self::UncommittedChanges(1) => format!("{project} has 1 uncommitted change. {SAFE}"),
            Self::UncommittedChanges(count) => {
                format!("{project} has {count} uncommitted changes. {SAFE}")
            }
            Self::DirtyGitWorktree => format!("{project} has uncommitted changes. {SAFE}"),
            Self::GitStateUnknown => {
                format!(
                    "{project}: Git state could not be read, but this folder is git-ignored. {SAFE}"
                )
            }
            other => format!("{project}: {}.", other.reason()),
        }
    }
}

/// Combined safety verdict.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SafetyAssessment {
    /// Final level after applying blockers.
    pub level: SafetyLevel,
    /// Hard blockers. Non-empty implies [`SafetyLevel::Blocked`].
    pub blockers: Vec<Blocker>,
    /// Soft warnings.
    pub warnings: Vec<Warning>,
    /// How confident the assessment is.
    pub confidence: crate::evidence::Confidence,
}

impl SafetyLevel {
    /// Short UI label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Safe => "Safe",
            Self::LowRisk => "Low risk",
            Self::Review => "Review",
            Self::Dangerous => "Dangerous",
            Self::Blocked => "Blocked",
        }
    }
}

impl SafetyAssessment {
    /// Construct a blocked assessment.
    #[must_use]
    pub fn blocked(blocker: Blocker) -> Self {
        Self {
            level: SafetyLevel::Blocked,
            blockers: vec![blocker],
            warnings: Vec::new(),
            confidence: crate::evidence::Confidence::Exact,
        }
    }

    /// Construct a safe assessment with no blockers.
    #[must_use]
    pub fn safe() -> Self {
        Self {
            level: SafetyLevel::Safe,
            blockers: Vec::new(),
            warnings: Vec::new(),
            confidence: crate::evidence::Confidence::Exact,
        }
    }

    /// User data / ambiguous content. Never auto-selected.
    #[must_use]
    pub fn review() -> Self {
        Self {
            level: SafetyLevel::Review,
            blockers: Vec::new(),
            warnings: Vec::new(),
            confidence: crate::evidence::Confidence::Strong,
        }
    }

    /// True when the candidate may not be auto-selected.
    #[must_use]
    pub fn is_blocked(&self) -> bool {
        self.level == SafetyLevel::Blocked || !self.blockers.is_empty()
    }

    /// Recompute level from blockers. Recommendation must call this, never invent a bypass.
    #[must_use]
    pub fn with_normalized_level(mut self) -> Self {
        if !self.blockers.is_empty() {
            self.level = SafetyLevel::Blocked;
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blockers_force_blocked_level() {
        let assessment = SafetyAssessment {
            level: SafetyLevel::Safe,
            blockers: vec![Blocker::ActiveProcess],
            warnings: Vec::new(),
            confidence: crate::evidence::Confidence::Strong,
        }
        .with_normalized_level();
        assert_eq!(assessment.level, SafetyLevel::Blocked);
        assert!(assessment.is_blocked());
    }

    #[test]
    fn an_uncommitted_changes_warning_names_the_project_and_the_count() {
        assert_eq!(
            Warning::UncommittedChanges(69).note("weavatrix-rust"),
            "weavatrix-rust has 69 uncommitted changes. Build output is regenerable; your source files are not touched."
        );
        assert!(
            Warning::UncommittedChanges(1)
                .note("demo")
                .starts_with("demo has 1 uncommitted change. ")
        );
        assert_eq!(
            Warning::UncommittedChanges(3).reason(),
            "uncommitted changes in project"
        );
        assert!(
            Warning::GitStateUnknown
                .note("demo")
                .contains("git-ignored")
        );
    }

    #[test]
    fn every_blocker_has_words() {
        assert_eq!(Blocker::TrackedInOutput.label(), "tracked files inside");
        assert_eq!(
            Blocker::DirtyTrackedFiles.reason(),
            "uncommitted changes in project"
        );
        assert!(Blocker::RecentWrite.reason().contains("build"));
    }
}
