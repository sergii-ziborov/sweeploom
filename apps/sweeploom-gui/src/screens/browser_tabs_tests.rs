use super::*;
use std::{path::PathBuf, time::Duration};
use sweeploom_browser::{CompanionTabs, StoredCompanion, TabSnapshot};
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

fn companion(title: &str, url: &str) -> StoredCompanion {
    StoredCompanion {
        written_unix_ms: 1_000,
        tabs: CompanionTabs {
            tabs: vec![TabSnapshot {
                tab_id: 7,
                window_id: 3,
                title: title.into(),
                url: url.into(),
                last_accessed_ms: None,
                pinned: true,
                audible: false,
                discarded: false,
                incognito: false,
            }],
            active_tab_id: Some(7),
        },
        instance_id: "edge".into(),
        epoch: 1,
    }
}

#[test]
fn tabs_open_on_real_pages_instead_of_the_process_table() {
    assert_eq!(
        crate::screens::BrowserUi::default().tab_view,
        super::super::browser_state::BrowserTabsView::OpenTabs
    );
}

#[test]
fn only_main_browser_processes_are_asked_for_window_tab_titles() {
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
    assert_eq!(main.page, titles().windows[0].title);
    assert_eq!(renderer.page, "No address exposed");
    assert!(!renderer.linked);
}

#[test]
fn a_fresh_companion_enriches_only_an_unambiguous_public_title() {
    let snapshot = companion("Project documentation", "https://example.com/docs");
    let found = companion_tab("Project documentation", Some(&snapshot), 2_000).unwrap();
    assert_eq!(found.url, "https://example.com/docs");
    assert!(found.pinned);
    assert!(companion_tab("Different title", Some(&snapshot), 2_000).is_none());
    assert!(
        companion_tab(
            "Project documentation",
            Some(&snapshot),
            2_000 + sweeploom_browser::FRESH_MS + 1
        )
        .is_none()
    );
}

#[test]
fn duplicate_companion_titles_never_guess_an_address() {
    let mut snapshot = companion("Same title", "https://one.example");
    let mut second = snapshot.tabs.tabs[0].clone();
    second.tab_id = 8;
    second.url = "https://two.example".into();
    snapshot.tabs.tabs.push(second);
    assert!(companion_tab("Same title", Some(&snapshot), 2_000).is_none());
}

#[test]
fn private_companion_tabs_are_never_shown() {
    let mut snapshot = companion("Private page", "https://private.example");
    snapshot.tabs.tabs[0].incognito = true;
    assert!(companion_tab("Private page", Some(&snapshot), 2_000).is_none());
    assert!(public_companion_tabs(&snapshot, 2_000).is_empty());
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
    assert_eq!(title_request(&[edge]).tab_pids, vec![10]);
}
