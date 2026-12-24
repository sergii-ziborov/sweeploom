//! `VaultScreen::tick`: runs every frame, also with the window hidden. It starts the first load,
//! applies the locks the guard thread already did, enforces the idle limit with one timer at its
//! deadline (no polling), and hides secrets that must not outlive their moment.

use std::time::{Duration, Instant};

use eframe::egui;

use super::jobs::Job;
use super::state::{Cfg, LockReason, VaultScreen};
use crate::drives::VaultSignal;
use crate::prefs::Prefs;

/// How often an open, visible vault re-reads its session file to notice a lock made elsewhere.
const WATCH: Duration = Duration::from_secs(10);
/// Pointer or key input on the Vault touches the session at most this often.
const TOUCH_EVERY: Duration = Duration::from_secs(15);

impl VaultScreen {
    /// Runs every frame. Applies the locks the guard thread already did.
    pub(crate) fn tick(&mut self, ctx: &egui::Context, prefs: &Prefs, signals: Vec<VaultSignal>) {
        let now = Instant::now();
        self.cfg = Cfg::from_prefs(&prefs.vault);
        crate::quick_fill_job::set_idle_min(prefs.vault.vault_idle_min);
        self.start(ctx);
        for signal in signals {
            self.on_signal(ctx, signal, prefs);
        }
        self.poll(ctx);
        self.poll_pick();
        let visible = self.visible(ctx);
        if self.unlocked && !self.fake {
            self.watch_session(ctx, now, visible);
            self.touch_on_input(ctx, now, visible);
        }
        if self.unlocked && visible && !self.fake && self.approvals.due(now) {
            self.approvals.set(self.api.pending(), now);
            self.approvals.warning = self.api.control_warning();
        }
        if self.unlocked && visible {
            ctx.request_repaint_after(super::approvals::POLL);
        }
        self.housekeeping(ctx, now, visible);
    }

    /// The Vault screen was drawn in the frame before this one.
    fn visible(&self, ctx: &egui::Context) -> bool {
        self.drawn_frame + 1 >= ctx.cumulative_frame_nr()
    }

    /// First frame: read the session, the folder and whether Hello works.
    fn start(&mut self, ctx: &egui::Context) {
        if self.fake || self.loaded {
            return;
        }
        self.loaded = true;
        self.run(ctx, Job::Load);
        if !self.hello.probed {
            self.hello.probed = true;
            if cfg!(windows) {
                self.run(ctx, Job::HelloProbe);
            } else {
                self.hello.supported = Some(false);
                self.hello.verifier = Some(sweeploom_oskit::hello::Verifier::Absent);
            }
        }
    }

    /// The auto-lock setting changed: while unlocked, start a session with the new limit
    /// now, so a tighter limit holds for MCP and the CLI too, not only from the next unlock.
    pub(crate) fn renew_idle(&mut self, minutes: u32) {
        if !self.unlocked {
            return;
        }
        let idle = (minutes > 0).then(|| Duration::from_secs(u64::from(minutes) * 60));
        if self.api.renew_idle(idle).is_ok() {
            self.next_check = None;
        }
    }

    fn on_signal(&mut self, ctx: &egui::Context, signal: VaultSignal, prefs: &Prefs) {
        let os_lock = prefs.vault.vault_lock_on_os_lock;
        match signal {
            VaultSignal::OsLocked if os_lock => self.lock_now(LockReason::OsLock),
            VaultSignal::Sleep if os_lock => self.lock_now(LockReason::Sleep),
            VaultSignal::KeyRemoved => self.lock_now(LockReason::DriveRemoved),
            VaultSignal::VolumeArrived(_) if !self.fake => {
                // The vault's drive may be back; pins that wait for it sync after the load.
                self.pins.attach = self.watch;
                self.reload();
                self.start(ctx);
            }
            VaultSignal::VolumeRemoved(_) if !self.fake => {
                self.reload();
                self.start(ctx);
            }
            _ => {}
        }
    }

