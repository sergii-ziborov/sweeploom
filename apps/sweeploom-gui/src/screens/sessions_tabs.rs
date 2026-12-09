//! Sessions header tabs.

use crate::app::SweepLoomApp;
use crate::icons::{Glyph, TabGlyph};
use crate::top_tabs::{Badge, BadgeKind, SessionsView, TabKey, TopTab};

fn tab(view: SessionsView, glyph: TabGlyph, label: &'static str, badge: Option<String>) -> TopTab {
    let mut tab = TopTab::plain(TabKey::Sessions(view), Glyph::Tab(glyph), label, label);
    if let Some(text) = badge {
        tab.tip = format!("{label} · {text}");
        tab.badge = Some(Badge {
            text,
            kind: BadgeKind::Count,
        });
    }
    tab
}

fn count(value: usize, prefix: &str) -> Option<String> {
    (value > 0).then(|| format!("{prefix}{value}"))
}

/// Dev sessions, all apps, process tree. Badges: sessions, hidden apps, processes.
pub(crate) fn top_tabs(app: &SweepLoomApp) -> (Vec<TopTab>, TabKey) {
    let hidden = app.session_board.hidden;
    let processes = app
        .snapshot
        .as_ref()
        .map_or(0, |snapshot| snapshot.processes.len());
    let tabs = vec![
        tab(
            SessionsView::Dev,
            TabGlyph::Prompt,
            "Dev sessions",
            count(app.sessions.len().saturating_sub(hidden), ""),
        ),
        tab(
            SessionsView::AllApps,
            TabGlyph::Grid,
            "All apps",
            count(hidden, "+"),
        ),
        tab(
            SessionsView::Tree,
            TabGlyph::Tree,
            "Process tree",
            count(processes, ""),
        ),
    ];
    let current = match (app.group_raw, app.show_all_apps) {
        (true, _) => SessionsView::Tree,
        (false, true) => SessionsView::AllApps,
        (false, false) => SessionsView::Dev,
    };
    (tabs, TabKey::Sessions(current))
}

/// Switch the Sessions view.
pub(crate) fn pick_tab(app: &mut SweepLoomApp, view: SessionsView) {
    app.group_raw = view == SessionsView::Tree;
    app.show_all_apps = view == SessionsView::AllApps;
}
