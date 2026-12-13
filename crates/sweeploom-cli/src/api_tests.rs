use super::*;

#[test]
fn mcp_apply_without_confirm_does_not_run() {
    let report = apply_cleanup(ApplyRequest {
        confirm: false,
        root: std::env::temp_dir(),
        ids: Vec::new(),
    });
    assert!(!report.ok);
    assert_eq!(report.deleted, 0);
    assert!(
        report
            .error
            .as_deref()
            .unwrap_or("")
            .contains("confirm=true")
    );
}

#[test]
fn advise_does_not_claim_history() {
    assert_eq!(
        advise_one("history.jsonl", AiClass::History, None).label(),
        ""
    );
    assert_eq!(
        advise_one("AGENTS.md", AiClass::Context, None).label(),
        "keep"
    );
}

fn full_target(root: &std::path::Path) -> CandidateView {
    cleanup_candidates(root)
        .into_iter()
        .find(|row| row.title.contains("Full"))
        .expect("the full cargo target is offered")
}

#[test]
fn explain_names_the_warning_for_a_dirty_repo_with_ignored_output() {
    let root = sweeploom_dev::testkit::dirty_cargo_repo("api-warn");
    let row = full_target(&root);
    assert!(!row.blocked);
    assert_eq!(row.reason, None);
    let explained = explain_candidate(&root, row.id).expect("known candidate");
    assert_eq!(explained.warnings, ["uncommitted changes in project"]);
    assert!(explained.blockers.is_empty());
    let json = serde_json::to_value(&explained).unwrap();
    assert_eq!(json["warnings"][0], "uncommitted changes in project");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn blocked_candidates_carry_a_reason_in_the_list_and_every_blocker_in_explain() {
    let root = sweeploom_dev::testkit::dirty_cargo_repo("api-block");
    sweeploom_dev::testkit::git(&root, &["add", "-f", "target/debug/deps/a.rlib"]);
    let row = full_target(&root);
    assert!(row.blocked);
    assert_eq!(row.reason.as_deref(), Some("Git tracks files inside it"));
    assert!(row.blockers.is_empty(), "the list stays short");
    let explained = explain_candidate(&root, row.id).expect("known candidate");
    assert_eq!(explained.blockers, ["Git tracks files inside it"]);
    assert_eq!(explained.reason, explained.blockers.first().cloned());
    assert!(explained.warnings.is_empty());
    let json = serde_json::to_value(&explained).unwrap();
    assert_eq!(json["blocked"], true);
    assert_eq!(json["reason"], "Git tracks files inside it");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_dirty_repo_whose_output_is_not_ignored_says_why() {
    let root = sweeploom_dev::testkit::dirty_cargo_repo("api-exposed");
    std::fs::write(root.join(".gitignore"), "").unwrap();
    let row = full_target(&root);
    assert_eq!(
        row.reason.as_deref(),
        Some("uncommitted changes in project")
    );
    let _ = std::fs::remove_dir_all(&root);
}
