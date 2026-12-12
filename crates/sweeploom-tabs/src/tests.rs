use std::time::Duration;

use super::*;

#[test]
fn strip_hints_are_removed_from_tab_names() {
    assert_eq!(
        clean_tab_title("Inbox (3) - Mail - Memory usage - 120 MB"),
        "Inbox (3) - Mail"
    );
    assert_eq!(clean_tab_title("Video - Audio playing"), "Video");
    assert_eq!(clean_tab_title("  New\n tab  "), "New tab");
    assert_eq!(clean_tab_title(""), "");
}

#[test]
fn long_titles_are_cut_with_an_ellipsis() {
    let long = "x".repeat(400);
    let cut = clean_tab_title(&long);
    assert_eq!(cut.chars().count(), 160);
    assert!(cut.ends_with('\u{2026}'));
}

#[test]
fn private_windows_are_recognised_by_their_title() {
    assert!(is_private_title("Bank - Microsoft Edge [InPrivate]"));
    assert!(is_private_title("Page - Google Chrome (Incognito)"));
    assert!(is_private_title("Mozilla Firefox Private Browsing"));
    assert!(!is_private_title("Private equity news - Microsoft Edge"));
}

#[test]
fn a_window_the_browser_reports_as_private_loses_its_title() {
    let window = |pid, title: &str| OpenWindow {
        pid,
        title: title.to_owned(),
        private: false,
    };
    let mut windows = vec![
        window(1, "Bank - Google Chrome"),
        window(1, "News - Google Chrome"),
        window(2, "Bank - Google Chrome"),
        window(3, "Bank - Microsoft Edge [InPrivate]"),
    ];
    hide_private(&mut windows, &[(1, "Bank - Google Chrome".to_owned())]);
    let private: Vec<bool> = windows.iter().map(|item| item.private).collect();
    assert_eq!(private, [true, false, false, true]);
    assert_eq!(windows[0].title, "Private window");
    assert_eq!(windows[3].title, "Private window");
    assert_eq!(windows[1].title, "News - Google Chrome");
}

#[test]
fn an_empty_request_reads_nothing() {
    let titles = read(&Request::default(), Duration::from_millis(50));
    assert!(titles.windows.is_empty() && titles.tabs.is_empty());
    assert!(!titles.timed_out);
}

#[cfg(not(windows))]
#[test]
fn other_platforms_say_so_instead_of_guessing() {
    let support = support();
    assert!(!support.windows && !support.tabs);
    assert!(!support.reason.is_empty());
    let request = Request {
        window_pids: vec![1],
        tab_pids: vec![1],
    };
    assert_eq!(read(&request, Duration::from_millis(50)), Titles::default());
}

#[cfg(windows)]
#[test]
fn windows_can_read_titles_and_own_process_has_none_to_list() {
    let support = support();
    assert!(support.windows && support.tabs);
    let request = Request {
        window_pids: vec![std::process::id()],
        tab_pids: Vec::new(),
    };
    let titles = read(&request, Duration::from_millis(500));
    // A test binary owns no visible window.
    assert!(titles.windows.is_empty());
}
