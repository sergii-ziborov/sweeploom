//! Sessions header tabs.
#![allow(dead_code)]

use crate::app::SweepLoomApp;
use crate::icons::Glyph;
use crate::top_tabs::{SessionsView, TabKey, TopTab};

/// Dev sessions, all apps, process tree.
pub(crate) fn top_tabs(app: &SweepLoomApp) -> (Vec<TopTab>, TabKey) {
    let tab = |view: SessionsView, glyph: Glyph, label: &'static str| {
        TopTab::plain(TabKey::Sessions(view), glyph, label, label)
    };
    let tabs = vec![
        tab(SessionsView::Dev, Glyph::Sessions, "Dev sessions"),
        tab(SessionsView::AllApps, Glyph::Overview, "All apps"),
        tab(SessionsView::Tree, Glyph::Cpu, "Process tree"),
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