    /// One timer at the idle deadline, and a look at the session file now and then while visible.
    fn watch_session(&mut self, ctx: &egui::Context, now: Instant, visible: bool) {
        if self.next_check.is_none_or(|at| now >= at) {
            match self.api.session() {
                Ok(Some(state)) => {
                    self.locks_at = state.locks_in.map(|left| now + left);
                    self.error = None;
                }
                Ok(None) => {
                    let idle = self.locks_at.is_some_and(|at| now >= at);
                    self.lock_now(if idle {
                        LockReason::Idle
                    } else {
                        LockReason::User
                    });
                    return;
                }
                Err(_) => {
                    self.next_check = Some(now + WATCH);
                    ctx.request_repaint_after(WATCH);
                    return;
                }
            }
            let left = self
                .locks_at
                .map(|at| at.saturating_duration_since(now) + Duration::from_millis(60));
            let wait = match (left, visible) {
                (Some(left), true) => left.min(WATCH),
                (Some(left), false) => left,
                (None, true) => WATCH,
                (None, false) => Duration::from_secs(300),
            };
            self.next_check = Some(now + wait);
        }
        if let Some(at) = self.next_check {
            ctx.request_repaint_after(at.saturating_duration_since(now));
        }
    }

    /// Any pointer or key input on the Vault counts as use (rate limited).
    fn touch_on_input(&mut self, ctx: &egui::Context, now: Instant, visible: bool) {
        let active =
            visible && ctx.input(|input| !input.events.is_empty() || input.pointer.is_moving());
        let stale = self
            .last_touch
            .is_none_or(|at| now.duration_since(at) >= TOUCH_EVERY);
        if active && stale {
            self.last_touch = Some(now);
            self.api.touch();
        }
    }

    /// Timers of secrets, toasts and the clipboard, and what a lost focus or a screen change hides.
    fn housekeeping(&mut self, ctx: &egui::Context, now: Instant, visible: bool) {
        let unfocused = ctx.input(|input| input.viewport().focused) == Some(false);
        if unfocused || !visible {
            self.reveal.clear();
            self.detail.large = None;
            if !visible {
                self.generator.close();
            }
        }
        self.reveal.expire(now);
        for due in [self.reveal.next_due(now), self.toasts.next_due(now)]
            .into_iter()
            .flatten()
        {
            ctx.request_repaint_after(due + Duration::from_millis(30));
        }
        self.toasts.expire(now);
        if self.clip.as_ref().is_some_and(super::clip::ClipHold::due) {
            if let Some(hold) = self.clip.take() {
                let kept = hold.release();
                self.note = if kept {
                    "Clipboard cleared."
                } else {
                    "Clipboard left unchanged."
                }
                .to_owned();
            }
        } else if let Some(hold) = &self.clip {
            ctx.request_repaint_after(hold.remaining());
        }
        let allowed = self.cfg.capture;
        let secrets = if visible { self.secrets_on_screen() } else { 0 };
        self.reveal.sync_capture(self.hwnd, allowed, secrets);
    }
}


#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::screens::vault::api::Fail;
    use crate::screens::vault::fake::FakeApi;

    #[test]
    fn vault_session_unavailable_keeps_the_open_screen() {
        let api = Arc::new(FakeApi::demo(1_700_000_000_000));
        api.fail_sessions(Fail::other("temporarily unavailable"));
        let mut screen = VaultScreen::with_api(api);
        screen.unlocked = true;

        screen.watch_session(&egui::Context::default(), Instant::now(), true);

        assert!(screen.unlocked);
        assert!(screen.next_check.is_some());
    }

    #[test]
    fn vault_session_absent_still_locks_the_open_screen() {
        let api = Arc::new(FakeApi::empty());
        let mut screen = VaultScreen::with_api(api);
        screen.settled = true;
        screen.unlocked = true;

        screen.watch_session(&egui::Context::default(), Instant::now(), true);

        assert!(!screen.unlocked);
        assert_eq!(screen.status(), super::super::status::VaultStatus::NoVault);
    }
}
