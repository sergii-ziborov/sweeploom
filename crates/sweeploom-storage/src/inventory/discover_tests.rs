//! Discovery budgets: folders of repos, member counting, stop and streaming.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use super::{
    DiscoverLimits, developer_roots, discover_projects, discover_projects_from,
    discover_projects_with,
};

fn temp_root(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "sweeploom-discover-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|item| item.as_nanos())
            .unwrap_or(0)
    ));
    fs::create_dir_all(&root).unwrap();
    crate::canonical_path(&root)
}

fn repo(dir: &Path) {
    fs::create_dir_all(dir.join(".git")).unwrap();
}

fn member(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("Cargo.toml"), "").unwrap();
}

/// `count` repos under `parent`, each with `members` crates below `crates/`.
fn repos_with_members(parent: &Path, count: usize, members: usize) -> Vec<PathBuf> {
    (0..count)
        .map(|index| {
            let dir = parent.join(format!("repo{index:02}"));
            repo(&dir);
            for nested in 0..members {
                member(&dir.join("crates").join(format!("m{nested}")));
            }
            dir
        })
        .collect()
}

#[test]
fn folder_of_36_repos_with_180_members_is_found_whole() {
    let root = temp_root("folder-of-repos");
    let repos = repos_with_members(&root.join("MyProjects"), 36, 5);
    let found = discover_projects(&root, 2048);
    fs::remove_dir_all(&root).ok();
    for dir in &repos {
        assert!(found.contains(dir), "{dir:?} missing");
    }
    assert_eq!(found.len(), 36 + 36 * 5, "{found:?}");
}

#[test]
fn folder_of_repos_is_found_through_a_parent_root_too() {
    let root = temp_root("parent-root");
    let github = root.join("Documents").join("GitHub");
    let repos = repos_with_members(&github.join("MyProjects"), 60, 0);
    repos_with_members(&github.join("other"), 3, 0);
    let found = discover_projects_from(&[github], 2048);
    fs::remove_dir_all(&root).ok();
    assert_eq!(found.len(), 63, "{found:?}");
    assert!(repos.iter().all(|dir| found.contains(dir)));
}

#[test]
fn nested_folders_of_repos_are_split_two_levels_deep() {
    let root = temp_root("two-levels");
    let org = root.join("clients").join("org");
    let repos = repos_with_members(&org, 70, 0);
    fs::create_dir_all(org.join("docs")).unwrap();
    let found = discover_projects(&root, 2048);
    fs::remove_dir_all(&root).ok();
    assert_eq!(found.len(), repos.len(), "{found:?}");
}

#[test]
fn members_of_one_project_never_count_toward_the_tree_cap() {
    let root = temp_root("members");
    let app = root.join("app");
    repo(&app);
    for index in 0..120 {
        member(&app.join("packages").join(format!("p{index:03}")));
    }
    let limits = DiscoverLimits {
        projects_per_tree: 5,
        ..DiscoverLimits::review()
    };
    let found = discover_projects_with(
        std::slice::from_ref(&root),
        2048,
        &limits,
        &AtomicBool::new(false),
        &|_| {},
    );
    fs::remove_dir_all(&root).ok();
    assert_eq!(found.len(), 121, "{}", found.len());
}

#[test]
fn review_limits_still_cap_unrelated_projects_per_tree() {
    let root = temp_root("review-cap");
    // `group/g*/x/r` is deeper than the split looks: one tree, one budget.
    for index in 0..60 {
        member(
            &root
                .join("group")
                .join(format!("g{index:02}"))
                .join("x")
                .join("r"),
        );
    }
    let review = discover_projects(&root, 2048);
    let registry = discover_projects_with(
        std::slice::from_ref(&root),
        2048,
        &DiscoverLimits::registry(),
        &AtomicBool::new(false),
        &|_| {},
    );
    fs::remove_dir_all(&root).ok();
    assert_eq!(review.len(), 48, "{}", review.len());
    assert_eq!(registry.len(), 60, "{}", registry.len());
    let limits = DiscoverLimits::review();
    assert_eq!(
        (limits.depth, limits.dirs_per_tree, limits.projects_per_tree),
        (10, 10_000, 48)
    );
    assert_eq!(limits.dirs_total, 250_000);
}

#[test]
fn stop_flag_ends_the_walk_and_on_found_streams() {
    let root = temp_root("stop");
    repos_with_members(&root.join("many"), 20, 0);
    let one_worker = DiscoverLimits {
        workers: 1,
        ..DiscoverLimits::review()
    };
    let roots = std::slice::from_ref(&root);

    let stop = AtomicBool::new(true);
    let none = discover_projects_with(roots, 2048, &one_worker, &stop, &|_| {});
    assert!(none.is_empty(), "{none:?}");

    let stop = AtomicBool::new(false);
    let seen = Mutex::new(Vec::new());
    let first = discover_projects_with(roots, 2048, &one_worker, &stop, &|path| {
        seen.lock().unwrap().push(path.to_path_buf());
        stop.store(true, Ordering::Relaxed);
    });
    assert_eq!(first.len(), 1, "{first:?}");
    assert_eq!(*seen.lock().unwrap(), first);

    let seen = Mutex::new(Vec::new());
    let all = discover_projects_with(
        roots,
        2048,
        &DiscoverLimits::review(),
        &AtomicBool::new(false),
        &|path| seen.lock().unwrap().push(path.to_path_buf()),
    );
    fs::remove_dir_all(&root).ok();
    let mut streamed = seen.into_inner().unwrap();
    streamed.sort();
    assert_eq!(all.len(), 20);
    assert_eq!(streamed, all);
}

#[test]
fn developer_roots_include_folders_of_repos() {
    let home = temp_root("home");
    repos_with_members(&home.join("clients"), 3, 0);
    fs::create_dir_all(home.join("notes").join("a")).unwrap();
    repos_with_members(&home.join("Documents").join("Work"), 2, 0);
    fs::create_dir_all(home.join("Documents").join("GitHub")).unwrap();
    fs::create_dir_all(home.join("Documents").join("Letters")).unwrap();
    let roots = developer_roots(&home);
    fs::remove_dir_all(&home).ok();
    assert!(roots.contains(&home.join("clients")), "{roots:?}");
    assert!(roots.contains(&home.join("Documents").join("Work")));
    assert!(!roots.contains(&home.join("notes")));
    assert!(!roots.contains(&home.join("Documents").join("Letters")));
    assert!(!roots.contains(&home.join("Documents")));
}
