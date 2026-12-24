//! The Vault screen's state. Everything a frame draws is here; the work runs in `vault_jobs`.
//!
//! Secrets are never fields of this struct except inside `Zeroizing` holders: the revealed fields
//! (`reveal`), the passphrase boxes (`card`), the edit form (`edit`) and the TOTP seed (`detail`).

use std::sync::Arc;
use std::time::Instant;

use sweeploom_vault::ItemSummary;

use super::api::{Probe, RealApi, VaultApi};
pub(super) use super::status::{Cfg, Data, Dialog, HelloState};
use super::{approvals, detail, edit, generator, import, jobs, lock, pins, recover, reveal};
use super::{empty, toast, view};
use crate::screens::vault_clip::ClipHold;

pub(crate) use super::status::{LockReason, UnreadableKind, VaultFake, VaultStatus};

#[cfg(test)]
#[path = "vault_state_tests.rs"]
mod tests;

/// Form state for the Vault screen.
pub struct VaultScreen {
    /// Sync pins when the vault folder appears.
    pub watch: bool,
    pub(super) api: Arc<dyn VaultApi>,
    pub(super) fake: bool,
    pub(super) loaded: bool,
    /// The first folder/session answer arrived; until then NoVault would be a guess.
    pub(super) settled: bool,
    pub(super) folder: String,
    pub(super) probe: Probe,
    pub(super) unreadable: Option<UnreadableKind>,
    pub(super) unlocked: bool,
    pub(super) locks_at: Option<Instant>,
    pub(super) next_check: Option<Instant>,
    pub(super) last_touch: Option<Instant>,
    pub(super) drawn_frame: u64,
    pub(super) lock_note: Option<String>,
    pub(super) error: Option<String>,
    pub(super) note: String,
    pub(super) data: Data,
    pub(super) view: view::View,
    pub(super) detail: detail::Detail,
    pub(super) edit: Option<edit::Form>,
    pub(super) reveal: reveal::Revealed,
    pub(super) generator: generator::Gen,
    pub(super) import: import::Import,
    pub(super) toasts: toast::Toasts,
    pub(super) banners: empty::Banners,
    pub(super) approvals: approvals::Approvals,
    pub(super) recover: recover::Recover,
    pub(super) pins: pins::Pins,
    pub(super) card: lock::Card,
    pub(super) runner: jobs::Runner,
    pub(super) clip: Option<ClipHold>,
    pub(super) hello: HelloState,
    pub(super) dialog: Option<Dialog>,
    pub(super) pass_form: super::dialogs::PassForm,
    pub(super) cfg: Cfg,
    /// The main window's HWND, kept for capture exclusion.
    pub(super) hwnd: Option<isize>,
}

impl Default for VaultScreen {
    fn default() -> Self {
        Self::with_api(Arc::new(RealApi::new()))
    }
}

impl VaultScreen {
    /// A screen on another backend (tests and fake mode).
    pub(super) fn with_api(api: Arc<dyn VaultApi>) -> Self {
        Self {
            watch: false,
            api,
            fake: false,
            loaded: false,
            settled: false,
            folder: String::new(),
            probe: Probe::Present,
            unreadable: None,
            unlocked: false,
            locks_at: None,
            next_check: None,
            last_touch: None,
            drawn_frame: 0,
            lock_note: None,
            error: None,
            note: String::new(),
            data: Data::default(),
            view: view::View::default(),
            detail: detail::Detail::default(),
            edit: None,
            reveal: reveal::Revealed::default(),
            generator: generator::Gen::default(),
            import: import::Import::default(),
            toasts: toast::Toasts::default(),
            banners: empty::Banners::default(),
            approvals: approvals::Approvals::default(),
            recover: recover::Recover::default(),
            pins: pins::Pins::default(),
            card: lock::Card::default(),
            runner: jobs::Runner::default(),
            clip: None,
            hello: HelloState::default(),
            dialog: None,
            pass_form: super::dialogs::PassForm::default(),
            cfg: Cfg::default(),
            hwnd: None,
        }
    }

