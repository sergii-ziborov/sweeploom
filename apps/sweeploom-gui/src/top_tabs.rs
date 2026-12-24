//! Header sub-tabs: what each screen declares, and how a pick routes back.
//!
//! Contract module. `chrome` calls `declare` before it paints the header; the
//! per-screen `top_tabs` and `pick_tab` functions own the state they read.

use std::borrow::Cow;

use crate::app::SweepLoomApp;
use crate::icons::Glyph;
use crate::nav::Nav;

#[path = "top_tabs_help.rs"]
mod help;
#[cfg(test)]
#[path = "top_tabs_tests.rs"]
mod tests;

/// Cleanup sub-views.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum CleanupView {
    /// Native storage, caches and project output.
    Storage,
    /// AI session stores, logs and caches.
    AiStores,
}

/// Sessions sub-views.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum SessionsView {
    /// Dev sessions.
    Dev,
    /// Every app.
    AllApps,
    /// Raw process tree.
    Tree,
}

/// Network sub-views.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub(crate) enum NetView {
    /// One row per process.
    #[default]
    Processes,
    /// One row per connection.
    Flows,
    /// Sankey map.
    Map,
    /// Every open port with its owner, exposure and actions.
    Ports,
}

/// Settings sub-views.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub(crate) enum SettingsView {
    /// Theme, size and power.
    #[default]
    Appearance,
    /// Tray, startup and Watch while hidden.
    Background,
    /// Quick fill hotkey.
    QuickFill,
    /// Locking, clipboard and secrets.
    Vault,
    /// Drive Sync and key drives.
    DriveSync,
    /// Version and edition.
    About,
}

/// Vault sub-views.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub(crate) enum VaultView {
    /// Items: the list and detail.
    #[default]
    Items,
    /// Drive Sync (hidden in the Mac App Store edition).
    Sync,
    /// Pinned repository files.
    Pins,
}

/// Identity of one header tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum TabKey {
    /// Cleanup tab.
    Cleanup(CleanupView),
    /// History tab.
    History(crate::screens::HistoryView),
    /// Sessions tab.
    Sessions(SessionsView),
    /// Network tab.
    Network(NetView),
    /// Browser tab.
    Browser(crate::screens::BrowserPane),
    /// Watch tab.
    Watch(crate::watch::WatchView),
    /// Settings tab.
    Settings(SettingsView),
    /// Disks tab.
    Disks(crate::disks::DisksView),
    /// Vault tab.
    Vault(VaultView),
}

impl TabKey {
    /// The sidebar screen a tab belongs to.
    pub(crate) const fn nav(self) -> Nav {
        match self {
            Self::Cleanup(_) => Nav::Cleanup,
            Self::History(_) => Nav::History,
            Self::Sessions(_) => Nav::Sessions,
            Self::Network(_) => Nav::Network,
            Self::Browser(_) => Nav::Browser,
            Self::Watch(_) => Nav::Watch,
            Self::Settings(_) => Nav::Settings,
            Self::Disks(_) => Nav::Disks,
            Self::Vault(_) => Nav::Vault,
        }
    }
}

/// How a badge is painted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BadgeKind {
    /// A plain count.
    Count,
    /// A byte size.
    Size,
    /// Needs attention.
    Warn,
    /// Work in progress.
    Busy,
}

/// Small count or size next to a tab label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Badge {
    /// Text shown.
    pub text: String,
    /// Paint style.
    pub kind: BadgeKind,
}

/// One tab in the header.
#[derive(Clone, Debug)]
pub(crate) struct TopTab {
    /// Identity.
    pub key: TabKey,
    /// Icon.
    pub glyph: Glyph,
    /// Short header label.
    pub label: &'static str,
    /// Tooltip and accessibility name.
    pub long: &'static str,
    /// Long name, badge and a per-tab hint.
    pub tip: String,
    /// Optional badge.
    pub badge: Option<Badge>,
}

impl TopTab {
    /// A tab without a badge whose tip is its long name.
    pub(crate) fn plain(
        key: TabKey,
        glyph: Glyph,
        label: &'static str,
        long: &'static str,
    ) -> Self {
        Self {
            key,
            glyph,
            label,
            long,
            tip: long.to_owned(),
            badge: None,
        }
    }
}

