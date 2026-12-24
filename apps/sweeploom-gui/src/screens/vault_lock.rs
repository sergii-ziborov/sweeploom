//! The first-run, locked and missing cards (A.8). Unavailable unlock methods are not drawn; a wrong
//! passphrase shakes the field and says so once; five failures add a 2-second delay.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use eframe::egui::{self};
use zeroize::Zeroizing;

use super::jobs::Job;
use super::state::VaultScreen;

/// Failures before each try waits.
const DELAY_AFTER: u32 = 5;

/// What the person typed into the cards.
pub(crate) struct Card {
    pub(super) pass: Zeroizing<String>,
    pub(super) repeat: Zeroizing<String>,
    pub(super) show: bool,
    pub(super) hello_create: bool,
    pub(super) fails: u32,
    pub(super) next_try: Option<Instant>,
    pub(super) shake: u8,
    pub(super) refused: bool,
    pub(super) error: Option<String>,
    pub(super) new_folder: String,
    pub(super) create_new: bool,
    pub(super) pick: Option<Receiver<std::io::Result<Option<PathBuf>>>>,
    pub(super) pick_for_new: bool,
}

impl Default for Card {
    fn default() -> Self {
        Self {
            pass: Zeroizing::default(),
            repeat: Zeroizing::default(),
            show: false,
            hello_create: true,
            fails: 0,
            next_try: None,
            shake: 0,
            refused: false,
            error: None,
            new_folder: String::new(),
            create_new: false,
            pick: None,
            pick_for_new: false,
        }
    }
}

impl Card {
    /// The passphrase was wrong.
    pub(super) fn refused(&mut self, now: Instant) {
        self.refused = true;
        self.fails += 1;
        self.shake = 3;
        self.pass.clear();
        if self.fails >= DELAY_AFTER {
            self.next_try = Some(now + Duration::from_secs(2));
        }
    }

    /// Seconds to wait before the next try, rounded up.
    pub(super) fn wait_s(&self, now: Instant) -> u64 {
        self.next_try.map_or(0, |at| {
            at.saturating_duration_since(now).as_secs_f32().ceil() as u64
        })
    }
}

impl VaultScreen {
    /// Open with the typed passphrase.
    pub(super) fn submit_unlock(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        if self.card.pass.is_empty() || self.busy() || self.card.wait_s(now) > 0 {
            return;
        }
        self.card.refused = false;
        self.card.error = None;
        let pass = Zeroizing::new(self.card.pass.to_string());
        let folder = PathBuf::from(self.folder.trim());
        let idle = self.cfg.idle;
        self.run(ctx, Job::Unlock { folder, pass, idle });
    }

    /// Create a vault in the new-folder box.
    pub(super) fn submit_create(&mut self, ctx: &egui::Context) {
        let card = &self.card;
        if card.new_folder.trim().is_empty()
            || card.pass.is_empty()
            || *card.pass != *card.repeat
            || self.busy()
        {
            return;
        }
        let hello = card.hello_create && self.hello.supported == Some(true);
        let job = Job::Create {
            folder: PathBuf::from(card.new_folder.trim()),
            pass: Zeroizing::new(card.pass.to_string()),
            idle: self.cfg.idle,
            hello,
        };
        self.folder = self.card.new_folder.trim().to_owned();
        self.card.create_new = false;
        self.run(ctx, job);
    }

    /// Ask the OS for a folder; the answer comes through `card.pick`.
    pub(super) fn pick_folder(&mut self, app_grant: Option<PathBuf>, for_new: bool) {
        if let Some(path) = app_grant {
            self.chosen(path, for_new);
            return;
        }
        let start = std::path::Path::new(self.folder.trim());
        let start = start.is_dir().then_some(start);
        self.card.pick = crate::edition::pick_folder_async(
            "Choose the folder that holds the encrypted vault.",
            start,
        );
        self.card.pick_for_new = for_new;
    }

    /// A folder was chosen.
    pub(super) fn chosen(&mut self, path: PathBuf, for_new: bool) {
        let text = path.display().to_string();
        if for_new {
            self.card.new_folder = text;
            return;
        }
        self.probe = self.api.probe(&path);
        let saved = if self.fake {
            Ok(())
        } else {
            self.api.use_folder(&path)
        };
        self.folder = text;
        self.unreadable = None;
        self.card.error = saved.err().map(|fail| fail.text);
        if self.probe == super::api::Probe::NoFile {
            self.recover.candidates = self.api.candidates(&path);
        }
    }

    /// Take the folder picker's answer, if it has come.
    pub(super) fn poll_pick(&mut self) -> bool {
        let Some(rx) = self.card.pick.clone() else {
            return false;
        };
        match rx.try_recv() {
            Ok(answer) => {
                self.card.pick = None;
                if let Ok(Some(path)) = answer {
                    let for_new = self.card.pick_for_new;
                    self.chosen(path, for_new);
                }
                false
            }
            Err(crossbeam_channel::TryRecvError::Empty) => true,
            Err(crossbeam_channel::TryRecvError::Disconnected) => {
                self.card.pick = None;
                false
            }
        }
    }
}

#[cfg(test)]
#[path = "vault_lock_tests.rs"]
mod tests;