    /// Never reads the disk, never spawns a thread: for tests that draw screens.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn for_tests() -> Self {
        let mut screen = Self::with_api(Arc::new(super::api::NoApi));
        screen.loaded = true;
        screen.settled = true;
        screen.fake = true;
        screen
    }

    /// The state the Items tab, the tray panel and the shortcuts read.
    pub(crate) fn status(&self) -> VaultStatus {
        if self.unlocked {
            VaultStatus::Unlocked {
                locks_in: self
                    .locks_at
                    .map(|at| at.saturating_duration_since(Instant::now())),
            }
        } else if !self.settled && self.folder.trim().is_empty() {
            VaultStatus::Loading
        } else if self.runner.unlocking() {
            VaultStatus::Unlocking
        } else if self.folder.trim().is_empty() {
            VaultStatus::NoVault
        } else if let Some(kind) = self.unreadable {
            VaultStatus::Unreadable(kind)
        } else {
            match self.probe {
                Probe::Missing => VaultStatus::Missing,
                Probe::NoFile => VaultStatus::FileMissing,
                Probe::Present => VaultStatus::Locked,
            }
        }
    }

    /// True while a vault job is running or queued.
    pub(crate) fn busy(&self) -> bool {
        self.runner.busy()
    }

    /// An unsaved edit form or a vault modal is open, so Ctrl+Tab and Ctrl+1..9 must wait.
    pub(crate) fn blocks_shortcuts(&self) -> bool {
        self.edit.as_ref().is_some_and(|form| form.dirty())
            || self.dialog.is_some()
            || self.import.is_open()
            || self.detail.large.is_some()
    }

    /// Re-read the session and the folder on the next frame.
    pub(crate) fn reload(&mut self) {
        self.loaded = false;
    }

    /// Lock the vault now. The session file is always cleared, even when this screen shows
    /// Locked: another process (the CLI, a second window) may have unlocked it.
    pub(crate) fn lock_now(&mut self, why: LockReason) {
        self.api.lock();
        if !self.unlocked {
            return;
        }
        self.forget();
        self.lock_note = match why {
            LockReason::User | LockReason::Quit => None,
            LockReason::Idle => Some("Locked after being idle.".to_owned()),
            LockReason::OsLock | LockReason::Sleep => {
                Some(format!("Locked because {}.", crate::os_words::os_lock()))
            }
            LockReason::DriveRemoved => Some("Locked: a drive was removed.".to_owned()),
        };
    }

    /// Clear everything a locked vault must not hold in memory.
    pub(super) fn forget(&mut self) {
        self.unlocked = false;
        self.locks_at = None;
        self.next_check = None;
        self.data = Data {
            usage: std::mem::take(&mut self.data.usage),
            ..Data::default()
        };
        self.detail = detail::Detail::default();
        self.edit = None;
        self.reveal.clear();
        self.generator.close();
        self.import.close();
        self.toasts.clear();
        self.banners = empty::Banners::default();
        self.approvals = approvals::Approvals::default();
        self.dialog = None;
        self.pass_form = super::dialogs::PassForm::default();
        self.card = lock::Card::default();
        if let Some(hold) = self.clip.take() {
            hold.release();
        }
        self.error = None;
    }

    /// How many secrets are on screen, for capture exclusion (A.8).
    pub(super) fn secrets_on_screen(&self) -> usize {
        let totp = usize::from(self.unlocked && self.detail.has_totp());
        let eyes = self.edit.as_ref().map_or(0, edit::Form::eyes_on);
        let large = usize::from(self.detail.large.is_some());
        self.reveal.count()
            + totp
            + eyes
            + large
            + self.generator.preview_shown()
            + self.import.shown()
    }

    /// The selected item's summary.
    pub(super) fn selected_summary(&self) -> Option<&ItemSummary> {
        let name = self.data.selected.as_deref()?;
        self.data.summaries.iter().find(|item| item.name == name)
    }

    /// Choose an item: everything shown for the old one goes.
    pub(super) fn select(&mut self, name: Option<String>) {
        if self.data.selected == name {
            return;
        }
        self.reveal.clear();
        self.detail = detail::Detail::default();
        self.data.selected = name;
    }
}

impl Drop for VaultScreen {
    fn drop(&mut self) {
        if let Some(hold) = self.clip.take() {
            hold.release();
        }
        self.reveal.clear();
    }
}
