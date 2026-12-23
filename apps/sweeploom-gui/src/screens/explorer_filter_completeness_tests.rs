use std::path::PathBuf;

use sweeploom_storage::InventoryReport;

use super::{Filter, build, home, node, report};

/// `/h` with one project `/h/dev` that has a `target` folder: nothing dropped, nothing open.
fn small() -> InventoryReport {
    let mut report = report();
    report.tree = node(
        "/h",
        300,
        vec![node(
            "/h/dev",
            300,
            vec![node(
                "/h/dev/target",
                200,
                vec![node("/h/dev/target/debug", 1, vec![])],
            )],
        )],
    );
    report.projects = vec![PathBuf::from("/h/dev")];
    report
}

fn complete(report: &InventoryReport, filter: Filter) -> bool {
    build(report, &home()).totals[&filter].1
}

#[test]
fn a_tree_that_dropped_nothing_gives_complete_totals() {
    let report = small();
    assert!(complete(&report, Filter::BuildOutput));
    assert!(complete(&report, Filter::Projects));
}

#[test]
fn a_project_that_lost_sub_folders_makes_build_output_a_lower_bound() {
    let mut report = small();
    // 150 sub-folders counted, one kept: the scan keeps the 64 largest per folder.
    report.tree.children[0].directories = 150;
    assert!(!complete(&report, Filter::BuildOutput));
    assert!(complete(&report, Filter::Projects), "projects sit above it");
}

#[test]
fn a_folder_outside_projects_that_lost_sub_folders_opens_every_walked_filter() {
    let mut report = small();
    report.tree.directories = 150;
    for filter in [Filter::BuildOutput, Filter::Projects] {
        assert!(!complete(&report, filter), "{filter:?}");
    }
}

#[test]
fn a_project_the_tree_does_not_list_opens_projects_and_build_output() {
    let mut report = small();
    report.projects.push(PathBuf::from("/h/gone"));
    assert!(!complete(&report, Filter::Projects));
    assert!(!complete(&report, Filter::BuildOutput));
}

#[test]
fn an_unfinished_match_makes_its_filter_a_lower_bound() {
    let mut report = small();
    report.tree.children[0].children[0].incomplete = true;
    assert!(!complete(&report, Filter::BuildOutput));
}

#[test]
fn folders_below_the_depth_limit_that_hold_sub_folders_are_open() {
    let mut report = small();
    let deep = "/h/a/b/c/d/e/f/g/h/i";
    let mut leaf = node(deep, 5, vec![]);
    leaf.directories = 2;
    report.tree.children.push(node(
        "/h/a",
        5,
        vec![node(
            "/h/a/b",
            5,
            vec![node(
                "/h/a/b/c",
                5,
                vec![node(
                    "/h/a/b/c/d",
                    5,
                    vec![node(
                        "/h/a/b/c/d/e",
                        5,
                        vec![node(
                            "/h/a/b/c/d/e/f",
                            5,
                            vec![node(
                                "/h/a/b/c/d/e/f/g",
                                5,
                                vec![node("/h/a/b/c/d/e/f/g/h", 5, vec![leaf])],
                            )],
                        )],
                    )],
                )],
            )],
        )],
    ));
    report.tree.directories = 2;
    assert!(!complete(&report, Filter::BuildOutput));
}
