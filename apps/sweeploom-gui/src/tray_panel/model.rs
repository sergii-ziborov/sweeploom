//! What the tray panel shows, as plain data (D.2), and the height it needs.
//!
//! `PanelInput` is built from the app once per frame; everything else here is pure so the layout
//! budget, the focus order and the status words are unit-tested without a window.

use eframe::egui::Vec2;

use super::actions::{Action, locks_in_text};
use crate::app::SweepLoomApp;
use crate::drives::{DriveRow, RowState};
use crate::nav::Nav;
use crate::screens::VaultStatus;
use crate::widgets::Tone;

/// Panel width in points.
pub(crate) const WIDTH: f32 = 340.0;
/// Side padding.
pub(crate) const PAD: f32 = 12.0;
/// Brand row.
pub(crate) const HEADER_H: f32 = 44.0;
/// The meter line.
pub(crate) const METER_H: f32 = 18.0;
/// Space (with a hairline) between sections.
pub(crate) const GAP: f32 = 8.0;
/// Tile band: a 56 pt tile and 8 pt below it.
pub(crate) const TILES_H: f32 = 64.0;
/// One tile's height.
pub(crate) const TILE_H: f32 = 56.0;
/// A status row or a row of chips.
pub(crate) const ROW_H: f32 = 28.0;
/// The "GO TO" label.
pub(crate) const LABEL_H: f32 = 18.0;
/// Open and Quit rows.
pub(crate) const FOOT_H: f32 = 30.0;
/// Space under the last row.
pub(crate) const TAIL: f32 = 12.0;
/// The panel is never taller than this.
pub(crate) const MAX_H: f32 = 480.0;
/// Chips per row.
pub(crate) const PER_ROW: usize = 3;
/// Drive rows shown; more are counted in "+n more".
pub(crate) const MAX_DRIVE_ROWS: usize = 2;

/// Everything the panel draws, copied out of the app.
#[derive(Clone, Debug)]
pub(crate) struct PanelInput {
    /// Watch is running: the pill reads "Live", else "Idle".
    pub live: bool,
    /// "CPU 12% · RAM 9.4 GB · Watch: 2 new", when there is something to say.
    pub meter_line: Option<String>,
    /// The main window is hidden in the tray.
    pub hidden: bool,
    /// The vault.
    pub vault: VaultStatus,
    /// Offer the Quick Fill tile.
    pub fill: bool,
    /// The Quick Fill hotkey for the tile's tip.
    pub fill_key: String,
    /// Offer Drive Sync (tile and rows); false in the App Store edition.
    pub sync: bool,
    /// Connected drives.
    pub drives: Vec<DriveRow>,
    /// The Go-to chips: `Nav::ALL` that are visible.
    pub nav: Vec<Nav>,
}

/// One of the three action tiles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Tile {
    /// What a click does.
    pub action: Action,
    /// Caption under the icon.
    pub label: &'static str,
    /// Greyed out and not clickable.
    pub enabled: bool,
}

/// The Go-to list the sidebar shows.
pub(crate) fn nav_list() -> Vec<Nav> {
    Nav::ALL.into_iter().filter(|nav| nav.visible()).collect()
}

