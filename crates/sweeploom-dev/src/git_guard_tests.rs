use super::*;
use crate::cargo::{CargoOffer, CargoTrim, cargo_offers};
use crate::testkit::{age_tree, dirty_cargo_repo, git, process, temp_dir};
use std::fs;
use std::time::Duration;

const TWO_DAYS: Duration = Duration::from_secs(2 * 86_400);

fn full(offers: &[CargoOffer]) -> &CargoOffer {
    offers
        .iter()
        .find(|offer| offer.mode == CargoTrim::Full)
        .expect("full target offer")
}

fn cleanup(root: &Path) {
    let _ = fs::remove_dir_all(root);
}

#[test]
fn dirty_repo_with_ignored_target_is_cleanable_with_a_warning() {
    let root = dirty_cargo_repo("guard-dirty-ok");
    let offers = cargo_offers(&root, &[]);
    let target = full(&offers);
    assert!(!target.blocked, "{target:?}");
    assert_eq!(target.blocker, None);
    assert_eq!(target.warning, Some(Warning::UncommittedChanges(1)));
    let age = SystemTime::now().duration_since(target.last_modified.expect("last write"));
    assert!(age.expect("in the past") >= Duration::from_secs(86_400));
    cleanup(&root);
}

#[test]
fn clean_repo_needs_no_warning() {
    let root = dirty_cargo_repo("guard-clean");
    git(&root, &["checkout", "--", "src/lib.rs"]);
    let offers = cargo_offers(&root, &[]);
    assert!(!full(&offers).blocked);
    assert_eq!(full(&offers).warning, None);
    cleanup(&root);
}

#[test]
fn tracked_file_inside_target_blocks_dirty_and_clean_repos() {
    let root = dirty_cargo_repo("guard-tracked");
    git(&root, &["add", "-f", "target/debug/deps/a.rlib"]);
    let offers = cargo_offers(&root, &[]);
    assert_eq!(full(&offers).blocker, Some(Blocker::TrackedInOutput));
    git(&root, &["commit", "-q", "-m", "oops, build output"]);
    git(&root, &["checkout", "--", "src/lib.rs"]);
    let offers = cargo_offers(&root, &[]);
    assert_eq!(full(&offers).blocker, Some(Blocker::TrackedInOutput));
    cleanup(&root);
}

#[test]
fn live_process_blocks_and_names_itself() {
    let root = dirty_cargo_repo("guard-process");
    let busy = [process("cargo.exe", &root)];
    let offers = cargo_offers(&root, &busy);
    let target = full(&offers);
    assert_eq!(target.blocker, Some(Blocker::ActiveProcess));
    assert_eq!(target.detail.as_deref(), Some("cargo.exe is using it"));
    assert_eq!(target.warning, None);
    cleanup(&root);
}

#[test]
fn recent_writes_block_a_dirty_repo() {
    let root = dirty_cargo_repo("guard-recent");
    fs::write(
        root.join("target")
            .join("debug")
            .join("deps")
            .join("b.rlib"),
        b"still being linked",
    )
    .unwrap();
    let offers = cargo_offers(&root, &[]);
    assert_eq!(full(&offers).blocker, Some(Blocker::RecentWrite));
    assert_eq!(full(&offers).warning, None);
    cleanup(&root);
}

#[test]
fn dirty_repo_with_target_not_ignored_stays_blocked() {
    let root = dirty_cargo_repo("guard-exposed");
    fs::write(root.join(".gitignore"), "").unwrap();
    let offers = cargo_offers(&root, &[]);
    assert_eq!(full(&offers).blocker, Some(Blocker::DirtyTrackedFiles));
    cleanup(&root);
}

#[test]
fn nested_gitignore_and_self_ignoring_folders_count_as_ignored() {
    let root = temp_dir("guard-nested");
    let app = root.join("app");
    fs::create_dir_all(app.join("src")).unwrap();
    fs::create_dir_all(app.join("target").join("debug")).unwrap();
    fs::write(app.join("Cargo.toml"), "[package]\nname = \"app\"\n").unwrap();
    fs::write(app.join("src").join("lib.rs"), "pub fn a() {}\n").unwrap();
    fs::write(app.join(".gitignore"), "target/\n").unwrap();
    fs::write(
        app.join("target").join("debug").join("x.rlib"),
        [0_u8; 2048],
    )
    .unwrap();
    git(&root, &["init", "-q"]);
    git(&root, &["config", "core.autocrlf", "false"]);
    git(&root, &["config", "user.email", "test@sweeploom.local"]);
    git(&root, &["config", "user.name", "SweepLoom Test"]);
    git(
        &root,
        &["add", "app/Cargo.toml", "app/src", "app/.gitignore"],
    );
    git(&root, &["commit", "-q", "-m", "init"]);
    fs::write(app.join("src").join("lib.rs"), "pub fn a() { /* wip */ }\n").unwrap();
    age_tree(&app.join("target"), TWO_DAYS);
    let offers = cargo_offers(&app, &[]);
    assert!(!full(&offers).blocked, "nested .gitignore: {offers:?}");
    assert!(full(&offers).warning.is_some());
    // Without any ignore rule, a `*` .gitignore inside the folder still counts.
    fs::write(app.join(".gitignore"), "").unwrap();
    fs::write(app.join("target").join(".gitignore"), "*\n").unwrap();
    age_tree(&app.join("target"), TWO_DAYS);
    let offers = cargo_offers(&app, &[]);
    assert!(!full(&offers).blocked, "self-ignoring folder: {offers:?}");
    cleanup(&root);
}

