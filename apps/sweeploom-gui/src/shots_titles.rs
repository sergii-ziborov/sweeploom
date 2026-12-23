//! Made-up window and tab titles for Browser and Inspector shots. Invented, not
//! read from the machine.

use sweeploom_browser::{CompanionTabs, StoredCompanion, TabSnapshot};
use sweeploom_tabs::{OpenTab, OpenWindow, Titles};

fn tab(window: usize, title: &str, active: bool) -> OpenTab {
    OpenTab {
        pid: 14_984,
        window,
        title: title.to_owned(),
        active,
    }
}

fn window(title: &str, private: bool) -> OpenWindow {
    OpenWindow {
        pid: 14_984,
        title: title.to_owned(),
        private,
    }
}

/// Titles for the fake Edge session: two windows and a private one.
pub(super) fn edge_titles() -> Titles {
    let tabs = [
        (0, "Pull requests \u{b7} acme/storefront", true),
        (
            0,
            "Issue 412: slow checkout on mobile \u{b7} acme/storefront",
            false,
        ),
        (0, "Rust documentation: std::sync::mpsc", false),
        (0, "Build 2291 passed \u{b7} CI dashboard", false),
        (0, "Release notes 4.2 - Acme Docs", false),
        (0, "New tab", false),
        (1, "Inbox (3) - Mail", true),
        (1, "Calendar - Week of 7 December", false),
        (1, "Team wiki: on-call handbook", false),
        (1, "Quarterly planning - Spreadsheet", false),
        (1, "Design review - Slides", false),
    ];
    Titles {
        windows: vec![
            window(
                "Pull requests \u{b7} acme/storefront and 5 more pages - Work - Microsoft Edge",
                false,
            ),
            window(
                "Inbox (3) - Mail and 4 more pages - Personal - Microsoft Edge",
                false,
            ),
            window("Private window", true),
        ],
        tabs: tabs
            .iter()
            .map(|(number, title, active)| tab(*number, title, *active))
            .collect(),
        timed_out: false,
        unreadable: 0,
    }
}

/// Fresh companion details matching the invented Edge titles in screenshot tours.
pub(super) fn edge_companion() -> StoredCompanion {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64);
    let tabs = edge_titles()
        .tabs
        .into_iter()
        .enumerate()
        .map(|(index, tab)| TabSnapshot {
            tab_id: index as i64 + 1,
            window_id: tab.window as i64 + 1,
            title: tab.title,
            url: format!("https://example.com/pages/{}", index + 1),
            last_accessed_ms: Some(now),
            pinned: index == 2,
            audible: index == 3,
            discarded: index == 4,
            incognito: false,
        })
        .collect();
    StoredCompanion {
        written_unix_ms: now,
        tabs: CompanionTabs {
            tabs,
            active_tab_id: Some(1),
        },
        instance_id: "edge-shot".into(),
        epoch: 1,
    }
}

/// Titles of the fake Edge session when the tab read ran out of time: the
/// browser's windows are withheld, the tabs of the last read stay.
pub(super) fn timed_out_titles() -> Titles {
    Titles {
        windows: Vec::new(),
        timed_out: true,
        ..edge_titles()
    }
}

/// Titles for an app that only has windows: the fake Claude or VS Code.
pub(super) fn app_titles(title: &str) -> Titles {
    Titles {
        windows: vec![window(title, false)],
        ..Titles::default()
    }
}
