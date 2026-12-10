//! Deep links (frozen, Add-on M0): where a `Dest` lands. Moved out of `app_live.rs`, which was
//! close to its line budget.

use crate::app::SweepLoomApp;
use crate::nav::Dest;

impl SweepLoomApp {
    /// Open a screen, landing on the sub-view a deep link asks for. Opening a screen closes the
    /// Inspector, the node modal and the metric modal.
    pub(crate) fn go(&mut self, dest: Dest) {
        self.inspect.close();
        self.vitals.close();
        self.net.ui.node = None;
        self.nav = dest.nav();
        match dest {
            Dest::ProjectOutput => self.native_cleanup.show_project(),
            Dest::Projects => self.native_cleanup.show_projects(),
            Dest::DiskScans => self.history_view = crate::screens::HistoryView::DiskScans,
            Dest::Explorer => self.native_cleanup.show_explorer(),
            Dest::VaultView(view) => self.vault_view = view,
            Dest::SettingsView(view) => self.settings_view = view,
            Dest::Tab(key) => crate::top_tabs::pick(self, key),
            Dest::Screen(_) => {}
        }
    }
}
