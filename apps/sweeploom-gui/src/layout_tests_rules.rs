//! Which pages end in a table or list (spec S.3), and so must report a trailing
//! block that took the rest of the page.

use crate::nav::Nav;
use crate::screens::BrowserPane;
use crate::top_tabs::{CleanupTab, NetView, TabKey};
use crate::watch::WatchView;

/// True when the page's last block is a table or list that this package lays
/// out. Netview and Watch pages are drawn by their own packages, which apply
/// `fit::trailing` there; the integration pass checks them with this same test.
pub(super) fn trailing(nav: Nav, key: Option<TabKey>) -> bool {
    match nav {
        Nav::Overview | Nav::Sessions | Nav::History | Nav::Projects | Nav::Ai => true,
        // Their empty states in the fixture draw a caption: no saved Explorer scan,
        // no Later shelf, no project cards.
        Nav::Cleanup | Nav::Browser => !matches!(
            key,
            Some(TabKey::Cleanup(CleanupTab::Explorer | CleanupTab::Projects))
                | Some(TabKey::Browser(BrowserPane::Later))
        ),
        Nav::Network => matches!(key, Some(TabKey::Network(NetView::Processes))),
        // Alerts and Rules end in a list or table. Packages is the advisories
        // table, which takes the rest through `table_scroll_height`.
        Nav::Watch => matches!(
            key,
            Some(TabKey::Watch(WatchView::Alerts | WatchView::Rules))
        ),
        // The Disks stubs draw one caption; D3 replaces this with the real trailing blocks.
        Nav::Vault | Nav::Settings | Nav::Disks => false,
    }
}
