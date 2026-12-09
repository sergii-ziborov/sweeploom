//! Browser process trees, task-manager rows, and the Later shelf.

use crate::app::SweepLoomApp;
use crate::icons::Glyph;
use crate::top_tabs::{TabKey, TopTab};
use crate::widgets::{self, page_title};

use super::browser_later;
use super::browser_state::BrowserPane;
use super::browser_tabs;
use super::browser_trees;

/// Header tabs: process trees, tabs and the Later shelf.
pub(crate) fn top_tabs(app: &SweepLoomApp) -> (Vec<TopTab>, TabKey) {
    let tab = |pane: BrowserPane, glyph: Glyph, label: &'static str| {
        TopTab::plain(TabKey::Browser(pane), glyph, label, label)
    };
    let tabs = vec![
        tab(BrowserPane::Trees, Glyph::Browser, "Process trees"),
        tab(BrowserPane::Tabs, Glyph::Cpu, "Tabs"),
        tab(BrowserPane::Later, Glyph::History, "Later"),
    ];
    (tabs, TabKey::Browser(app.browser.pane))
}

/// Switch the Browser pane.
pub(crate) fn pick_tab(app: &mut SweepLoomApp, pane: BrowserPane) {
    app.browser.pane = pane;
}

pub fn ui_browser(app: &mut SweepLoomApp, ui: &mut eframe::egui::Ui) {
    page_title(
        ui,
        "Browser",
        "Process trees group a browser. Tabs is one process per row: the address when the OS has it, sockets, and close.",
    );
    let mut pane = app.browser.pane;
    if widgets::tabs(
        ui,
        &mut pane,
        &[
            (BrowserPane::Trees, "Process trees".to_owned()),
            (BrowserPane::Tabs, "Tabs".to_owned()),
            (BrowserPane::Later, "Later".to_owned()),
        ],
    ) {
        app.browser.pane = pane;
    }
    match app.browser.pane {
        BrowserPane::Trees => browser_trees::draw(app, ui),
        BrowserPane::Tabs => browser_tabs::draw(app, ui),
        BrowserPane::Later => browser_later::draw(app, ui),
    }
}
