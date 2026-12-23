use std::path::{Path, PathBuf};

use sweeploom_core::{
    ActivityEvidence, Blocker, Candidate, CandidateId, CandidateKind, CandidateOwner,
    DeletionStrategy, RebuildAssessment, SafetyAssessment, UserPolicy,
};

use super::assessment::{assess, assess_path};

struct Fixture {
    home: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let home = std::env::temp_dir().join(format!(
            "sweeploom-assessment-{name}-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&home).unwrap();
        Self { home }
    }

    fn candidate(&self, name: &str, deletion: DeletionStrategy) -> Candidate {
        let path = self.home.join(name);
        std::fs::write(&path, b"content").unwrap();
        Candidate {
            id: CandidateId(1),
            kind: CandidateKind::BuildArtifact,
            owner: CandidateOwner::User,
            path,
            logical_bytes: 7,
            allocated_bytes: None,
            file_count: 1,
            activity: ActivityEvidence::default(),
            safety: SafetyAssessment::safe(),
            rebuild: RebuildAssessment::default(),
            deletion,
            evidence: Vec::new(),
            user_policy: UserPolicy::Default,
        }
    }

    fn at(&self, path: &Path) -> Candidate {
        Candidate {
            path: path.to_owned(),
            ..self.candidate("fixture.bin", DeletionStrategy::InspectOnly)
        }
    }
}

#[test]
fn an_explorer_file_has_manual_actions_without_a_cleanup_candidate() {
    let fixture = Fixture::new("explorer-file");
    let path = fixture.home.join("ordinary.bin");
    std::fs::write(&path, b"content").unwrap();

    let assessment = assess_path(&path, &fixture.home);

    assert!(!assessment.clean.available);
    assert!(assessment.trash.available);
    assert!(assessment.delete.available);
    assert!(
        assessment
            .trash
            .reason
            .contains(crate::platform::trash_name())
    );
    std::fs::remove_dir_all(&fixture.home).unwrap();
}

#[test]
fn generated_and_inspect_only_rows_have_independent_manual_actions() {
    let fixture = Fixture::new("actions");
    let generated = assess(
        &fixture.candidate("target", DeletionStrategy::PermanentGenerated),
        &fixture.home,
    );
    let inspect = assess(
        &fixture.candidate("installer.dmg", DeletionStrategy::InspectOnly),
        &fixture.home,
    );

    assert!(generated.clean.available);
    assert!(generated.trash.available);
    assert!(generated.delete.available);
    assert!(!inspect.clean.available);
    assert!(inspect.trash.available);
    assert!(inspect.delete.available);
    assert!(inspect.clean.reason.contains("not generated"));
    std::fs::remove_dir_all(&fixture.home).unwrap();
}

#[test]
fn a_generated_blocker_does_not_forbid_manual_file_deletion() {
    let fixture = Fixture::new("blocked-generated");
    let mut candidate = fixture.candidate("target", DeletionStrategy::PermanentGenerated);
    candidate.safety = SafetyAssessment::blocked(Blocker::ActiveProcess);

    let assessment = assess(&candidate, &fixture.home);

    assert!(!assessment.clean.available);
    assert!(assessment.trash.available);
    assert!(assessment.delete.available);
    std::fs::remove_dir_all(&fixture.home).unwrap();
}

#[test]
fn a_protected_root_refuses_both_manual_actions() {
    let fixture = Fixture::new("protected-root");
    let protected = assess(&fixture.at(&fixture.home), &fixture.home);

    assert!(!protected.trash.available);
    assert!(!protected.delete.available);
    std::fs::remove_dir_all(&fixture.home).unwrap();
}
