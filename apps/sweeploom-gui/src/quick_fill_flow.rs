//! Quick fill flow on the app: hotkey press, picker actions, worker results.

use std::time::Duration;

use crossbeam_channel::TryRecvError;
use eframe::egui;
use sweeploom_autofill::{Window, is_browser, is_supported};

use crate::app::SweepLoomApp;
use crate::quick_fill::{Mode, Picker, available};
use crate::quick_fill_hotkey::Press;
use crate::quick_fill_job::{Finished, Request};
use crate::quick_fill_match::{fill_directly, single_match, target_of};
use crate::quick_fill_ui::Action;
use crate::screens::ClipHold;

impl SweepLoomApp {
    /// Runs every frame, before the hidden-window early return.
    pub(crate) fn quick_fill_frame(&mut self, ctx: &egui::Context) {
        self.quick_fill.sync(ctx, &self.prefs);
        self.sync_tray_tip();
        while let Some(Press(window)) = crate::quick_fill_hotkey::poll() {
            if available() && self.prefs.quick_fill {
                self.quick_fill_press(ctx, window);
            }
        }
        self.poll_quick_fill(ctx);
        if self.quick_fill.clip.as_ref().is_some_and(ClipHold::due) {
            if let Some(hold) = self.quick_fill.clip.take() {
                hold.release();
            }
        } else if let Some(hold) = &self.quick_fill.clip {
            ctx.request_repaint_after(hold.remaining());
        }
        let can_fill = is_supported();
        let action = match self.quick_fill.picker.as_mut() {
            Some(picker) if picker.open => crate::quick_fill_ui::show(ctx, picker, can_fill),
            _ => Action::None,
        };
        self.quick_fill_act(ctx, action);
    }

    fn sync_tray_tip(&mut self) {
        if self.tray.is_none() {
            self.quick_fill.tip = None;
            return;
        }
        let label = self.quick_fill.hotkey.label().map(str::to_owned);
        if cfg!(target_os = "macos") {
            return;
        }
        // The composer joins the meter, Watch and the hotkey, so nothing overwrites this part.
        if self.quick_fill.tip.as_ref() == Some(&label) {
            return;
        }
        self.tray_parts.set_fill_hotkey(label.clone());
        crate::app_tray::publish(self);
        self.quick_fill.tip = Some(label);
    }

    /// The tray panel's and the tray menu's Quick Fill: open the picker with no target window, so
    /// it lists logins to copy. The tray click took the foreground, so typing into another
    /// window is not offered; the picker says so.
    pub(crate) fn quick_fill_copy_mode(&mut self, ctx: &egui::Context) {
        if !available() || !self.prefs.quick_fill || self.quick_fill.job.is_some() {
            return;
        }
        self.quick_fill.open_copy_mode();
        ctx.request_repaint();
    }

    fn quick_fill_press(&mut self, ctx: &egui::Context, window: Option<Window>) {
        if self.quick_fill.job.is_some() {
            return;
        }
        let window = window.filter(|window| window.pid != std::process::id());
        if window.is_none()
            && let Some(picker) = self.quick_fill.picker.as_mut()
        {
            // The picker or the main window had focus. Bring the picker back.
            picker.refocus();
            picker.open = true;
            ctx.request_repaint();
            return;
        }
        let resolved = window
            .as_ref()
            .map(|window| target_of(window, &self.locations.app_data));
        let mut picker = Picker::new(window, resolved);
        picker.load();
        // Typing blind is only safe when the target is certain and Windows will
        // let the keys through; everything else goes through the picker.
        let direct_ok = self.prefs.fill_single_directly
            && is_supported()
            && picker.trusted
            && !picker.elevated
            && picker.mode == Mode::List;
        let direct = picker
            .window
            .as_ref()
            .filter(|_| direct_ok)
            .and_then(|window| {
                single_match(&picker.items)
                    .filter(|hit| fill_directly(window, hit.score))
                    .map(|hit| hit.login.name.clone())
            });
        picker.open = direct.is_none();
        self.quick_fill.picker = Some(picker);
        ctx.request_repaint();
        if let Some(name) = direct {
            self.start_quick_fill(ctx, name, false, None);
        }
    }

