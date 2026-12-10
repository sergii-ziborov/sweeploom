//! Tray commands applied on the UI thread.

use std::time::{Duration, Instant};

use eframe::egui::{self, ViewportCommand};

use crate::app::SweepLoomApp;
use crate::nav::Dest;
use crate::tray::{self, TrayCommand};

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
                if self.hidden {
                    self.leave_background(ctx);
                } else {
                    self.enter_background(ctx);
                }
            }
            TrayCommand::Open(dest) => {
                self.go(dest);
                self.leave_background(ctx);
            }
            TrayCommand::Rebuild => {
                self.go(Dest::ProjectOutput);
                self.rebuild_review();
                self.leave_background(ctx);
            }
            TrayCommand::Quit => {
                self.force_quit = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    pub(crate) fn handle_tray(&mut self, ctx: &egui::Context) {
        if self.tray.is_some() {
            while let Some(command) = tray::poll() {
                self.apply_tray(ctx, command);
            }
        }
        let close = ctx.input(|input| input.viewport().close_requested());
        if close && !self.force_quit && self.prefs.tray_enabled && self.tray.is_some() {
            self.enter_background(ctx);
        }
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
            // The meter text replaced the tooltip; Watch's alert count wins again next frame.
            self.watch.forget_tray();
            self.last_quiet = Instant::now();
        }
        ctx.request_repaint_after(Duration::from_millis(200));
        true
    }
}

fn publish_meter(app: &mut crate::app::SweepLoomApp) {
    let (Some(sampler), true) = (app.sampler.as_mut(), app.tray.is_some()) else {
        return;
    };
    let (cpu, memory) = sampler.quiet_meter();
    app.tray_parts
        .set_meter(Some(meter_title(cpu, memory.used_bytes)));
    publish(app);
}

/// Write the tooltip parts that changed. P0 keeps today's text for each part; package C replaces
/// this with the composer that joins every part (D.5).
pub(crate) fn publish(app: &mut crate::app::SweepLoomApp) {
    use crate::app_tray_parts::{Part, watch_text};
    let changed = app.tray_parts.take_changed();
    let Some(handle) = &app.tray else {
        return;
    };
    let parts = &app.tray_parts;
    for part in changed {
        match part {
            Part::Meter => {
                if let Some(text) = &parts.meter {
                    tray::set_meter(handle, text);
                }
            }
            Part::Watch => tray::set_tooltip(handle, &watch_text(parts.watch_new)),
            Part::FillHotkey => {
                let text = parts.fill_hotkey.as_deref().map_or_else(
                    || "SweepLoom".to_owned(),
                    |label| format!("SweepLoom - Quick fill: {label}"),
                );
                tray::set_tooltip(handle, &text);
            }
            Part::Sync | Part::Vault => {}
        }
    }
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
mod tests {
    use super::should_wake;
    use std::time::Duration;

    #[test]
    fn taskbar_restore_wakes_after_hide_settles() {
        assert!(!should_wake(Some(false), Duration::from_millis(50)));
        assert!(should_wake(Some(false), Duration::from_millis(250)));
        assert!(!should_wake(Some(true), Duration::from_secs(5)));
        assert!(!should_wake(None, Duration::from_secs(5)));
    }
}
