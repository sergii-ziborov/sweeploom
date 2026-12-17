//! The Explorer walk's project facts, truncation flag and covered subtrees, end to end.

use std::fs;
use std::path::{Path, PathBuf};

use super::{InventoryLimits, InventoryReport, scan_inventory};

fn temp_root(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "sweeploom-facts-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|item| item.as_nanos())
            .unwrap_or(0)
    ));
    fs::create_dir_all(&root).unwrap();
    crate::canonical_path(&root)
}

fn write(dir: &Path, name: &str, text: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join(name), text).unwrap();
}

fn scan(root: &Path) -> InventoryReport {
    scan_inventory(root, InventoryLimits::gui()).unwrap()
}

#[test]
fn the_walk_reports_markers_and_lockfiles_per_project_folder() {
    let root = temp_root("facts");
    let app = root.join("app");
    fs::create_dir_all(app.join(".git")).unwrap();
    write(&app, "Cargo.toml", "[package]");
    write(&app, "Cargo.lock", "0123456789");
    write(&app, "id_rsa", "secret");
    write(&app, "tls.pem", "secret");
    write(&app.join("web"), "package.json", "{}");
    write(&app.join("web"), "package-lock.json", "{\"a\":1}");
    write(&app.join("web"), "requirements.txt", "x==1");
    write(
        &app.join("web").join("node_modules").join("dep"),
        "package.json",
        "{}",
    );
    write(&app.join("target").join("debug"), "Cargo.toml", "");
    fs::create_dir_all(root.join("ios").join("App.xcodeproj")).unwrap();
    write(&root.join("plain"), "notes.txt", "no marker");
    let report = scan(&root);
    fs::remove_dir_all(&root).ok();

    let paths: Vec<&Path> = report
        .project_facts
        .iter()
        .map(|f| f.path.as_path())
        .collect();
    let projects: Vec<&Path> = report.projects.iter().map(PathBuf::as_path).collect();
    assert_eq!(paths, projects, "facts and projects are the same folders");
    assert_eq!(
        projects,
        [
            app.as_path(),
            app.join("web").as_path(),
            root.join("ios").as_path()
        ]
    );
    let by = |path: &Path| {
        report
            .project_facts
            .iter()
            .find(|f| f.path == path)
            .unwrap()
    };
    let top = by(&app);
    assert_eq!(top.markers, [".git", "Cargo.toml"]);
    assert_eq!(top.locks.len(), 1);
    assert_eq!(
        (top.locks[0].name.as_str(), top.locks[0].size),
        ("Cargo.lock", 10)
    );
    assert!(top.locks[0].mtime > 0);
    let web = by(&app.join("web"));
    assert_eq!(web.markers, ["package.json"]);
    let lock_names: Vec<&str> = web.locks.iter().map(|lock| lock.name.as_str()).collect();
    assert_eq!(lock_names, ["package-lock.json", "requirements.txt"]);
    assert_eq!(by(&root.join("ios")).markers, ["App.xcodeproj"]);
    assert!(!report.projects_truncated);
}

#[test]
fn a_gitfile_marks_a_worktree_and_files_inside_dot_git_are_ignored() {
    let root = temp_root("worktree");
    write(
        &root.join("wt"),
        ".git",
        "gitdir: ../main/.git/worktrees/wt",
    );
    write(&root.join("main").join(".git"), "config", "[core]");
    write(&root.join("main").join(".git"), "package.json", "{}");
    let report = scan(&root);
    fs::remove_dir_all(&root).ok();
    let paths: Vec<&Path> = report
        .project_facts
        .iter()
        .map(|f| f.path.as_path())
        .collect();
    // main is a project through its .git folder; what is inside .git is never a project.
    assert_eq!(
        paths,
        [root.join("main").as_path(), root.join("wt").as_path()]
    );
    assert_eq!(report.project_facts[0].markers, [".git"]);
    assert_eq!(report.project_facts[1].markers, [".git"]);
    assert_eq!(report.projects, [root.join("main"), root.join("wt")]);
}

#[test]
fn too_many_project_folders_set_the_truncation_flag() {
    let root = temp_root("truncated");
    for index in 0..7 {
        write(&root.join(format!("p{index}")), "package.json", "{}");
    }
    let small = scan_inventory(
        &root,
        InventoryLimits {
            max_projects: 3,
            ..InventoryLimits::gui()
        },
    )
    .unwrap();
    let whole = scan(&root);
    fs::remove_dir_all(&root).ok();
    assert!(small.projects_truncated);
    assert_eq!(small.projects.len(), 3);
    assert_eq!(small.project_facts.len(), 3);
    let kept: Vec<&PathBuf> = small.project_facts.iter().map(|f| &f.path).collect();
    assert_eq!(kept, small.projects.iter().collect::<Vec<_>>());
    assert!(!whole.projects_truncated);
    assert_eq!(whole.projects.len(), 7);
}

