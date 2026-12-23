use std::collections::HashSet;

use crate::sort::Sort;
use sweeploom_core::SessionKind;

use super::session_rows::{GroupRow, Line, SessionRow, table_lines};

fn row(title: &str, rss: u64, index: usize) -> SessionRow {
    SessionRow {
        index,
        title: title.to_owned(),
        group_key: title.to_owned(),
        subtitle: String::new(),
        node_procs: 0,
        status_detail: String::new(),
        source_tip: String::new(),
        kind: SessionKind::GenericApp,
        rss,
        cpu: 1.0,
        disk: Some((100.0, 20.0)),
        network: Some((50.0, 10.0)),
        gpu: Some(2.0),
        procs: 2,
        status: "Active now".to_owned(),
        project: "Unknown".to_owned(),
        memory_hold: String::new(),
        memory_tip: String::new(),
        icon: None,
    }
}

fn group_row(line: &Line) -> &GroupRow {
    let Line::Group(group) = line else {
        panic!("expected a group row");
    };
    group
}

#[test]
fn two_cursors_collapse_to_one_group() {
    let rows = [
        row("Cursor", 100, 0),
        row("Cursor", 40, 1),
        row("Github", 10, 2),
    ];
    let lines = table_lines(&rows, Sort::size_desc(), &HashSet::new());
    assert_eq!(lines.len(), 2);
    let group = group_row(&lines[0]);
    assert_eq!(group.title, "Cursor");
    assert_eq!(group.count, 2);
    assert_eq!(group.rss, 140);
    assert!(!group.expanded);
    assert!(matches!(
        &lines[1],
        Line::Session {
            index: 2,
            nested: false,
            ..
        }
    ));
}

#[test]
fn expanding_a_group_shows_members() {
    let rows = [row("Cursor", 100, 0), row("Cursor", 40, 1)];
    let open = HashSet::from(["Cursor".into()]);
    let lines = table_lines(&rows, Sort::size_desc(), &open);
    assert_eq!(lines.len(), 3);
    assert!(group_row(&lines[0]).expanded);
    assert!(matches!(&lines[1], Line::Session { nested: true, .. }));
    assert!(matches!(&lines[2], Line::Session { nested: true, .. }));
}

#[test]
fn distinct_node_scripts_do_not_merge_by_the_same_display_name() {
    let mut first = row("Node · server.js", 100, 0);
    first.group_key = "script-a".into();
    first.node_procs = 1;
    let mut second = row("Node · server.js", 40, 1);
    second.group_key = "script-b".into();
    second.node_procs = 1;
    let lines = table_lines(&[first, second], Sort::size_desc(), &HashSet::new());
    assert_eq!(lines.len(), 2);
    assert!(
        lines
            .iter()
            .all(|line| matches!(line, Line::Session { .. }))
    );
}

#[test]
fn counts_distinguish_launches_all_members_and_node_executables() {
    let mut first = row("Cursor agent", 100, 0);
    first.procs = 5;
    first.node_procs = 1;
    let mut second = row("Cursor agent", 40, 1);
    second.procs = 4;
    second.node_procs = 1;
    let lines = table_lines(&[first, second], Sort::size_desc(), &HashSet::new());
    let group = group_row(&lines[0]);
    assert_eq!(group.count, 2);
    assert_eq!(group.procs, 9);
    assert_eq!(group.node_procs, 2);
}

#[test]
fn groups_sum_resource_rates_but_keep_unknown_values_unknown() {
    let mut first = row("Cursor", 100, 0);
    first.disk = Some((100.0, 20.0));
    first.network = Some((50.0, 10.0));
    first.gpu = Some(2.0);
    let mut second = row("Cursor", 40, 1);
    second.disk = Some((25.0, 5.0));
    second.network = Some((10.0, 2.0));
    second.gpu = Some(3.0);
    let lines = table_lines(&[first.clone(), second], Sort::size_desc(), &HashSet::new());
    let group = group_row(&lines[0]);
    assert_eq!(group.disk, Some((125.0, 25.0)));
    assert_eq!(group.network, Some((60.0, 12.0)));
    assert!(
        group
            .gpu
            .is_some_and(|gpu| (gpu - 5.0).abs() < f32::EPSILON)
    );

    first.disk = None;
    let lines = table_lines(
        &[first, row("Cursor", 40, 1)],
        Sort::size_desc(),
        &HashSet::new(),
    );
    assert_eq!(group_row(&lines[0]).disk, None);
}

#[test]
fn session_names_sort_in_both_directions() {
    let rows = [row("Cursor", 100, 0), row("Node", 40, 1)];
    for (desc, expected) in [(false, 0), (true, 1)] {
        let lines = table_lines(
            &rows,
            Sort {
                col: crate::sort::Col::Name,
                desc,
            },
            &HashSet::new(),
        );
        assert!(matches!(lines[0], Line::Session { index, .. } if index == expected));
    }
}
