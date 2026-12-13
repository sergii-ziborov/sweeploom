//! Artifact size and Cargo unit labels for the Projects table.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use sweeploom_core::Candidate;

use crate::format::format_bytes;

#[derive(Clone, Default)]
pub(crate) struct Bit {
    pub path: PathBuf,
    pub bytes: u64,
    pub title: String,
    /// Why this folder cannot be cleaned, or what to know before cleaning it.
    pub chip: Option<Chip>,
    /// Newest write seen under the folder.
    pub last_used: Option<SystemTime>,
}

/// A muted reason beside a generated folder: `Blocked: ...` or `Warning: ...`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Chip {
    pub blocked: bool,
    pub text: String,
}

impl Chip {
    /// The first blocker, else the first caution. `None` for a plain, cleanable folder.
    pub(crate) fn of(candidate: &Candidate) -> Option<Self> {
        if let Some(text) = candidate.block_reason() {
            return Some(Self {
                blocked: true,
                text,
            });
        }
        candidate
            .warning_reasons()
            .into_iter()
            .next()
            .map(|text| Self {
                blocked: false,
                text,
            })
    }

    pub(crate) fn label(&self) -> String {
        let kind = if self.blocked { "Blocked" } else { "Warning" };
        format!("{kind}: {}", self.text)
    }
}

/// `used 1 d ago` from the newest write under the folder, or `None` when unknown.
pub(crate) fn used_text(last_used: Option<SystemTime>, now: SystemTime) -> Option<String> {
    let millis = |time: SystemTime| {
        time.duration_since(UNIX_EPOCH)
            .map(|span| u64::try_from(span.as_millis()).unwrap_or(u64::MAX))
            .ok()
    };
    let (now_ms, at_ms) = (millis(now)?, millis(last_used?)?);
    Some(format!("used {}", crate::format::ago(now_ms, at_ms)))
}

pub(super) struct Acc {
    pub path: PathBuf,
    pub bits: Vec<Bit>,
}

impl Acc {
    pub fn new(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
            bits: Vec::new(),
        }
    }
}

/// Outermost discovered project that contains `path`.
///
/// A directory that only holds repositories (`~/dev`, `GolandProjects`, the
/// home folder) is not a group and is not offered as something to delete.
pub(super) fn cluster_parent(path: &Path, projects: &HashSet<PathBuf>) -> PathBuf {
    projects
        .iter()
        .filter(|project| path.starts_with(project))
        .min_by_key(|project| project.components().count())
        .cloned()
        .unwrap_or_else(|| path.to_path_buf())
}

pub(super) fn cluster_title(parent: &Path) -> String {
    parent
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("root")
        .to_owned()
}

/// `cargo` is the cached Cargo unit label from [`crate::project_sizes::ProjectFacts`].
pub(super) fn artifact_label(cargo: Option<String>, bits: &[Bit]) -> String {
    let offers = offer_summary(bits);
    match (cargo, bits.is_empty()) {
        (Some(units), true) => units,
        (Some(units), false) => format!("{units} · {offers}"),
        (None, _) => offers,
    }
}

