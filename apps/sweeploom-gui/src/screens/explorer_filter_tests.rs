use std::path::{Path, PathBuf};

use sweeploom_storage::{DirectoryNode, InventoryReport, PathCategory, classify_path_component};

use super::*;

fn node(path: &str, bytes: u64, children: Vec<DirectoryNode>) -> DirectoryNode {
    let name = path.rsplit('/').next().unwrap_or("");
    DirectoryNode {
        path: PathBuf::from(path),
        logical_bytes: bytes,
        allocated_bytes: Some(bytes),
        files: 1,
        directories: children.iter().filter(|child| !child.is_file).count() as u64,
        newest_mtime: None,
        newest_source_mtime: None,
        newest_generated_mtime: None,
        category: classify_path_component(name),
        children,
        is_file: false,
        incomplete: false,
    }
}

fn file(path: &str, bytes: u64) -> DirectoryNode {
    let mut leaf = node(path, bytes, Vec::new());
    leaf.is_file = true;
    leaf
}

/// A flattened folder: it has sub-folders the tree no longer lists.
fn flat(path: &str, bytes: u64) -> DirectoryNode {
    let mut leaf = node(path, bytes, Vec::new());
    leaf.directories = 3;
    leaf
}

fn home() -> PathBuf {
    PathBuf::from("/h")
}

fn report() -> InventoryReport {
    let tree = node(
        "/h",
        2_000,
        vec![
            node("/h/.npm", 100, vec![node("/h/.npm/_cacache", 100, vec![])]),
            flat("/h/.gradle", 50),
            node(
                "/h/.lmstudio",
                300,
                vec![node("/h/.lmstudio/models", 300, vec![])],
            ),
            node("/h/.m2", 40, vec![node("/h/.m2/repository", 40, vec![])]),
            node(
                "/h/.cache",
                20,
                vec![
                    node("/h/.cache/pip", 10, vec![]),
                    node("/h/.cache/foo", 7, vec![]),
                ],
            ),
            node(
                "/h/dev",
                300,
                vec![
                    node(
                        "/h/dev/target",
                        200,
                        vec![node("/h/dev/target/debug", 150, vec![])],
                    ),
                    node("/h/dev/node_modules", 80, vec![]),
                    node(
                        "/h/dev/inner",
                        15,
                        vec![node("/h/dev/inner/dist", 9, vec![])],
                    ),
                ],
            ),
            node(
                "/h/work",
                400,
                vec![node(
                    "/h/work/app",
                    400,
                    vec![node("/h/work/app/build", 390, vec![])],
                )],
            ),
            node(
                "/h/other",
                60,
                vec![
                    node("/h/other/build", 55, vec![]),
                    file("/h/other/disk.iso", 5),
                ],
            ),
            node(
                "/h/Downloads",
                70,
                vec![
                    file("/h/Downloads/a.zip", 60),
                    file("/h/Downloads/b.msi", 10),
                ],
            ),
        ],
    );
    InventoryReport {
        root: PathBuf::from("/h"),
        tree,
        projects: ["/h/dev", "/h/dev/inner", "/h/work/app"]
            .map(PathBuf::from)
            .to_vec(),
        project_bytes: Vec::new(),
        project_disk_bytes: Vec::new(),
        entries: 0,
        errors: 0,
        capped: false,
        project_facts: Vec::new(),
        projects_truncated: false,
        walked: Vec::new(),
        git_roots: vec![PathBuf::from("/h/dev")],
        unread: Vec::new(),
    }
}

