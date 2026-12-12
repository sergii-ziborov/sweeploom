//! What a click, an Enter or a mnemonic does in the tray panel (D.2).

use std::time::Duration;

use eframe::egui::{self, ViewportCommand};

use super::model::PanelInput;
use crate::app::SweepLoomApp;
use crate::drives::DriveId;
use crate::nav::{Dest, Nav};
use crate::screens::{LockReason, VaultStatus};
use crate::top_tabs::VaultView;

/// One thing the panel can do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// Open the Quick Fill picker in copy mode.
    QuickFill,
    /// Lock the vault, or open SweepLoom on Vault to unlock or set it up.
    LockToggle,
    /// Sync every connected drive.
    SyncAll,
    /// Open Vault.
    OpenVault,
    /// Open Vault › Drive Sync, from a drive's row (the tab keeps its last selected drive).
    OpenSync(DriveId),
    /// Sync one drive.
    SyncDrive(DriveId),
    /// Stop the running job of one drive.
    StopDrive(DriveId),
    /// Go to a screen.
    Go(Nav),
    /// Show or hide the main window.
    ToggleWindow,
    /// Quit SweepLoom.
    Quit,
}

impl Action {
    /// Whether the panel closes after this action. Locking and syncing change what the panel
    /// shows, so it stays open to show the result.
    pub(crate) fn closes(&self, input: &PanelInput) -> bool {
        match self {
            Self::SyncAll | Self::SyncDrive(_) | Self::StopDrive(_) => false,
            Self::LockToggle => !matches!(input.vault, VaultStatus::Unlocked { .. }),
            _ => true,
        }
    }
}

/// Bring the main window forward without resizing it when it is already visible.
fn show_main(app: &mut SweepLoomApp, ctx: &egui::Context) {
    if app.hidden {
        app.leave_background(ctx);
    } else {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        ctx.request_repaint();
    }
}

/// Where a Go-to entry lands: the screen as last left. The hidden `Projects` entry opens as a
/// Cleanup tab.
pub(crate) fn dest_of(nav: Nav) -> Dest {
    match nav {
        Nav::Projects => Dest::Projects,
        other => Dest::Screen(other),
    }
}

/// Open the main window on `dest`.
pub(crate) fn open(app: &mut SweepLoomApp, ctx: &egui::Context, dest: Dest) {
    app.go(dest);
    show_main(app, ctx);
}

/// Run `action`. `status` is the vault state the panel was showing when it was chosen.
pub(crate) fn apply(
    app: &mut SweepLoomApp,
    ctx: &egui::Context,
    action: &Action,
    status: VaultStatus,
) {
    match action {
        Action::QuickFill => app.quick_fill_copy_mode(ctx),
        Action::LockToggle => lock_toggle(app, ctx, status),
        Action::SyncAll => app.drives.sync_now(None),
        Action::SyncDrive(id) => app.drives.sync_now(Some(id)),
        Action::StopDrive(id) => app.drives.stop(id),
        Action::OpenVault => open(app, ctx, Dest::VaultView(VaultView::Items)),
        Action::OpenSync(_) => open(app, ctx, Dest::VaultView(VaultView::Sync)),
        Action::Go(nav) => open(app, ctx, dest_of(*nav)),
        Action::ToggleWindow => {
            if app.hidden {
                app.leave_background(ctx);
            } else {
                app.enter_background(ctx);
            }
        }
        Action::Quit => {
            app.force_quit = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

/// The Lock vault tile and the tray's Lock item: lock when open, else go and unlock. The panel
/// and the menu never take a passphrase.
pub(crate) fn lock_toggle(app: &mut SweepLoomApp, ctx: &egui::Context, status: VaultStatus) {
    if matches!(status, VaultStatus::Unlocked { .. }) {
        app.vault.lock_now(LockReason::User);
    } else {
        open(app, ctx, Dest::VaultView(VaultView::Items));
    }
}

/// "locks in 28 min" for the vault row.
pub(crate) fn locks_in_text(left: Duration) -> String {
    let minutes = left.as_secs().div_ceil(60);
    match minutes {
        0 | 1 => "locks in 1 min".to_owned(),
        2..=119 => format!("locks in {minutes} min"),
        _ => format!("locks in {} h", minutes.div_ceil(60)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_idle_time_reads_in_minutes_then_hours() {
        assert_eq!(locks_in_text(Duration::from_secs(5)), "locks in 1 min");
        assert_eq!(
            locks_in_text(Duration::from_secs(28 * 60)),
            "locks in 28 min"
        );
        assert_eq!(
            locks_in_text(Duration::from_secs(28 * 60 - 20)),
            "locks in 28 min"
        );
        assert_eq!(locks_in_text(Duration::from_secs(4 * 3600)), "locks in 4 h");
    }
}
