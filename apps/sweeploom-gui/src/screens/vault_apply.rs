//! What the UI thread does with a finished job: update the state, queue the follow-up work, and say
//! the one sentence the person needs. Nothing here blocks.

use std::time::Instant;

use eframe::egui;

use super::api::{Candidate, Fail, Probe, SessionState};
use super::jobs::{Done, Job};
use super::state::VaultScreen;

impl VaultScreen {
    /// Apply one result.
    pub(super) fn apply(&mut self, ctx: &egui::Context, done: Done) {
        match done {
            Done::Loaded {
                folder,
                probe,
                session,
                pins,
                slot,
                candidates,
                old,
            } => {
                self.banners.on_format(folder.as_deref(), old);
                self.on_loaded(ctx, (folder, probe, session), (pins, slot, candidates));
            }
            Done::Opened {
                created,
                hello_failed,
            } => self.on_opened(ctx, created, hello_failed),
            Done::Failed { label, fail } => self.on_failed(ctx, label, fail),
            Done::Candidates(list) => self.recover.candidates = list,
            other => self.apply_data(ctx, other),
        }
    }

    fn apply_data(&mut self, ctx: &egui::Context, done: Done) {
        let now = Instant::now();
        match done {
            Done::Summaries(list) => self.on_summaries(ctx, list),
            Done::Revealed {
                name,
                field,
                value,
                secs,
            } => self.reveal.show((&name, &field), value, secs, now),
            Done::Copied { label, hold } => {
                if let Some(old) = self.clip.replace(hold) {
                    old.release();
                }
                let secs = self.cfg.clip_s;
                self.toasts.info(
                    format!("Copied {label}. Clipboard clears in {secs} s."),
                    now,
                );
            }
            Done::TotpSeed { name, seed } => {
                if self.data.selected.as_deref() == Some(name.as_str()) {
                    self.detail.set_totp(&seed);
                }
            }
            Done::Detail {
                name,
                notes,
                created_ms,
            } => self.on_detail(&name, notes, created_ms),
            Done::FormSecret { name, field, value } => self.on_form_secret(&name, &field, value),
            Done::Saved(saved) => self.on_saved(ctx, saved),
            Done::Trashed { name, title } => {
                self.toasts.trashed(&name, &title, now);
                self.select(None);
                self.refresh(ctx);
            }
            Done::Changed(text) => {
                self.toasts.info(text, now);
                self.refresh(ctx);
            }
            Done::Purged(count) => {
                if count > 0 {
                    self.note = format!("Removed {count} old items from the trash.");
                }
            }
            other => self.apply_misc(ctx, other),
        }
    }

    fn apply_misc(&mut self, ctx: &egui::Context, done: Done) {
        let now = Instant::now();
        match done {
            Done::ImportParsed {
                label,
                rows,
                statuses,
            } => self.import.parsed(label, rows, statuses),
            Done::Imported(count) => {
                self.import.finished(count);
                self.banners.import_done = Some(count);
                self.refresh(ctx);
            }
            Done::Rekeyed(key) => {
                self.dialog = None;
                self.pass_form = Default::default();
                // A new key answers the offer to rotate it; a passphrase change alone does not.
                self.banners.rotated |= key;
                self.hello.slot = self.hello.slot && !key;
                let text = if key {
                    "Encryption key replaced. Set up Windows Hello again on each PC."
                } else {
                    "Passphrase changed."
                };
                self.toasts.info(text, now);
            }
            Done::HelloSlot(slot) => {
                self.hello.slot = slot;
                self.toasts.info(
                    if slot {
                        "Windows Hello is set up for this vault."
                    } else {
                        "Windows Hello removed from this vault."
                    },
                    now,
                );
            }
            Done::HelloSupported { key: yes, verifier } => {
                self.hello.supported = Some(yes);
                self.hello.verifier = Some(verifier);
                crate::quick_fill::set_hello_supported(yes);
            }
            Done::Pins(rows) => self.pins.rows = rows,
            Done::Note(text) => self.note = text,
            Done::Restored => {
                self.recover = Default::default();
                self.reload();
            }
            Done::Decided => self.decided(),
            _ => {}
        }
    }

