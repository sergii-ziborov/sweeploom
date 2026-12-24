//! Visible browser pages and OS process presentations.

use crate::app::SweepLoomApp;
use crate::icons::{Glyph, TabGlyph};
use crate::top_tabs::{Badge, BadgeKind, TabKey, TopTab};
use sweeploom_tabs::Request;

use super::browser_pages::{self, title_request};
use super::browser_state::{BrowserPane, ProcessView};
use super::browser_tabs;
use super::browser_trees;

/// Header tabs: visible pages and individual processes.
pub(crate) fn top_tabs(app: &SweepLoomApp) -> (Vec<TopTab>, TabKey) {
    let tab = |pane: BrowserPane, glyph: TabGlyph, label: &'static str, long: &'static str| {
        TopTab::plain(TabKey::Browser(pane), Glyph::Tab(glyph), label, long)
    };
    let mut pages = tab(
        BrowserPane::Pages,
        TabGlyph::TabPair,
        "Pages",
        "Visible browser pages",
    );
    let mut processes = tab(
        BrowserPane::Processes,
        TabGlyph::Tree,
        "Processes",
        "Browser processes",
    );
    pages.badge = app
        .browser
        .titles
        .latest()
        .map(|titles| titles.tabs.len())
        .and_then(count_badge);
    processes.badge = app.snapshot.as_ref().and_then(|snapshot| {
        count_badge(
            snapshot
                .processes
                .iter()
                .filter(|process| sweeploom_core::browser_identity(process).is_some())
                .count(),
        )
    });
    for tab in [&mut pages, &mut processes] {
        if let Some(badge) = &tab.badge {
            tab.tip = format!("{} · {}", tab.long, badge.text);
        }
    }
    (vec![pages, processes], TabKey::Browser(app.browser.pane))
}

fn count_badge(count: usize) -> Option<Badge> {
    (count > 0).then(|| Badge {
        text: count.to_string(),
        kind: BadgeKind::Count,
    })
}

/// Switch the Browser pane without discarding cached page titles.
pub(crate) fn pick_tab(app: &mut SweepLoomApp, pane: BrowserPane) {
    app.browser.pane = pane;
}

pub fn ui_browser(app: &mut SweepLoomApp, ui: &mut eframe::egui::Ui) {
    if sweeploom_tabs::support().windows {
        let request = app
            .snapshot
            .as_ref()
            .map_or_else(Request::default, |snapshot| {
                title_request(&snapshot.processes)
            });
        if let Some(delay) = app.browser.titles.want(ui.ctx(), request) {
            ui.ctx().request_repaint_after(delay);
        }
    }
    match app.browser.pane {
        BrowserPane::Pages => browser_pages::draw(app, ui),
        BrowserPane::Processes => {
            crate::widgets::segmented(
                ui,
                &mut app.browser.process_view,
                &[(ProcessView::Tree, "Tree"), (ProcessView::Flat, "Flat")],
            );
            ui.add_space(crate::theme::SM);
            match app.browser.process_view {
                ProcessView::Tree => browser_trees::draw(app, ui),
                ProcessView::Flat => browser_tabs::draw(app, ui),
            }
        }
    }
}
