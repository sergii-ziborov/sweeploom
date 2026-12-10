//! Disk cleanup candidate contract.

use std::path::PathBuf;

use crate::activity::ActivityEvidence;
use crate::evidence::Evidence;
use crate::ids::{CandidateId, ProjectId, ToolId};
use crate::plan::DeletionStrategy;
use crate::policy::UserPolicy;
use crate::rebuild::RebuildAssessment;
use crate::safety::SafetyAssessment;

/// What kind of reclaimable object this is.
#[derive(Clone, Copy, Debug, Hash, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum CandidateKind {
    /// `target`, `build`, DerivedData, and similar.
    BuildArtifact,
    /// `node_modules`, `.venv`, and similar.
    DependencyTree,
    /// Package-manager caches.
    PackageCache,
    /// Tool caches such as Cargo home.
    ToolCache,
    /// IDE caches.
    IdeCache,
    /// AI/agent session store.
    AiSession,
    /// AI/agent cache.
    AiCache,
    /// Agent worktree.
    AgentWorktree,
    /// Temporary file.
    TempFile,
    /// Temporary directory.
    TempDirectory,
    /// Crash dump.
    CrashDump,
    /// Log file or directory.
    Log,
    /// Browser cache.
    BrowserCache,
    /// Old installer in Downloads.
    OldInstaller,
    /// Old archive.
    OldArchive,
    /// Large file inspection.
    LargeFile,
    /// Empty directory.
    EmptyDirectory,
    /// Duplicate file group member.
    DuplicateFile,
    /// Container resource.
    ContainerResource,
    /// Simulator data.
    SimulatorData,
    /// ML model cache.
    MlModelCache,
}

/// Who owns a candidate.
#[derive(Clone, Debug, Hash, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum CandidateOwner {
    /// A discovered project.
    Project(ProjectId),
    /// A tool such as Cargo or npm.
    Tool(ToolId),
    /// A named application.
    Application(String),
    /// Operating system.
    System,
    /// User-owned location such as Downloads.
    User,
}

/// One reclaimable item with evidence.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Candidate {
    /// Snapshot-local identifier.
    pub id: CandidateId,
    /// Kind.
    pub kind: CandidateKind,
    /// Owner.
    pub owner: CandidateOwner,
    /// Canonical path. Never follow a symlink blindly to produce this.
    pub path: PathBuf,
    /// Sum of `metadata.len()` values.
    pub logical_bytes: u64,
    /// Allocated size when the platform can report it.
    pub allocated_bytes: Option<u64>,
    /// Number of files under the path.
    pub file_count: u64,
    /// Activity evidence.
    pub activity: ActivityEvidence,
    /// Safety assessment. Independent of recommendation.
    pub safety: SafetyAssessment,
    /// Rebuild cost.
    pub rebuild: RebuildAssessment,
    /// How deletion should proceed if approved.
    pub deletion: DeletionStrategy,
    /// Inspectable reasons.
    pub evidence: Vec<Evidence>,
    /// User policy.
    pub user_policy: UserPolicy,
}

/// Evidence key under which an analyzer stores the specific blocker detail,
/// such as `cargo.exe is using it`.
pub const BLOCKER_DETAIL_KEY: &str = "blocker-detail";

impl Candidate {
    /// Every reason this candidate cannot be cleaned, in words. Empty when it is not blocked.
    ///
    /// The first blocker uses the analyzer's own detail (for example the process
    /// name) when it recorded one.
    #[must_use]
    pub fn blocker_reasons(&self) -> Vec<String> {
        if !self.safety.is_blocked() {
            return Vec::new();
        }
        let detail = self
            .evidence
            .iter()
            .find(|item| item.key == BLOCKER_DETAIL_KEY)
            .map(|item| item.detail.clone());
        let mut reasons: Vec<String> = self
            .safety
            .blockers
            .iter()
            .map(|blocker| blocker.reason().to_owned())
            .collect();
        match (detail, reasons.first_mut()) {
            (Some(text), Some(first)) => *first = text,
            (Some(text), None) => reasons.push(text),
            (None, None) => reasons.push("blocked by safety rules".to_owned()),
            (None, Some(_)) => {}
        }
        reasons
    }

    /// The first reason this candidate cannot be cleaned. `None` when it is not blocked.
    #[must_use]
    pub fn block_reason(&self) -> Option<String> {
        self.blocker_reasons().into_iter().next()
    }

    /// Short phrases for the non-blocking cautions on this candidate.
    #[must_use]
    pub fn warning_reasons(&self) -> Vec<String> {
        let mut seen: Vec<String> = Vec::new();
        for warning in &self.safety.warnings {
            let text = warning.reason().to_owned();
            if !seen.contains(&text) {
                seen.push(text);
            }
        }
        seen
    }

    /// Best estimate of bytes the user might actually get back.
    #[must_use]
    pub fn estimated_reclaimable_bytes(&self) -> u64 {
        self.allocated_bytes.unwrap_or(self.logical_bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::safety::{Blocker, Warning};

    fn candidate(safety: SafetyAssessment, evidence: Vec<Evidence>) -> Candidate {
        Candidate {
            id: CandidateId(1),
            kind: CandidateKind::BuildArtifact,
            owner: CandidateOwner::User,
            path: PathBuf::from("/p/target"),
            logical_bytes: 1,
            allocated_bytes: None,
            file_count: 1,
            activity: ActivityEvidence::default(),
            safety,
            rebuild: RebuildAssessment::default(),
            deletion: DeletionStrategy::PermanentGenerated,
            evidence,
            user_policy: UserPolicy::Default,
        }
    }

    #[test]
    fn a_blocked_candidate_prefers_the_analyzers_own_words() {
        let blocked = SafetyAssessment::blocked(Blocker::ActiveProcess);
        let plain = candidate(blocked.clone(), Vec::new());
        assert_eq!(
            plain.block_reason().as_deref(),
            Some("a running process is using it")
        );
        let named = candidate(
            blocked,
            vec![Evidence::exact(BLOCKER_DETAIL_KEY, "cargo.exe is using it")],
        );
        assert_eq!(named.blocker_reasons(), ["cargo.exe is using it"]);
    }

    #[test]
    fn a_clean_candidate_has_no_block_reason_but_lists_its_warnings_once() {
        let mut safety = SafetyAssessment::safe();
        safety.warnings.push(Warning::UncommittedChanges(5));
        safety.warnings.push(Warning::DirtyGitWorktree);
        let item = candidate(safety, Vec::new());
        assert_eq!(item.block_reason(), None);
        assert_eq!(item.warning_reasons(), ["uncommitted changes in project"]);
    }
}