    fn on_loaded(
        &mut self,
        ctx: &egui::Context,
        (folder, probe, session): (Option<std::path::PathBuf>, Probe, Option<SessionState>),
        (pins, slot, candidates): (Vec<String>, bool, Vec<Candidate>),
    ) {
        self.loaded = true;
        self.settled = true;
        self.error = None;
        if self.folder.trim().is_empty()
            && let Some(folder) = folder
        {
            self.folder = folder.display().to_string();
        }
        self.probe = probe;
        self.unreadable = None;
        self.pins.rows = pins;
        self.hello.slot = slot;
        self.recover.candidates = candidates;
        match session {
            Some(state) if !self.unlocked => {
                self.locks_at = state.locks_in.map(|left| Instant::now() + left);
                self.unlocked = true;
                self.after_unlock(ctx);
            }
            None if self.unlocked => self.forget(),
            _ => {}
        }
        if std::mem::take(&mut self.pins.attach) && self.unlocked {
            self.run(ctx, Job::SyncPins);
        }
    }

    fn on_opened(&mut self, ctx: &egui::Context, created: bool, hello_failed: Option<Fail>) {
        let now = Instant::now();
        self.unlocked = true;
        self.probe = Probe::Present;
        self.unreadable = None;
        self.lock_note = None;
        self.locks_at = self.cfg.idle.map(|left| now + left);
        if created {
            self.toasts.info("Vault created.", now);
            self.hello.slot = hello_failed.is_none() && self.card.hello_create;
        }
        if let Some(fail) = hello_failed {
            self.hello.notice = Some(fail.text);
        }
        self.after_unlock(ctx);
        if self.hello.stale {
            self.hello.stale = false;
            self.run(ctx, Job::HelloRemove);
        }
    }

    /// The vault just opened: purge old trash, load the list, start the timers.
    pub(super) fn after_unlock(&mut self, ctx: &egui::Context) {
        self.card = super::lock::Card::default();
        self.data.usage = super::usage::load();
        self.data.loading = true;
        self.run(ctx, Job::PurgeOld);
        self.refresh(ctx);
        self.run(ctx, Job::Pins);
        self.next_check = Some(Instant::now() + std::time::Duration::from_secs(10));
    }

    /// Ask for a fresh list.
    pub(super) fn refresh(&mut self, ctx: &egui::Context) {
        let old_days = self.cfg.old_days;
        self.run(ctx, Job::Summaries { old_days });
    }

    fn on_summaries(&mut self, ctx: &egui::Context, list: Vec<sweeploom_vault::ItemSummary>) {
        self.banners.check_upgrade();
        self.data.summaries = list;
        self.data.loading = false;
        self.data.ready = true;
        let gone = self
            .data
            .selected
            .as_ref()
            .is_some_and(|name| !self.data.summaries.iter().any(|item| &item.name == name));
        if gone {
            self.select(None);
        }
        self.request_detail(ctx);
    }

    fn on_detail(&mut self, name: &str, notes: zeroize::Zeroizing<String>, created_ms: i64) {
        if self.data.selected.as_deref() != Some(name) {
            return;
        }
        if let Some(form) = self.edit.as_mut()
            && form.name.as_deref() == Some(name)
            && form.notes_pending
        {
            form.notes = notes.clone();
            form.notes_pending = false;
        }
        self.detail.set_notes(notes, created_ms);
    }

    fn on_form_secret(&mut self, name: &str, field: &str, value: zeroize::Zeroizing<String>) {
        let Some(form) = self
            .edit
            .as_mut()
            .filter(|form| form.name.as_deref() == Some(name))
        else {
            return;
        };
        if let Some(slot) = form.fields.iter_mut().find(|slot| slot.id == field) {
            slot.value = value;
            slot.loaded = true;
            slot.eye = true;
        }
    }

    fn on_saved(&mut self, ctx: &egui::Context, saved: sweeploom_vault::Saved) {
        self.edit = None;
        self.reveal.clear();
        if let Some(path) = saved.migrated {
            self.banners.migrated = Some(path);
        }
        self.select(Some(saved.name));
        self.detail = Default::default();
        self.toasts.info("Saved.", Instant::now());
        self.refresh(ctx);
    }
}

#[path = "vault_apply_fail.rs"]
mod fail;
