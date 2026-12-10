use super::*;
use std::fs;
use std::path::PathBuf;
use sweeploom_core::{
    ActivityEvidence, Candidate, CandidateKind, CandidateOwner, RebuildAssessment,
    SafetyAssessment, UserPolicy,
};

fn generated(id: u64, path: PathBuf, bytes: u64) -> Candidate {
    Candidate {
        id: CandidateId(id),
        kind: CandidateKind::BuildArtifact,
        owner: CandidateOwner::Project(sweeploom_core::ProjectId(
            path.parent().unwrap_or(&path).to_path_buf(),
        )),
        path,
        logical_bytes: bytes,
        allocated_bytes: None,
        file_count: 1,
        activity: ActivityEvidence::default(),
        safety: SafetyAssessment::safe(),
        rebuild: RebuildAssessment::default(),
        deletion: DeletionStrategy::PermanentGenerated,
        evidence: Vec::new(),
        user_policy: UserPolicy::Default,
    }
}

#[test]
fn changed_descendant_is_skipped() {
    let root = std::env::temp_dir().join(format!("sweeploom-exec-rev-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let target = root.join("target");
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("artifact.bin"), b"one").unwrap();
    let candidate = generated(1, target.clone(), 3);
    let ctx = ExecutionContext::observed(&[]);
    let plan = build_plan_with(&[candidate], None, &ctx);
    fs::write(target.join("artifact.bin"), b"changed-after-plan").unwrap();
    let (report, _) = apply_plan_with(&plan, &ctx);
    assert_eq!(report.counts.deleted, 0);
    assert!(target.exists(), "changed descendant must survive");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn generated_directory_is_deleted_when_evidence_is_known() {
    let root = std::env::temp_dir().join(format!("sweeploom-exec-del-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let target = root.join("target");
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("a.bin"), b"stale").unwrap();
    let candidate = generated(2, target.clone(), 5);
    let ctx = ExecutionContext::observed(&[]);
    let plan = build_plan_with(&[candidate], None, &ctx);
    let (report, receipt) = apply_plan_with(&plan, &ctx);
    assert_eq!(report.counts.deleted, 1);
    assert_eq!(receipt.counts.deleted, 1);
    assert!(receipt.actual_free_space_delta.is_none());
    assert!(!target.exists(), "generated path must be removed");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn descendant_newer_than_directory_is_not_a_post_plan_write() {
    let root =
        std::env::temp_dir().join(format!("sweeploom-exec-dir-mtime-{}", std::process::id()));
    let target = root.join("target");
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("a.bin"), b"stale").unwrap();
    let old = SystemTime::now() - std::time::Duration::from_secs(86400);
    open_dir(&target)
        .set_times(fs::FileTimes::new().set_modified(old))
        .unwrap();
    let mut candidate = generated(55, target.clone(), 5);
    candidate.activity.latest_any_modified = Some(old);
    let ctx = ExecutionContext::observed(&[]);
    let plan = build_plan_with(&[candidate], None, &ctx);
    assert_eq!(revalidate_with(&plan.entries[0], &ctx), None);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn unknown_process_evidence_refuses_apply() {
    let root = std::env::temp_dir().join(format!("sweeploom-exec-unk-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let target = root.join("target");
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("a.bin"), b"stale").unwrap();
    let candidate = generated(3, target.clone(), 5);
    let planned = build_plan_with(&[candidate], None, &ExecutionContext::observed(&[]));
    let (report, _) = apply_plan_with(&planned, &ExecutionContext::unknown());
    assert_eq!(report.counts.deleted, 0);
    assert!(target.exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn src_is_never_planned() {
    let root = std::env::temp_dir().join(format!("sweeploom-exec-src-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let src = root.join("src");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("lib.rs"), b"fn x() {}").unwrap();
    let candidate = generated(4, src.clone(), 8);
    let ctx = ExecutionContext::observed(&[]);
    let plan = build_plan_with(&[candidate], None, &ctx);
    assert!(plan.entries.is_empty());
    let _ = fs::remove_dir_all(&root);
}

/// A directory handle that can change its times. Windows only opens
/// directories with `FILE_FLAG_BACKUP_SEMANTICS` and attribute write access.
fn open_dir(path: &std::path::Path) -> fs::File {
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .write(true)
            .custom_flags(0x0200_0000)
            .open(path)
    };
    #[cfg(not(windows))]
    let file = fs::File::open(path);
    file.unwrap()
}

fn dirty_plan(name: &str) -> (std::path::PathBuf, CleanPlan) {
    let root = sweeploom_dev::testkit::dirty_cargo_repo(name);
    let candidate = generated(70, root.join("target"), 4096);
    let plan = build_plan_with(&[candidate], None, &ExecutionContext::observed(&[]));
    assert_eq!(plan.entries.len(), 1);
    (root, plan)
}

#[test]
fn dirty_repo_still_deletes_ignored_build_output_and_never_source() {
    let (root, plan) = dirty_plan("exec-dirty-ok");
    let (report, _) = apply_plan_with(&plan, &ExecutionContext::observed(&[]));
    assert_eq!(report.counts.deleted, 1, "{report:?}");
    assert!(!root.join("target").exists());
    assert!(root.join("src").join("lib.rs").is_file());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn folder_that_becomes_tracked_between_plan_and_apply_survives() {
    let (root, plan) = dirty_plan("exec-tracked");
    sweeploom_dev::testkit::git(&root, &["add", "-f", "target/debug/deps/a.rlib"]);
    let ctx = ExecutionContext::observed(&[]);
    assert_eq!(
        revalidate_with(&plan.entries[0], &ctx),
        Some(SkipReason::Blocked(
            sweeploom_core::Blocker::TrackedInOutput
        ))
    );
    let (report, _) = apply_plan_with(&plan, &ctx);
    assert_eq!(report.counts.deleted, 0);
    assert!(
        root.join("target")
            .join("debug")
            .join("deps")
            .join("a.rlib")
            .exists()
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn folder_that_stops_being_ignored_between_plan_and_apply_survives() {
    let (root, plan) = dirty_plan("exec-unignored");
    fs::write(root.join(".gitignore"), "").unwrap();
    let ctx = ExecutionContext::observed(&[]);
    assert_eq!(
        revalidate_with(&plan.entries[0], &ctx),
        Some(SkipReason::Blocked(
            sweeploom_core::Blocker::DirtyTrackedFiles
        ))
    );
    assert!(root.join("target").exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_build_that_starts_after_the_plan_stops_the_delete() {
    let (root, plan) = dirty_plan("exec-late-build");
    fs::write(root.join("target").join("late.rlib"), b"linking").unwrap();
    let ctx = ExecutionContext::observed(&[]);
    assert_eq!(
        revalidate_with(&plan.entries[0], &ctx),
        Some(SkipReason::Changed)
    );
    assert!(root.join("target").exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_live_build_tool_stops_the_delete() {
    let (root, plan) = dirty_plan("exec-live");
    let busy = [sweeploom_dev::testkit::process(
        "rustc.exe",
        &root.join("target"),
    )];
    let ctx = ExecutionContext::observed(&busy);
    assert_eq!(
        revalidate_with(&plan.entries[0], &ctx),
        Some(SkipReason::Blocked(sweeploom_core::Blocker::ActiveProcess))
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_build_tool_in_the_project_root_stops_the_delete_before_it_writes() {
    let (root, plan) = dirty_plan("exec-root-build");
    // `cargo build` waiting on a lock: cwd is the project root, no path argument.
    let busy = [sweeploom_dev::testkit::process("cargo.exe", &root)];
    let ctx = ExecutionContext::observed(&busy);
    assert_eq!(
        revalidate_with(&plan.entries[0], &ctx),
        Some(SkipReason::Blocked(sweeploom_core::Blocker::ActiveProcess))
    );
    assert!(root.join("target").exists());
    // An unrelated process in the same folder does not block.
    let other = [sweeploom_dev::testkit::process("notepad.exe", &root)];
    assert_eq!(
        revalidate_with(&plan.entries[0], &ExecutionContext::observed(&other)),
        None
    );
    let _ = fs::remove_dir_all(&root);
}