fn offer_summary(bits: &[Bit]) -> String {
    match bits {
        [] => "No generated output yet".to_owned(),
        [bit] => format!("{} · {}", bit.title, format_bytes(bit.bytes)),
        rest => {
            let names = rest
                .iter()
                .take(3)
                .map(|bit| bit.title.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            let extra = rest.len().saturating_sub(3);
            if extra == 0 {
                names
            } else {
                format!("{names}, +{extra}")
            }
        }
    }
}

/// Top-level generated folders. A parent `target` already covers `target/debug`.
pub(super) fn top_bits(bits: &[Bit]) -> Vec<Bit> {
    let mut items: Vec<&Bit> = bits.iter().collect();
    items.sort_by_key(|bit| bit.path.as_os_str().len());
    let mut kept: Vec<&Bit> = Vec::new();
    for bit in items {
        if kept
            .iter()
            .any(|parent| bit.path.starts_with(&parent.path) && bit.path != parent.path)
        {
            continue;
        }
        kept.push(bit);
    }
    kept.sort_by(|left, right| {
        right
            .bytes
            .cmp(&left.bytes)
            .then(left.path.cmp(&right.path))
    });
    kept.into_iter().cloned().collect()
}

/// Parent `target` already includes `target/debug`; do not sum both.
pub(super) fn reclaimable_bytes(bits: &[Bit]) -> u64 {
    let mut items: Vec<(&Path, u64)> = bits
        .iter()
        .map(|bit| (bit.path.as_path(), bit.bytes))
        .collect();
    items.sort_by_key(|(path, _)| path.as_os_str().len());
    let mut kept: Vec<(&Path, u64)> = Vec::new();
    for (path, bytes) in items {
        if kept.iter().any(|(parent, _)| path.starts_with(parent)) {
            continue;
        }
        kept.push((path, bytes));
    }
    kept.iter().map(|(_, bytes)| *bytes).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_target_offers_count_once() {
        let bits = [
            Bit {
                path: PathBuf::from("proj/target"),
                bytes: 10_000,
                title: "full".into(),
                ..Default::default()
            },
            Bit {
                path: PathBuf::from("proj/target/debug"),
                bytes: 8_000,
                title: "debug".into(),
                ..Default::default()
            },
        ];
        assert_eq!(reclaimable_bytes(&bits), 10_000);
        let top = top_bits(&bits);
        assert_eq!(top.len(), 1);
        assert_eq!(top[0].path, PathBuf::from("proj/target"));
    }

    #[test]
    fn nested_project_clusters_under_its_repo_not_the_container() {
        let github = PathBuf::from("Documents/GitHub");
        let frontend = github.join("frontend");
        let e2e = frontend.join("test-e2e");
        let projects = HashSet::from([frontend.clone(), e2e.clone()]);
        assert_eq!(cluster_parent(&frontend, &projects), frontend);
        assert_eq!(cluster_parent(&e2e, &projects), frontend);
        assert_ne!(cluster_parent(&e2e, &projects), github);
        assert_eq!(cluster_title(&frontend), "frontend");
    }

    #[test]
    fn nested_apps_and_workers_share_the_outer_project_group() {
        let repo = PathBuf::from("dev/profi");
        let app = repo.join("apps/web");
        let worker = repo.join("workers/triage");
        let projects = HashSet::from([repo.clone(), app.clone(), worker.clone()]);
        assert_eq!(cluster_parent(&repo, &projects), repo);
        assert_eq!(cluster_parent(&app, &projects), repo);
        assert_eq!(cluster_parent(&worker, &projects), repo);
    }

    #[test]
    fn sibling_repos_do_not_cluster_under_the_parent_folder() {
        let dev = PathBuf::from("/Users/me/dev");
        let home = PathBuf::from("/Users/me");
        let nodvox = dev.join("nodvox");
        let applydjin = dev.join("applydjin");
        let projects = HashSet::from([nodvox.clone(), applydjin.clone()]);
        assert_eq!(cluster_parent(&nodvox, &projects), nodvox);
        assert_eq!(cluster_parent(&applydjin, &projects), applydjin);
        assert_ne!(cluster_parent(&nodvox, &projects), dev);
        assert_ne!(cluster_parent(&nodvox, &projects), home);
    }

    #[test]
    fn a_blocked_folder_shows_why_and_a_cautioned_one_shows_the_caution() {
        use sweeploom_core::{
            ActivityEvidence, Blocker, CandidateId, CandidateKind, CandidateOwner,
            DeletionStrategy, ProjectId, RebuildAssessment, SafetyAssessment, UserPolicy, Warning,
        };
        let make = |safety| Candidate {
            id: CandidateId(1),
            kind: CandidateKind::BuildArtifact,
            owner: CandidateOwner::Project(ProjectId(PathBuf::from("/dev/app"))),
            path: PathBuf::from("/dev/app/target"),
            logical_bytes: 1,
            allocated_bytes: None,
            file_count: 1,
            activity: ActivityEvidence::default(),
            safety,
            rebuild: RebuildAssessment::default(),
            deletion: DeletionStrategy::PermanentGenerated,
            evidence: Vec::new(),
            user_policy: UserPolicy::Default,
        };
        let blocked = Chip::of(&make(SafetyAssessment::blocked(Blocker::RecentWrite)));
        assert_eq!(
            blocked.map(|chip| chip.label()).as_deref(),
            Some("Blocked: files were written in the last 15 minutes, a build may be running")
        );
        let mut safety = SafetyAssessment::safe();
        safety.warnings.push(Warning::UncommittedChanges(69));
        let warned = Chip::of(&make(safety));
        assert_eq!(
            warned.map(|chip| chip.label()).as_deref(),
            Some("Warning: uncommitted changes in project")
        );
        assert_eq!(Chip::of(&make(SafetyAssessment::safe())), None);
    }

    #[test]
    fn last_use_reads_as_an_age_and_is_absent_when_unknown() {
        let now = UNIX_EPOCH + std::time::Duration::from_secs(10 * 86_400);
        let a_day_ago = now - std::time::Duration::from_secs(86_400 + 60);
        assert_eq!(
            used_text(Some(a_day_ago), now).as_deref(),
            Some("used 1 d ago")
        );
        assert_eq!(used_text(Some(now), now).as_deref(), Some("used just now"));
        assert_eq!(used_text(None, now), None);
    }
}
