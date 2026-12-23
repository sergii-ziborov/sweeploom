use super::*;
use sweeploom_core::{
    ActivityEvidence, Blocker, CandidateId, CandidateKind, CandidateOwner, Evidence, ProjectId,
    RebuildAssessment, SafetyAssessment, Warning,
};

fn item(name: &str, bytes: u64, safety: SafetyAssessment, detail: Option<&str>) -> Candidate {
    Candidate {
        id: CandidateId(1),
        kind: CandidateKind::BuildArtifact,
        owner: CandidateOwner::Project(ProjectId(PathBuf::from("/dev/weavatrix-rust"))),
        path: PathBuf::from("/dev/weavatrix-rust").join(name),
        logical_bytes: bytes,
        allocated_bytes: None,
        file_count: 1,
        activity: ActivityEvidence::default(),
        safety,
        rebuild: RebuildAssessment::default(),
        deletion: DeletionStrategy::PermanentGenerated,
        evidence: detail
            .map(|text| vec![Evidence::exact(sweeploom_core::BLOCKER_DETAIL_KEY, text)])
            .unwrap_or_default(),
        user_policy: UserPolicy::Default,
    }
}

fn busy(name: &str) -> Candidate {
    item(
        name,
        10,
        SafetyAssessment::blocked(Blocker::ActiveProcess),
        Some("cargo.exe is using it"),
    )
}

fn warned() -> Candidate {
    let mut safety = SafetyAssessment::safe();
    safety.warnings.push(Warning::UncommittedChanges(69));
    item("target", 4_100_000_000, safety, None)
}

#[test]
fn a_blocked_selection_names_the_blocker_instead_of_zero() {
    let summary = summarize(&[], &[busy("target")]);
    let note = summary.note(1);
    assert_eq!(note, "1 selected · blocked: cargo.exe is using it");
    assert!(!note.contains("0 cleanable"));
    assert!(
        summary
            .hint("fallback")
            .starts_with("Blocked: cargo.exe is using it.")
    );
}

#[test]
fn the_blocker_count_is_shown_when_several_items_share_it() {
    let summary = summarize(&[], &[busy("target"), busy("node_modules")]);
    assert_eq!(
        summary.note(2),
        "2 selected · blocked: cargo.exe is using it (2 items)"
    );
}

#[test]
fn a_warned_selection_is_cleanable_and_says_why_it_is_cautioned() {
    let summary = summarize(&[warned()], &[]);
    assert_eq!(
        summary.note(1),
        format!(
            "1 selected · {} cleanable (uncommitted changes in project)",
            crate::format::format_bytes(4_100_000_000)
        )
    );
    assert_eq!(summary.hint("fallback"), "fallback");
}

#[test]
fn a_mixed_selection_reports_both_sides() {
    let summary = summarize(&[warned()], &[busy("node_modules")]);
    assert_eq!(
        summary.note(2),
        format!(
            "2 selected · {} cleanable (uncommitted changes in project) · 1 blocked: cargo.exe is using it",
            crate::format::format_bytes(4_100_000_000)
        )
    );
}

#[test]
fn an_empty_result_says_nothing_to_clean() {
    let note = summarize(&[], &[]).note(3);
    assert_eq!(note, "3 selected · nothing to clean");
}

#[test]
fn policy_holds_are_blockers_in_words() {
    let mut kept = item("target", 5, SafetyAssessment::safe(), None);
    kept.user_policy = UserPolicy::Keep;
    assert_eq!(
        summarize(&[], &[kept]).note(1),
        "1 selected · blocked: you chose to keep it"
    );
}

#[test]
fn only_outermost_blocked_generated_folders_under_the_selection_count() {
    let outer = busy("target");
    let inner = busy("target/debug");
    let elsewhere = {
        let mut other = busy("x");
        other.path = PathBuf::from("/other/target");
        other
    };
    let mut inspect = busy("history");
    inspect.deletion = DeletionStrategy::InspectOnly;
    let all = [outer, inner, elsewhere, inspect];
    let found = blocked_under(all.iter(), &[PathBuf::from("/dev/weavatrix-rust")]);
    assert_eq!(found.len(), 1);
    assert!(found[0].path.ends_with("target"));
}
