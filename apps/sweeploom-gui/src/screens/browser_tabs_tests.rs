use super::super::browser_pages::{PageRow, page_rows, visible_pages};
use super::super::browser_state::{BrowserPane, PageKey};
use super::*;
use std::{path::PathBuf, time::Duration};
use sweeploom_core::{NetworkSnapshot, ProcessKey, ProcessSafetyClass};
use sweeploom_tabs::{OpenTab, OpenWindow};

fn process(pid: u32, name: &str, command: &[&str]) -> ProcessSnapshot {
    ProcessSnapshot {
        key: ProcessKey::new(pid, None),
        pid,
        parent: None,
        name: name.into(),
        exe: None,
        cwd: None,
        command: command.iter().map(|arg| (*arg).into()).collect(),
        started_at: None,
        runtime: Duration::ZERO,
        rss_bytes: 100,
        virtual_bytes: 100,
        cpu_percent: 0.0,
        accumulated_cpu_ms: 0,
        disk_read_delta: 0,
        disk_write_delta: 0,
        network: NetworkSnapshot::default(),
        project: None,
        session: None,
        safety_class: ProcessSafetyClass::Unknown,
    }
}

fn task_row_for_test(pid: u32) -> TaskRow {
    TaskRow {
        key: ProcessKey::new(pid, None),
        family: "Edge",
        role: "Renderer".into(),
        page: "—".into(),
        linked: false,
        pid,
        rss: 100,
        cpu: 0.0,
        remote: "—".into(),
    }
}

fn titles() -> Titles {
    Titles {
        windows: vec![OpenWindow {
            pid: 10,
            title: "Project documentation and 3 more pages - Microsoft Edge".into(),
            private: false,
        }],
        tabs: vec![OpenTab {
            pid: 10,
            window: 0,
            title: "Project documentation".into(),
            active: true,
        }],
        timed_out: false,
        unreadable: 0,
    }
}

#[test]
fn browser_has_real_pages_and_processes_tabs_only() {
    let app = crate::app::for_tests();
    assert_eq!(app.browser.pane, BrowserPane::Pages);
    let (tabs, selected) = crate::screens::browser_top_tabs(&app);
    let labels: Vec<_> = tabs.iter().map(|tab| tab.label).collect();
    assert_eq!(labels, ["Pages", "Processes"]);
    assert_eq!(
        selected,
        crate::top_tabs::TabKey::Browser(BrowserPane::Pages)
    );
    assert!(
        !tabs
            .iter()
            .any(|tab| tab.label == "Later" || tab.label == "Trees")
    );
}

#[test]
fn page_rows_keep_tab_strip_identity_when_flattened() {
    let groups = visible_pages(&titles());
    let rows = page_rows(&groups, &std::collections::HashSet::new());
    assert!(rows.iter().any(|row| matches!(
        row,
        PageRow::Page {
            key: PageKey {
                pid: 10,
                window: 0,
                ordinal: 0
            },
            ..
        }
    )));
}

#[test]
fn switching_browser_panes_keeps_cached_titles() {
    let mut app = crate::app::for_tests();
    app.browser.titles.pin(titles());
    crate::screens::browser_pick_tab(&mut app, BrowserPane::Processes);
    crate::screens::browser_pick_tab(&mut app, BrowserPane::Pages);
    assert_eq!(app.browser.titles.latest(), Some(&titles()));
}

#[test]
fn equal_process_metrics_use_pid_as_a_stable_tiebreaker() {
    let mut rows = vec![task_row_for_test(20), task_row_for_test(10)];
    sort_rows(&mut rows, Sort::size_desc());
    assert_eq!(rows.iter().map(|row| row.pid).collect::<Vec<_>>(), [10, 20]);
}

#[test]
fn process_screen_has_no_open_tabs_or_companion_ui() {
    let sources = [
        include_str!("browser_tabs.rs"),
        include_str!("session_tabs.rs"),
        include_str!("../top_tabs_help.rs"),
        include_str!("overview_list.rs"),
        include_str!("../edition.rs"),
    ];
    for source in sources {
        assert!(!source.contains("Open tabs"));
        assert!(!source.contains("companion"));
    }
    assert!(!sources[0].contains("BrowserTabsView"));
}

#[test]
fn process_screen_reads_window_titles_and_tab_strips_for_main_processes_only() {
    let processes = [
        process(10, "msedge.exe", &["msedge.exe"]),
        process(11, "msedge.exe", &["msedge.exe", "--type=renderer"]),
        process(20, "firefox.exe", &["firefox.exe"]),
    ];
    let request = title_request(&processes);
    assert_eq!(request.window_pids, vec![10, 20]);
    assert_eq!(request.tab_pids, vec![10, 20]);
}

#[test]
fn a_window_title_is_not_attributed_to_a_renderer() {
    let processes = [
        process(10, "msedge.exe", &["msedge.exe"]),
        process(11, "msedge.exe", &["msedge.exe", "--type=renderer"]),
    ];
    let rows = collect(&processes, Some(&titles()));
    let main = rows.iter().find(|row| row.pid == 10).unwrap();
    let renderer = rows.iter().find(|row| row.pid == 11).unwrap();
    assert_eq!(main.page, "Project documentation");
    assert!(!main.linked);
    assert_eq!(renderer.page, "—");
    assert!(!renderer.linked);
}

#[test]
fn visible_page_titles_are_grouped_by_browser_window() {
    let groups = visible_pages(&titles());
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].window_title, titles().windows[0].title);
    assert_eq!(groups[0].pages, titles().tabs);
    assert!(groups[0].pages[0].active);
}

#[test]
fn page_groups_keep_window_titles_with_their_own_browser_process() {
    let mut titles = titles();
    titles.windows.push(OpenWindow {
        pid: 20,
        title: "Second browser window".into(),
        private: false,
    });
    titles.tabs.push(OpenTab {
        pid: 20,
        window: 1,
        title: "Second browser page".into(),
        active: true,
    });
    let groups = visible_pages(&titles);
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[1].window_title, "Second browser window");
    assert_eq!(groups[1].pages[0].title, "Second browser page");
}

#[test]
fn a_worker_uses_its_real_role_and_command_line_address() {
    let processes = [process(
        11,
        "msedge.exe",
        &[
            "msedge.exe",
            "--type=dedicated-worker",
            "https://example.com/worker.js",
        ],
    )];
    let rows = collect(&processes, None);
    assert_eq!(rows[0].role, "Dedicated Worker");
    assert_eq!(rows[0].page, "https://example.com/worker.js");
    assert!(rows[0].linked);
}

#[test]
fn remote_moves_to_process_details_when_the_table_is_narrow() {
    assert!(show_remote_column(900.0));
    assert!(!show_remote_column(620.0));
}

#[test]
fn executable_paths_remain_valid_browser_evidence() {
    let mut edge = process(10, "", &[]);
    edge.exe = Some(PathBuf::from(
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
    ));
    let request = title_request(&[edge]);
    assert_eq!(request.window_pids, vec![10]);
    assert_eq!(request.tab_pids, vec![10]);
}
