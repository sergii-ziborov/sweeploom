//! Vault header tabs: Items, Drive Sync, Pins.

use crate::app::SweepLoomApp;
use crate::icons::{Glyph, TabGlyph, VaultGlyph};
use crate::top_tabs::{TabKey, TopTab, VaultView};

/// Tabs of the Vault screen and the selected one. Drive Sync is hidden in the Mac App Store edition.
pub(crate) fn vault_top_tabs(app: &SweepLoomApp) -> (Vec<TopTab>, TabKey) {
    let tab = |view, glyph, label: &'static str, long: &'static str| {
        TopTab::plain(TabKey::Vault(view), glyph, label, long)
    };
    let mut tabs = vec![tab(
        VaultView::Items,
        Glyph::Vault(VaultGlyph::Key),
        "Items",
        "Vault items",
    )];
    if !crate::edition::STORE {
        tabs.push(tab(
            VaultView::Sync,
            Glyph::Vault(VaultGlyph::Drive),
            "Drive Sync",
            "Drive Sync and key drives",
        ));
    }
    tabs.push(tab(
        VaultView::Pins,
        Glyph::Tab(TabGlyph::Bookmark),
        "Pins",
        "Pinned repository files",
    ));
    let shown = if crate::edition::STORE && app.vault_view == VaultView::Sync {
        VaultView::Items
    } else {
        app.vault_view
    };
    (tabs, TabKey::Vault(shown))
}

/// Switch the Vault tab.
pub(crate) fn vault_pick_tab(app: &mut SweepLoomApp, view: VaultView) {
    app.vault_view = view;
}