#[test]
fn unreadable_git_state_blocks_even_ignored_output() {
    let root = temp_dir("guard-unknown");
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::write(root.join(".git").join("HEAD"), "not-a-repo").unwrap();
    fs::create_dir_all(root.join("target").join("debug")).unwrap();
    fs::write(root.join("Cargo.toml"), "[package]\nname = \"demo\"\n").unwrap();
    fs::write(
        root.join("target").join("debug").join("a.rlib"),
        [0_u8; 2048],
    )
    .unwrap();
    age_tree(&root.join("target"), TWO_DAYS);
    let offers = cargo_offers(&root, &[]);
    assert_eq!(full(&offers).blocker, Some(Blocker::UnknownGitState));
    // Ignored, quiet, but the index cannot be read: nothing proves it untracked.
    fs::write(root.join(".gitignore"), "target/\n").unwrap();
    let offers = cargo_offers(&root, &[]);
    assert_eq!(full(&offers).blocker, Some(Blocker::UnknownGitState));
    assert_eq!(full(&offers).warning, None);
    let target = root.join("target");
    let old = SystemTime::now() - TWO_DAYS;
    assert_eq!(
        generated_git_blocker(&target, Some(old)),
        Some(Blocker::UnknownGitState)
    );
    cleanup(&root);
}

fn quiet() -> Newest {
    Newest {
        at: None,
        complete: true,
    }
}

#[test]
fn unknown_state_passes_only_with_a_proven_untracked_ignored_folder() {
    let probe = |ignored, tracked| Some(OutputGit { ignored, tracked });
    let verdict = |probe| decide(&GitSafety::Unknown, probe, &quiet);
    assert_eq!(verdict(probe(true, Some(false))).blocker, None);
    assert_eq!(
        verdict(probe(true, Some(false))).warning,
        Some(Warning::GitStateUnknown)
    );
    for unproven in [probe(true, None), probe(false, Some(false)), None] {
        assert_eq!(
            verdict(unproven).blocker,
            Some(Blocker::UnknownGitState),
            "{unproven:?}"
        );
    }
}

#[test]
fn self_ignoring_folder_with_a_negation_is_not_ignored() {
    let root = dirty_cargo_repo("guard-negation");
    fs::write(root.join(".gitignore"), "").unwrap();
    let target = root.join("target");
    fs::write(target.join(".gitignore"), "*\n!notes.md\n").unwrap();
    age_tree(&target, TWO_DAYS);
    let offers = cargo_offers(&root, &[]);
    assert_eq!(full(&offers).blocker, Some(Blocker::DirtyTrackedFiles));
    fs::write(target.join(".gitignore"), "# build output\n*\n").unwrap();
    age_tree(&target, TWO_DAYS);
    let offers = cargo_offers(&root, &[]);
    assert!(!full(&offers).blocked, "{offers:?}");
    cleanup(&root);
}

#[test]
fn apply_time_check_refuses_when_the_folder_becomes_tracked_or_exposed() {
    let root = dirty_cargo_repo("guard-apply");
    let target = root.join("target");
    let old = SystemTime::now() - TWO_DAYS;
    assert_eq!(generated_git_blocker(&target, Some(old)), None);
    assert_eq!(
        generated_git_blocker(&target, Some(SystemTime::now())),
        Some(Blocker::RecentWrite)
    );
    git(&root, &["add", "-f", "target/debug/deps/a.rlib"]);
    assert_eq!(
        generated_git_blocker(&target, Some(old)),
        Some(Blocker::TrackedInOutput)
    );
    git(&root, &["rm", "-q", "--cached", "target/debug/deps/a.rlib"]);
    fs::write(root.join(".gitignore"), "").unwrap();
    assert_eq!(
        generated_git_blocker(&target, Some(old)),
        Some(Blocker::DirtyTrackedFiles)
    );
    cleanup(&root);
}

#[test]
fn untracked_notes_do_not_block_ignored_output() {
    let root = dirty_cargo_repo("guard-untracked");
    git(&root, &["checkout", "--", "src/lib.rs"]);
    fs::write(root.join("notes.txt"), "scratch").unwrap();
    let offers = cargo_offers(&root, &[]);
    assert!(!full(&offers).blocked, "{offers:?}");
    assert_eq!(full(&offers).warning, Some(Warning::UncommittedChanges(1)));
    cleanup(&root);
}