/// What the header draws for the current screen.
#[derive(Clone, Debug)]
pub(crate) struct Header {
    /// Drawn only when `tabs` is empty.
    pub title: &'static str,
    /// Screen icon.
    pub glyph: Glyph,
    /// Help text behind the `?` mark.
    pub help: Cow<'static, str>,
    /// Tabs of the screen.
    pub tabs: Vec<TopTab>,
    /// Selected tab.
    pub selected: Option<TabKey>,
}

/// Called by chrome before the header is painted. Pure and cheap: no I/O.
pub(crate) fn declare(app: &SweepLoomApp) -> Header {
    let (tabs, selected) = match app.nav {
        Nav::Cleanup | Nav::Projects | Nav::Ai => {
            let selected = if app.nav == Nav::Ai {
                CleanupView::AiStores
            } else {
                CleanupView::Storage
            };
            let tabs = vec![
                TopTab::plain(
                    TabKey::Cleanup(CleanupView::Storage),
                    Glyph::Review,
                    "Storage",
                    "Storage and project output",
                ),
                TopTab::plain(
                    TabKey::Cleanup(CleanupView::AiStores),
                    Glyph::Ai,
                    "AI stores",
                    "AI session stores, logs and caches",
                ),
            ];
            (tabs, Some(TabKey::Cleanup(selected)))
        }
        Nav::History if crate::edition::STORE => (Vec::new(), None),
        Nav::History => {
            let (tabs, key) = crate::screens::history_top_tabs(app);
            (tabs, Some(key))
        }
        // The screen is a full-edition panel there; tabs would change nothing.
        Nav::Sessions if crate::edition::STORE => (Vec::new(), None),
        Nav::Sessions => {
            let (tabs, key) = crate::screens::sessions_top_tabs(app);
            (tabs, Some(key))
        }
        Nav::Network => {
            let (tabs, key) = crate::screens::network_top_tabs(app);
            (tabs, Some(key))
        }
        Nav::Browser => {
            let (tabs, key) = crate::screens::browser_top_tabs(app);
            (tabs, Some(key))
        }
        Nav::Watch => {
            let (tabs, key) = crate::watch::top_tabs(app);
            (tabs, Some(key))
        }
        Nav::Settings => {
            let (tabs, key) = crate::screens::settings_top_tabs(app);
            (tabs, Some(key))
        }
        Nav::Disks => {
            let (tabs, key) = crate::disks::top_tabs(app);
            (tabs, Some(key))
        }
        Nav::Vault => {
            let (tabs, key) = crate::screens::vault_top_tabs(app);
            (tabs, Some(key))
        }
        _ => (Vec::new(), None),
    };
    Header {
        title: app.nav.label(),
        glyph: app.nav.glyph(),
        help: help::help(app),
        tabs,
        selected,
    }
}

/// Route a tab click to the screen that owns the state.
pub(crate) fn pick(app: &mut SweepLoomApp, key: TabKey) {
    match key {
        TabKey::Cleanup(view) => {
            app.nav = match view {
                CleanupView::Storage => Nav::Cleanup,
                CleanupView::AiStores => Nav::Ai,
            };
        }
        TabKey::History(view) => crate::screens::history_pick_tab(app, view),
        TabKey::Sessions(view) => crate::screens::sessions_pick_tab(app, view),
        TabKey::Network(view) => crate::screens::network_pick_tab(app, view),
        TabKey::Browser(pane) => crate::screens::browser_pick_tab(app, pane),
        TabKey::Watch(view) => crate::watch::pick_tab(app, view),
        TabKey::Settings(view) => crate::screens::settings_pick_tab(app, view),
        TabKey::Disks(view) => crate::disks::pick_tab(app, view),
        TabKey::Vault(view) => crate::screens::vault_pick_tab(app, view),
    }
}

/// Select the next or previous tab, wrapping around.
pub(crate) fn cycle(app: &mut SweepLoomApp, forward: bool) {
    let header = declare(app);
    let (Some(selected), count) = (header.selected, header.tabs.len()) else {
        return;
    };
    let Some(at) = header.tabs.iter().position(|tab| tab.key == selected) else {
        return;
    };
    let next = if forward {
        (at + 1) % count
    } else {
        (at + count - 1) % count
    };
    pick(app, header.tabs[next].key);
}
