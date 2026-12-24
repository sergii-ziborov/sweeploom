//! Tray commands applied on the UI thread, and the tooltip composer (D.5).

use std::time::{Duration, Instant};

use eframe::egui::{self, ViewportCommand};

use crate::app::SweepLoomApp;
use crate::app_tray_parts::{Part, TrayParts, watch_text};
use crate::drives::DriveId;
use crate::nav::Dest;
use crate::prefs::TrayStyle;
use crate::screens::VaultStatus;
use crate::top_tabs::VaultView;
use crate::tray::menu::MenuShape;
use crate::tray::{self, TrayCommand};
use crate::tray_panel::{lock_toggle, nav_list, open};

/// The tooltip is cut to this many characters (the Windows limit is 127 plus the terminator).
const TIP_MAX: usize = 127;
/// The tray's tooltip and menu are refreshed at most this often.
const REFRESH: Duration = Duration::from_secs(1);

impl SweepLoomApp {
    pub(crate) fn ensure_tray(&mut self) {
        if self.prefs.tray_enabled && tray::is_supported() && self.tray.is_none() {
            self.tray = tray::create();
        }
    }

    pub(crate) fn apply_tray(&mut self, ctx: &egui::Context, command: TrayCommand) {
        match command {
            TrayCommand::Show => self.leave_background(ctx),
            TrayCommand::Hide => self.enter_background(ctx),
            TrayCommand::Toggle => {
                let (icon, cursor) = tray::last_click().unwrap_or_default();
                if !self.tray_panel.allow_toggle(Instant::now(), icon, cursor) {
                    ctx.request_repaint();
                } else if self.hidden {
                    self.leave_background(ctx);
                } else {
                    self.enter_background(ctx);
                }
            }
            TrayCommand::Panel { icon, cursor } => {
                self.tray_panel.on_panel_click(Instant::now(), icon, cursor);
                ctx.request_repaint();
            }
            TrayCommand::Open(dest) => open(self, ctx, dest),
            TrayCommand::Lock => {
                let status = self.vault.status();
                lock_toggle(self, ctx, status);
            }
            TrayCommand::Unlock => open(self, ctx, Dest::VaultView(VaultView::Items)),
            TrayCommand::QuickFill => self.quick_fill_copy_mode(ctx),
            TrayCommand::SyncAll => self.drives.sync_now(None),
            TrayCommand::SyncDrive(id) => self.drives.sync_now(Some(&DriveId(id))),
            TrayCommand::Quit => {
                self.force_quit = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    pub(crate) fn handle_tray(&mut self, ctx: &egui::Context) {
        let mut any = false;
        if self.tray.is_some() {
            while let Some(command) = tray::poll() {
                any = true;
                self.apply_tray(ctx, command);
            }
        }
        let close = ctx.input(|input| input.viewport().close_requested());
        if close && !self.force_quit && self.prefs.tray_enabled && self.tray.is_some() {
            self.enter_background(ctx);
        }
        // Showing or hiding the window changes the menu's first item: refresh at once.
        let flipped =
            std::mem::replace(&mut self.tray_panel.hidden_seen, self.hidden) != self.hidden;
        self.refresh_tray(any || flipped);
    }

    pub(crate) fn stay_background(&mut self, ctx: &egui::Context) -> bool {
        if !self.hidden {
            return false;
        }
        let minimized = ctx.input(|input| input.viewport().minimized);
        if should_wake(minimized, self.hid_at.elapsed()) {
            self.leave_background(ctx);
            return false;
        }
        // Nothing runs for Watch unless `watch_background` is on.
        let idle = self.watch_in_background(ctx);
        if !(self.tray.is_some() && self.prefs.tray_meter) {
            // Deep idle: no sampling beyond Watch's opt-in light sample. Tray
            // clicks and the Quick fill hotkey wake the loop through `request_repaint`.
            ctx.request_repaint_after(idle);
            return true;
        }
        if self.last_quiet.elapsed() >= Duration::from_secs(3) {
            publish_meter(self);
            // The composer joins every part, so Watch's count survives the meter; this only
            // makes the Watch part write again.
            self.watch.forget_tray();
            self.last_quiet = Instant::now();
        }
        ctx.request_repaint_after(Duration::from_millis(200));
        true
    }

    /// Keep the tooltip parts and the classic menu current. At most once a second, and on every
    /// tray command (`force`).
    pub(crate) fn refresh_tray(&mut self, force: bool) {
        if self.tray.is_none() {
            return;
        }
        let now = Instant::now();
        let due = self
            .tray_panel
            .checked
            .is_none_or(|at| now.saturating_duration_since(at) >= REFRESH);
        if !(force || due) {
            return;
        }
        self.tray_panel.checked = Some(now);
        refresh_parts(self);
        let style = self.prefs.vault.tray_style;
        let shape = if cfg!(windows) && style == TrayStyle::Panel {
            MenuShape::default()
        } else {
            menu_shape(self)
        };
        if let Some(handle) = self.tray.as_mut() {
            tray::sync_menu(handle, style, &shape);
        }
    }
}

/// `Some(true)` unlocked, `Some(false)` locked or unavailable, `None` when there is no vault.
pub(crate) fn vault_flag(status: VaultStatus) -> Option<bool> {
    match status {
        VaultStatus::Loading | VaultStatus::NoVault => None,
        VaultStatus::Unlocked { .. } => Some(true),
        _ => Some(false),
    }
}

/// Pull the sync line and the vault state into the tooltip parts, publishing only a change.
fn refresh_parts(app: &mut SweepLoomApp) {
    let sync = app.drives.tooltip_part();
    let vault = vault_flag(app.vault.status());
    let mut changed = false;
    if app.tray_parts.sync != sync {
        app.tray_parts.set_sync(sync);
        changed = true;
    }
    if app.tray_parts.vault != vault {
        app.tray_parts.set_vault(vault);
        changed = true;
    }
    if changed {
        publish(app);
    }
}

fn menu_shape(app: &SweepLoomApp) -> MenuShape {
    let drives = if crate::edition::STORE {
        Vec::new()
    } else {
        app.drives
            .rows()
            .into_iter()
            .filter(|row| row.present)
            .map(|row| (row.id.0, row.name))
            .collect()
    };
    MenuShape {
        live: app.prefs.watch_live,
        vault: vault_flag(app.vault.status()),
        hidden: app.hidden,
        fill: crate::quick_fill::available() && app.prefs.quick_fill,
        drives,
        nav: nav_list(),
    }
}

fn publish_meter(app: &mut SweepLoomApp) {
    let (Some(sampler), true) = (app.sampler.as_mut(), app.tray.is_some()) else {
        return;
    };
    let (cpu, memory) = sampler.quiet_meter();
    app.tray_parts
        .set_meter(Some(meter_title(cpu, memory.used_bytes)));
    publish(app);
}

/// The tooltip, joined from every part in one order (D.5), cut to 127 characters.
///
/// 1. "SweepLoom"  2. the meter  3. new Watch alerts  4. the sync line  5. the vault
/// 6. the Quick Fill hotkey. Parts that are absent are skipped.
#[must_use]
pub(crate) fn compose_tooltip(parts: &TrayParts) -> String {
    let mut line = vec!["SweepLoom".to_owned()];
    line.extend(parts.meter.clone());
    if parts.watch_new > 0 {
        let text = watch_text(parts.watch_new);
        line.push(text.strip_prefix("SweepLoom: ").unwrap_or(&text).to_owned());
    }
    line.extend(parts.sync.clone());
    match parts.vault {
        Some(true) => line.push("Vault unlocked".to_owned()),
        Some(false) => line.push("Vault locked".to_owned()),
        None => {}
    }
    if let Some(key) = &parts.fill_hotkey {
        line.push(format!("Quick Fill: {key}"));
    }
    line.join(" · ").chars().take(TIP_MAX).collect()
}

/// Write the tooltip (and the macOS menu-bar text when the meter changed). The text is composed
/// from every part, so no writer overwrites another, and it is written only when it changed.
pub(crate) fn publish(app: &mut SweepLoomApp) {
    let changed = app.tray_parts.take_changed();
    let Some(handle) = &app.tray else {
        return;
    };
    if changed.contains(&Part::Meter)
        && let Some(text) = &app.tray_parts.meter
    {
        tray::set_meter(handle, text);
    }
    let mut parts = app.tray_parts.clone();
    if !app.prefs.tray_meter {
        parts.meter = None;
    }
    tray::set_tooltip(handle, &compose_tooltip(&parts));
}

/// Menu-bar label: machine CPU share and RAM in use.
#[must_use]
pub(crate) fn meter_title(cpu: f32, used: u64) -> String {
    format!("{cpu:.0}%  {}", crate::format::format_bytes(used))
}

/// Taskbar restore must wake the UI. Minimized(true) is not Visible(false).
#[must_use]
pub(crate) fn should_wake(minimized: Option<bool>, hid_for: std::time::Duration) -> bool {
    hid_for >= std::time::Duration::from_millis(250) && minimized == Some(false)
}

#[cfg(test)]
#[path = "app_tray_tests.rs"]
mod tests;