/// "CPU 12% · RAM 9.4 GB · Watch: 2 new". The meter text is `app_tray::meter_title`: the CPU
/// share, two spaces and the memory in use.
pub(crate) fn meter_line(meter: Option<&str>, meter_on: bool, watch_new: usize) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(text) = meter.filter(|_| meter_on) {
        parts.push(match text.split_once(char::is_whitespace) {
            Some((cpu, ram)) => format!("CPU {cpu} · RAM {}", ram.trim()),
            None => text.to_owned(),
        });
    }
    if watch_new > 0 {
        parts.push(format!("Watch: {watch_new} new"));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// The vault row's words and tone.
pub(crate) fn vault_status(status: VaultStatus) -> (String, Tone) {
    match status {
        VaultStatus::Loading => ("Checking…".to_owned(), Tone::Muted),
        VaultStatus::NoVault => ("Not set up".to_owned(), Tone::Muted),
        VaultStatus::FileMissing => ("File not found".to_owned(), Tone::Warn),
        VaultStatus::Locked => ("Locked".to_owned(), Tone::Muted),
        VaultStatus::Unlocking => ("Unlocking…".to_owned(), Tone::Info),
        VaultStatus::Unlocked { locks_in: None } => ("Unlocked".to_owned(), Tone::Ok),
        VaultStatus::Unlocked {
            locks_in: Some(left),
        } => (format!("Unlocked · {}", locks_in_text(left)), Tone::Ok),
        VaultStatus::Missing => ("Folder not available".to_owned(), Tone::Caution),
        VaultStatus::Unreadable(_) => ("Needs attention".to_owned(), Tone::Warn),
    }
}

/// A drive row's words and tone. The armed lock is drawn as a glyph after the text.
pub(crate) fn drive_status(row: &DriveRow) -> (String, Tone) {
    match &row.state {
        RowState::Absent => ("Not connected".to_owned(), Tone::Muted),
        RowState::Settling => ("Connecting…".to_owned(), Tone::Muted),
        RowState::Locked => ("Locked".to_owned(), Tone::Caution),
        RowState::Idle { .. } => ("Connected".to_owned(), Tone::Neutral),
        RowState::Queued => ("Waiting".to_owned(), Tone::Muted),
        RowState::Running { pct } => (format!("Syncing {pct}%"), Tone::Info),
        RowState::NeedsReview => ("Needs review".to_owned(), Tone::Caution),
        RowState::Failed => ("Failed".to_owned(), Tone::Warn),
    }
}

impl PanelInput {
    /// Read the app. Cheap: no I/O.
    pub(crate) fn of(app: &SweepLoomApp) -> Self {
        let sync = !crate::edition::STORE;
        let drives = if sync {
            app.drives
                .rows()
                .into_iter()
                .filter(|row| row.present)
                .collect()
        } else {
            Vec::new()
        };
        Self {
            live: app.prefs.watch_live,
            meter_line: meter_line(
                app.tray_parts.meter.as_deref(),
                app.prefs.tray_meter,
                app.tray_parts.watch_new,
            ),
            hidden: app.hidden,
            vault: app.vault.status(),
            fill: crate::quick_fill::available() && app.prefs.quick_fill,
            fill_key: app
                .tray_parts
                .fill_hotkey
                .clone()
                .unwrap_or_else(|| "Ctrl+Alt+P".to_owned()),
            sync,
            drives,
            nav: nav_list(),
        }
    }

    /// The drive rows drawn.
    pub(crate) fn shown_drives(&self) -> &[DriveRow] {
        &self.drives[..self.drives.len().min(MAX_DRIVE_ROWS)]
    }

    /// Drives beyond the rows drawn.
    pub(crate) fn more_drives(&self) -> usize {
        self.drives.len().saturating_sub(MAX_DRIVE_ROWS)
    }

    /// The action tiles, left to right.
    pub(crate) fn tiles(&self) -> Vec<Tile> {
        let mut tiles = Vec::new();
        if self.fill {
            tiles.push(Tile {
                action: Action::QuickFill,
                label: "Quick Fill",
                enabled: true,
            });
        }
        let label = match self.vault {
            VaultStatus::Unlocked { .. } => "Lock vault",
            VaultStatus::NoVault => "Set up vault",
            _ => "Unlock vault",
        };
        tiles.push(Tile {
            action: Action::LockToggle,
            label,
            enabled: true,
        });
        if self.sync {
            tiles.push(Tile {
                action: Action::SyncAll,
                label: "Sync now",
                enabled: !self.drives.is_empty(),
            });
        }
        tiles
    }

    /// Chip rows.
    pub(crate) fn chip_rows(&self) -> usize {
        self.nav.len().div_ceil(PER_ROW)
    }

    /// The height the content needs, in points. Every element is a fixed-height allocation, so
    /// the painted height is exactly this.
    pub(crate) fn content_height(&self) -> f32 {
        let meter = if self.meter_line.is_some() {
            METER_H
        } else {
            0.0
        };
        let rows = 1 + self.shown_drives().len();
        HEADER_H
            + meter
            + GAP
            + TILES_H
            + GAP
            + rows as f32 * ROW_H
            + GAP
            + LABEL_H
            + self.chip_rows() as f32 * ROW_H
            + GAP
            + 2.0 * FOOT_H
            + TAIL
    }

    /// The panel's size in points, never taller than [`MAX_H`].
    pub(crate) fn size(&self) -> Vec2 {
        Vec2::new(WIDTH, self.content_height().min(MAX_H))
    }

    /// Everything the keyboard can reach, in drawing order. Disabled tiles are skipped.
    pub(crate) fn focus_items(&self) -> Vec<Action> {
        let mut items: Vec<Action> = self
            .tiles()
            .into_iter()
            .filter(|tile| tile.enabled)
            .map(|tile| tile.action)
            .collect();
        items.push(Action::OpenVault);
        items.extend(
            self.shown_drives()
                .iter()
                .map(|row| Action::OpenSync(row.id.clone())),
        );
        items.extend(self.nav.iter().map(|nav| Action::Go(*nav)));
        items.push(Action::ToggleWindow);
        items.push(Action::Quit);
        items
    }
}
