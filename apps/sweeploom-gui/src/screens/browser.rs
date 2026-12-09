//! Browser process trees, task-manager rows, and the Later shelf.

use crate::app::SweepLoomApp;
use crate::icons::{Glyph, TabGlyph};
use crate::top_tabs::{Badge, BadgeKind, TabKey, TopTab};

use super::browser_later;
use super::browser_state::BrowserPane;
use super::browser_tabs;
use super::browser_trees;

/// Header tabs: process trees, tabs and the Later shelf.
pub(crate) fn top_tabs(app: &SweepLoomApp) -> (Vec<TopTab>, TabKey) {
    let tab = |pane: BrowserPane, glyph: TabGlyph, label: &'static str, long: &'static str| {
        TopTab::plain(TabKey::Browser(pane), Glyph::Tab(glyph), label, long)
    };
    let mut trees = tab(BrowserPane::Trees, TabGlyph::Tree, "Trees", "Process trees");
    let mut tabs = tab(BrowserPane::Tabs, TabGlyph::TabPair, "Tabs", "Tabs");
    let mut later = tab(BrowserPane::Later, TabGlyph::Bookmark, "Later", "Later");
    tabs.badge = count_badge(browser_process_count(app));
    later.badge = count_badge(app.browser.later_count);
    for tab in [&mut trees, &mut tabs, &mut later] {
        if let Some(badge) = &tab.badge {
            tab.tip = format!("{} · {}", tab.long, badge.text);
        }
    }
    (vec![trees, tabs, later], TabKey::Browser(app.browser.pane))
}

fn browser_process_count(app: &SweepLoomApp) -> usize {
    app.snapshot.as_ref().map_or(0, |snapshot| {
        (snapshot.processes.iter())
            .filter(|process| sweeploom_core::browser_identity(process).is_some())
            .count()
    })
}

fn count_badge(count: usize) -> Option<Badge> {
    (count > 0).then(|| Badge {
        text: count.to_string(),
        kind: BadgeKind::Count,
    })
}

/// Switch the Browser pane.
pub(crate) fn pick_tab(app: &mut SweepLoomApp, pane: BrowserPane) {
    app.browser.pane = pane;
}

pub fn ui_browser(app: &mut SweepLoomApp, ui: &mut eframe::egui::Ui) {
    match app.browser.pane {
        BrowserPane::Trees => browser_trees::draw(app, ui),
        BrowserPane::Tabs => browser_tabs::draw(app, ui),
        BrowserPane::Later => browser_later::draw(app, ui),
    }
}
