//! Settings header tabs: Appearance, Background, Quick fill, Vault, Drive Sync, About.

use crate::app::SweepLoomApp;
use crate::icons::{Glyph, TabGlyph, VaultGlyph};
use crate::top_tabs::{SettingsView, TabKey, TopTab};

fn tab(view: SettingsView, glyph: Glyph, label: &'static str) -> TopTab {
    TopTab::plain(TabKey::Settings(view), glyph, label, label)
}

/// The six tabs. Drive Sync is hidden in the Mac App Store edition, and its name is never
/// shortened to "Drives" (that clashes with Disks › Drives).
pub(crate) fn top_tabs(app: &SweepLoomApp) -> (Vec<TopTab>, TabKey) {
    let mut tabs = vec![
        tab(SettingsView::Appearance, Glyph::Settings, "Appearance"),
        tab(
            SettingsView::Background,
            Glyph::Tab(TabGlyph::Antenna),
            "Background",
        ),
        tab(
            SettingsView::QuickFill,
            Glyph::Tab(TabGlyph::Prompt),
            "Quick fill",
        ),
        tab(SettingsView::Vault, Glyph::Tab(TabGlyph::Lock), "Vault"),
    ];
    if !crate::edition::STORE {
        tabs.push(tab(
            SettingsView::DriveSync,
            Glyph::Vault(VaultGlyph::Drive),
            "Drive Sync",
        ));
    }
    tabs.push(tab(
        SettingsView::About,
        Glyph::Tab(TabGlyph::Info),
        "About",
    ));
    (tabs, TabKey::Settings(shown(app.settings_view)))
}

/// The tab to draw: the Mac App Store edition has no Drive Sync.
pub(crate) fn shown(view: SettingsView) -> SettingsView {
    if crate::edition::STORE && view == SettingsView::DriveSync {
        SettingsView::Appearance
    } else {
        view
    }
}

/// Switch the Settings tab.
pub(crate) fn pick_tab(app: &mut SweepLoomApp, view: SettingsView) {
    app.settings_view = shown(view);
}