fn paths(index: &FilterIndex, filter: Filter) -> Vec<String> {
    index
        .matches
        .get(&filter)
        .map(|list| {
            list.iter()
                .map(|item| item.path.to_string_lossy().replace('\\', "/"))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn build_output_is_generated_and_dependency_folders_inside_projects_only() {
    let index = build(&report(), &home());
    assert_eq!(
        paths(&index, Filter::BuildOutput),
        [
            "/h/dev/inner/dist",
            "/h/dev/node_modules",
            "/h/dev/target",
            "/h/work/app/build"
        ]
    );
    assert!(!paths(&index, Filter::BuildOutput).contains(&"/h/other/build".to_owned()));
    assert_eq!(index.totals[&Filter::BuildOutput].0, 9 + 80 + 200 + 390);
}

#[test]
fn projects_keep_the_outermost_folder_only() {
    let index = build(&report(), &home());
    assert_eq!(paths(&index, Filter::Projects), ["/h/dev", "/h/work/app"]);
}

#[test]
fn a_package_rule_finds_its_exact_node_and_a_flattened_one_is_not_guessed() {
    let index = build(&report(), &home());
    let packages = paths(&index, Filter::Packages);
    assert!(packages.contains(&"/h/.npm/_cacache".to_owned()));
    assert!(packages.contains(&"/h/.cache/pip".to_owned()));
    assert!(!packages.iter().any(|path| path.contains(".gradle")));
    assert!(
        index
            .not_split
            .iter()
            .any(|(label, at)| label.starts_with("Gradle") && at.ends_with(".gradle"))
    );
    let (bytes, complete) = index.totals[&Filter::Packages];
    assert_eq!(bytes, 110);
    assert!(!complete, "a missing part makes the total a lower bound");
    let note = index.footnote(Filter::Packages, &home()).unwrap();
    assert!(
        note.starts_with("Not split out in this scan: Gradle"),
        "{note}"
    );
    assert!(index.footnote(Filter::AiModels, &home()).is_none());
    assert!(index.totals[&Filter::AiModels].1);
}

#[test]
fn ai_models_and_data_rules_have_their_own_filters() {
    let index = build(&report(), &home());
    assert_eq!(paths(&index, Filter::AiModels), ["/h/.lmstudio/models"]);
    let archives = paths(&index, Filter::Archives);
    assert!(archives.contains(&"/h/.m2/repository".to_owned()));
}

#[test]
fn archives_take_disk_images_outside_projects_and_the_downloads_folder_once() {
    let index = build(&report(), &home());
    let archives = paths(&index, Filter::Archives);
    assert!(archives.contains(&"/h/other/disk.iso".to_owned()));
    assert!(archives.contains(&"/h/Downloads".to_owned()));
    assert!(
        !archives.iter().any(|path| path.ends_with("a.zip")),
        "inside Downloads already"
    );
}

#[test]
fn caches_leave_out_projects_and_what_a_rule_claimed() {
    let index = build(&report(), &home());
    let caches = paths(&index, Filter::Caches);
    assert_eq!(
        caches,
        ["/h/.cache/foo"],
        "pip is a package cache, build dirs are not caches"
    );
    assert!(!caches.iter().any(|path| path.starts_with("/h/dev")));
}

#[test]
fn totals_are_the_sum_of_the_matches() {
    let index = build(&report(), &home());
    for (filter, list) in &index.matches {
        let sum: u64 = list.iter().map(|item| item.bytes).sum();
        assert_eq!(index.totals[filter].0, sum, "{filter:?}");
    }
}

#[test]
fn the_kind_column_names_what_the_scan_knows_and_leaves_the_rest_empty() {
    let report = report();
    let index = build(&report, &home());
    let ctx = index.ctx(&report);
    let kind = |path: &str| {
        let found = report.node(Path::new(path)).unwrap();
        kind_label(found, &ctx)
    };
    assert_eq!(kind("/h/dev"), "Project · Git");
    assert_eq!(kind("/h/work/app"), "Project");
    assert_eq!(kind("/h/dev/target"), "Build output");
    assert_eq!(kind("/h/dev/node_modules"), "Dependencies");
    assert_eq!(kind("/h/work"), "Contains 1 project");
    assert_eq!(
        kind("/h/.npm/_cacache"),
        "Package cache · npm download cache"
    );
    assert_eq!(kind("/h/.lmstudio/models"), "AI models · LM Studio models");
    assert_eq!(kind("/h/other/disk.iso"), "Archive");
    assert_eq!(kind("/h/.cache/foo"), "Cache");
    assert_eq!(kind("/h/.lmstudio"), "");
    assert_eq!(kind("/h"), "Contains 3 projects");
}

#[test]
fn a_capped_scan_makes_every_total_a_lower_bound() {
    let mut capped = report();
    capped.capped = true;
    let index = build(&capped, &home());
    assert!(index.totals.values().all(|(_, complete)| !complete));
}

#[test]
fn a_tool_chip_shows_its_disk_folders_from_the_scan() {
    let index = build(&report(), &home());
    // The fixture has none of Docker's or Xcode's folders, so those chips are empty here.
    assert!(paths(&index, Filter::Tool(crate::native_cleanup::Pane::Docker)).is_empty());
    assert_eq!(PathCategory::Cache, classify_path_component(".cache"));
}

#[path = "explorer_filter_completeness_tests.rs"]
mod completeness_tests;