    fn start_quick_fill(
        &mut self,
        ctx: &egui::Context,
        name: String,
        copy: bool,
        remember: Option<String>,
    ) {
        let Some(picker) = self.quick_fill.picker.as_mut() else {
            return;
        };
        let window = picker.window.as_ref();
        let request = Request {
            name,
            window: window.map(|window| window.handle),
            pid: window.map_or(0, |window| window.pid),
            // A browser tab switch changes the title: refuse to type then.
            title: window
                .filter(|window| is_browser(&window.exe))
                .map(|window| window.title.clone()),
            copy,
            clip_s: self.prefs.vault.vault_clip_s,
            remember,
            // Let the picker window close and hand focus back first.
            settle: if picker.open {
                Duration::from_millis(120)
            } else {
                Duration::ZERO
            },
        };
        match crate::quick_fill_job::spawn_fill(ctx.clone(), request) {
            Ok(rx) => {
                self.quick_fill.job = Some(rx);
                picker.open = false;
                picker.working = true;
                picker.error = None;
            }
            Err(error) => picker.error = Some(error),
        }
    }

    fn poll_quick_fill(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.quick_fill.job {
            match rx.try_recv() {
                Ok(done) => self.finish_quick_fill(ctx, done),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.finish_quick_fill(
                    ctx,
                    Err("Quick fill stopped before it finished.".to_owned()),
                ),
            }
        }
        if let Some(rx) = &self.quick_fill.unlock {
            match rx.try_recv() {
                Ok(done) => self.finish_unlock(done),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.finish_unlock(Err("The unlock task stopped.".to_owned()));
                }
            }
        }
    }

    fn finish_quick_fill(&mut self, ctx: &egui::Context, done: Result<Finished, String>) {
        self.quick_fill.job = None;
        match done {
            Ok(finished) => {
                self.quick_fill.picker = None;
                // "Remember for" may have changed the stored rules.
                self.vault.reload();
                if let Finished::Copied(hold) = finished
                    && let Some(old) = self.quick_fill.clip.replace(hold)
                {
                    old.release();
                }
                if self.hidden {
                    sweeploom_autofill::trim_memory();
                }
            }
            Err(message) => {
                if let Some(picker) = self.quick_fill.picker.as_mut() {
                    picker.error = Some(message);
                    picker.working = false;
                    picker.open = true;
                    picker.refocus();
                }
                ctx.request_repaint();
            }
        }
    }

    fn finish_unlock(&mut self, done: Result<(), String>) {
        self.quick_fill.unlock = None;
        let Some(picker) = self.quick_fill.picker.as_mut() else {
            return;
        };
        picker.working = false;
        match done {
            Ok(()) => {
                picker.load();
                self.vault.reload();
            }
            Err(message) => picker.error = Some(message),
        }
    }

    fn quick_fill_act(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::None => {}
            Action::Cancel => {
                if self.quick_fill.job.is_none() {
                    self.quick_fill.picker = None;
                }
            }
            Action::Fill { name, remember } => self.start_quick_fill(ctx, name, false, remember),
            Action::Copy { name, remember } => self.start_quick_fill(ctx, name, true, remember),
            Action::Unlock(passphrase) => {
                if let Some(picker) = self.quick_fill.picker.as_mut() {
                    picker.working = true;
                    picker.error = None;
                    self.quick_fill.unlock =
                        Some(crate::quick_fill_job::spawn_unlock(ctx.clone(), passphrase));
                }
            }
        }
    }
}

impl crate::quick_fill::QuickFill {
    /// Open the picker in copy mode: no captured window, so it lists logins to copy and never
    /// types. Reopens the picker that is already there.
    pub(crate) fn open_copy_mode(&mut self) {
        if let Some(picker) = self.picker.as_mut() {
            picker.refocus();
            picker.open = true;
            return;
        }
        let mut picker = Picker::new(None, None);
        picker.load();
        self.picker = Some(picker);
    }
}
