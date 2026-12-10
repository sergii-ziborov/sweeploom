//! Settings header tabs. The layout package fills the pages in.

use crate::app::SweepLoomApp;
use crate::icons::{Glyph, TabGlyph};
use crate::top_tabs::{SettingsView, TabKey, TopTab};

fn tab(view: SettingsView, glyph: Glyph, label: &'static str) -> TopTab {
    TopTab::plain(TabKey::Settings(view), glyph, label, label)
}

/// Appearance, Background, Quick fill, About.
pub(crate) fn top_tabs(app: &SweepLoomApp) -> (Vec<TopTab>, TabKey) {
    let tabs = vec![
        tab(SettingsView::Appearance, Glyph::Settings, "Appearance"),
        tab(
            SettingsView::Background,
            Glyph::Tab(TabGlyph::Pause),
            "Background",
        ),
        tab(
            SettingsView::QuickFill,
            Glyph::Tab(TabGlyph::Prompt),
            "Quick fill",
        ),
        tab(SettingsView::About, Glyph::Tab(TabGlyph::Info), "About"),
    ];
    (tabs, TabKey::Settings(app.settings_view))
}

/// Switch the Settings tab.
pub(crate) fn pick_tab(app: &mut SweepLoomApp, view: SettingsView) {
    app.settings_view = view;
}
