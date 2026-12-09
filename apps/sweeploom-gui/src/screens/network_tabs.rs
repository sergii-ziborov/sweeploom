//! Network header tabs.
#![allow(dead_code)]

use crate::app::SweepLoomApp;
use crate::icons::Glyph;
use crate::top_tabs::{NetView, TabKey, TopTab};

/// Processes, Flows, Map, Listening.
pub(crate) fn top_tabs(app: &SweepLoomApp) -> (Vec<TopTab>, TabKey) {
    let tab = |view: NetView, glyph: Glyph, label: &'static str| {
        TopTab::plain(TabKey::Network(view), glyph, label, label)
    };
    let tabs = vec![
        tab(NetView::Processes, Glyph::Cpu, "Processes"),
        tab(NetView::Flows, Glyph::Network, "Flows"),
        tab(NetView::Map, Glyph::Overview, "Map"),
        tab(NetView::Listening, Glyph::Network, "Listening"),
    ];
    (tabs, TabKey::Network(app.net.view))
}

/// Switch the Network view.
pub(crate) fn pick_tab(app: &mut SweepLoomApp, view: NetView) {
    app.net.view = view;
}
