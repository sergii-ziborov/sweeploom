//! Cleanup header tabs. A child of `native_cleanup`, so it reads the private state.
#![allow(dead_code)]

use super::{Focus, NativeCleanup, Pane};
use crate::app::SweepLoomApp;
use crate::icons::Glyph;
use crate::top_tabs::{CleanupTab, TabKey, TopTab};

fn current(state: &NativeCleanup) -> CleanupTab {
    match state.focus {
        Focus::Output => CleanupTab::Output,
        Focus::Projects => CleanupTab::Projects,
        Focus::Source => CleanupTab::Source(state.pane),
    }
}

/// Output, Projects, one tab per visible source, then Explorer.
pub(crate) fn top_tabs(app: &SweepLoomApp) -> (Vec<TopTab>, TabKey) {
    let tab = |key: CleanupTab, glyph: Glyph, label: &'static str| {
        TopTab::plain(TabKey::Cleanup(key), glyph, label, label)
    };
    let mut tabs = vec![
        tab(CleanupTab::Output, Glyph::Review, "Output"),
        tab(CleanupTab::Projects, Glyph::Projects, "Projects"),
    ];
    tabs.extend(
        Pane::visible()
            .iter()
            .map(|&pane| tab(CleanupTab::Source(pane), Glyph::Disk, pane.label())),
    );
    tabs.push(tab(CleanupTab::Explorer, Glyph::Explorer, "Explorer"));
    (tabs, TabKey::Cleanup(current(&app.native_cleanup)))
}

/// Switch the Cleanup sub-tab.
pub(crate) fn pick_tab(app: &mut SweepLoomApp, tab: CleanupTab) {
    match tab {
        CleanupTab::Output => app.native_cleanup.show_project(),
        CleanupTab::Projects => app.native_cleanup.show_projects(),
        CleanupTab::Source(pane) => {
            app.native_cleanup.focus = Focus::Source;
            app.native_cleanup.pane = pane;
        }
        CleanupTab::Explorer => {}
    }
    app.nav = if tab == CleanupTab::Explorer {
        crate::nav::Nav::Explorer
    } else {
        crate::nav::Nav::Cleanup
    };
}
