//! A job failed: the one sentence and the state change that goes with it.

use std::time::Instant;

use eframe::egui;

use super::super::api::{Fail, FailKind};
use super::super::jobs::Job;
use super::super::state::{UnreadableKind, VaultScreen};

impl VaultScreen {
    pub(super) fn on_failed(&mut self, ctx: &egui::Context, label: &'static str, fail: Fail) {
        let now = Instant::now();
        match (label, fail.kind) {
            (_, FailKind::Locked) if self.unlocked => {
                self.forget();
                self.lock_note = Some("The vault was locked.".to_owned());
            }
            ("unlock", FailKind::Passphrase) => self.card.refused(now),
            ("unlock", FailKind::Newer) => self.unreadable_now(ctx, UnreadableKind::Newer),
            ("unlock", FailKind::Damaged) => self.unreadable_now(ctx, UnreadableKind::Damaged),
            ("unlock", kind) => {
                if kind == FailKind::HelloReset {
                    self.hello.slot = false;
                    self.hello.stale = true;
                }
                self.card.error = Some(fail.text);
            }
            ("save", kind) => {
                if kind == FailKind::Changed {
                    self.banners.changed = true;
                    self.refresh(ctx);
                }
                if let Some(form) = self.edit.as_mut() {
                    form.error = Some(fail.text);
                    form.saving = false;
                }
            }
            ("import", _) => self.import.failed(fail.text),
            ("passphrase", _) => self.error = Some(fail.text),
            ("restore", _) => self.recover.error = Some(fail.text),
            ("decide", _) => {
                self.decided();
                self.toasts.info(fail.text, now);
            }
            (_, FailKind::Changed) => {
                self.banners.changed = true;
                self.refresh(ctx);
            }
            _ => self.toasts.info(fail.text, now),
        }
    }

    fn unreadable_now(&mut self, ctx: &egui::Context, kind: UnreadableKind) {
        self.unreadable = Some(kind);
        self.card.pass.clear();
        let folder = std::path::PathBuf::from(self.folder.trim());
        self.run(ctx, Job::Candidates { folder });
    }
}