#[test]
fn the_gui_walk_keeps_four_thousand_projects() {
    assert_eq!(InventoryLimits::gui().max_projects, 4096);
    assert_eq!(InventoryLimits::default().max_projects, 256);
}

#[test]
fn a_clean_walk_covers_the_whole_root() {
    let root = temp_root("clean");
    write(&root.join("a"), "package.json", "{}");
    write(&root.join("b").join("c"), "Cargo.toml", "");
    let report = scan(&root);
    fs::remove_dir_all(&root).ok();
    assert_eq!(report.errors, 0);
    assert_eq!(report.walked.len(), 1);
    assert_eq!(report.walked[0].root, root);
    assert!(report.walked[0].complete);
}

#[test]
fn the_entry_cap_leaves_the_root_incomplete() {
    let root = temp_root("capped");
    for index in 0..30 {
        write(&root.join(format!("d{index:02}")), "package.json", "{}");
    }
    let report = scan_inventory(
        &root,
        InventoryLimits {
            max_entries: Some(25),
            ..InventoryLimits::gui()
        },
    )
    .unwrap();
    fs::remove_dir_all(&root).ok();
    assert!(report.capped);
    let top = &report.walked[0];
    assert_eq!(top.root, root);
    assert!(!top.complete, "a capped walk is never complete");
    for inner in &report.walked[1..] {
        assert!(inner.complete && inner.root.starts_with(&root) && inner.root != root);
    }
}

#[cfg(unix)]
#[test]
fn an_unreadable_folder_makes_only_its_own_chain_incomplete() {
    use std::os::unix::fs::PermissionsExt;

    let root = temp_root("denied");
    write(&root.join("good").join("deep"), "package.json", "{}");
    write(&root.join("mixed").join("fine"), "package.json", "{}");
    let locked = root.join("mixed").join("locked");
    write(&locked, "package.json", "{}");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let readable = fs::read_dir(&locked).is_ok();
    let report = scan(&root);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    fs::remove_dir_all(&root).ok();
    if readable {
        return; // running as root: nothing is unreadable
    }
    assert!(report.errors > 0);
    let incomplete: Vec<&Path> = report
        .walked
        .iter()
        .filter(|item| !item.complete)
        .map(|item| item.root.as_path())
        .collect();
    assert_eq!(incomplete, [root.as_path()]);
    let complete: Vec<&Path> = report
        .walked
        .iter()
        .filter(|item| item.complete)
        .map(|item| item.root.as_path())
        .collect();
    assert_eq!(
        complete,
        [
            root.join("good").as_path(),
            root.join("mixed").join("fine").as_path()
        ]
    );
}

#[test]
fn taking_the_project_scan_empties_the_report() {
    let root = temp_root("take");
    write(&root.join("a"), "Cargo.toml", "");
    write(&root.join("a"), "Cargo.lock", "");
    let mut capped = scan_inventory(
        &root,
        InventoryLimits {
            max_projects: 0,
            ..InventoryLimits::gui()
        },
    )
    .unwrap();
    assert!(capped.projects_truncated);
    let mut report2 = scan(&root);
    fs::remove_dir_all(&root).ok();
    let taken = report2.take_project_scan();
    assert_eq!(taken.root, root);
    assert!(taken.at > 0 && !taken.truncated && !taken.is_empty());
    assert_eq!(taken.facts.len(), 1);
    assert_eq!(taken.subtrees.len(), 1);
    assert!(report2.project_facts.is_empty() && report2.walked.is_empty());
    assert!(!report2.projects_truncated);
    assert_eq!(report2.projects.len(), 1, "the project list stays");
    assert!(capped.take_project_scan().truncated);
}

#[test]
fn old_archives_without_the_new_fields_still_load_and_new_ones_stay_small() {
    let root = temp_root("serde");
    write(&root.join("a"), "package.json", "{}");
    let mut report = scan(&root);
    fs::remove_dir_all(&root).ok();
    assert!(!report.project_facts.is_empty() && !report.walked.is_empty());
    let _ = report.take_project_scan();
    let text = serde_json::to_string(&report).unwrap();
    for key in ["project_facts", "projects_truncated", "walked"] {
        assert!(!text.contains(key), "{key} is archived: {text}");
    }
    let back: InventoryReport = serde_json::from_str(&text).unwrap();
    assert_eq!(back, report);
    let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert!(value.as_object_mut().unwrap().remove("capped").is_some());
    value["capped"] = serde_json::Value::Bool(false);
    let old: InventoryReport = serde_json::from_value(value).unwrap();
    assert!(old.project_facts.is_empty() && !old.projects_truncated && old.walked.is_empty());
}
