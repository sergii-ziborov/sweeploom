//! The guard thread (`hub.rs`) wired into the page: it starts when something needs it, gets the
//! settings, and the page takes back rows, GUIDs, runs, vault signals, notices and log lines.
//! The worker tells the guard how every run ends, so the guard's one-run-at-a-time queue moves.
//!
//! Only the real `Drives::new` sets `enabled`: tests, fake shots and the App Store edition never
//! start a device listener, and `lock_workstation` stays behind the gates in `locker.rs`.

use std::io;
use std::sync::Arc;

use crossbeam_channel::{Receiver, Sender, unbounded};
use eframe::egui;
use sweeploom_devices::DeviceEvent;

use super::guard::Config;
use super::hub::{Hub, ListenNeeds};
use super::state::{KeyDrive, RunStatus, Settings};
use super::{DriveId, DriveRow, Drives, VaultSignal, flow};
use crate::prefs::Prefs;
use crate::theme::Tone;

/// The hub and what the page remembers about it.
#[derive(Default)]
pub(super) struct Link {
    /// This `Drives` may start the guard thread.
    pub enabled: bool,
    hub: Option<Hub>,
    /// The settings the guard last got.
    sent: Option<Config>,
    /// Receivers (Disks) that wait for the hub to exist.
    subs: Vec<Sender<DeviceEvent>>,
    subscribed: bool,
    /// The drive and percent last told to the guard.
    pct: Option<(String, u8)>,
    /// The thread could not start; do not try again every frame.
    failed: bool,
}

/// Everything the page takes from the hub in one frame.
struct Pulled {
    rows: Vec<DriveRow>,
    guids: Vec<(String, String)>,
    runs: Vec<super::state::RunRequest>,
    strips: Vec<(DriveId, String)>,
    adopted: Vec<(DriveId, u32)>,
    vault: Vec<VaultSignal>,
    notices: Vec<String>,
    log: Vec<String>,
    locked: bool,
}

impl Link {
    /// The guard thread is running.
    pub(super) fn active(&self) -> bool {
        self.hub.is_some()
    }

    /// Tell the guard how a run is going.
    pub(super) fn report(&self, id: &str, status: RunStatus) {
        if let Some(hub) = &self.hub {
            hub.run_status(DriveId(id.to_owned()), status);
        }
    }

    /// Ask the guard to sync one drive, or every connected drive.
    pub(super) fn sync_now(&self, id: Option<&DriveId>) {
        if let Some(hub) = &self.hub {
            hub.sync_now(id.cloned());
        }
    }

    /// "Use this drive?" answered yes: the guard writes the marker and treats the drive as sure.
    pub(super) fn confirm(&self, id: DriveId) {
        if let Some(hub) = &self.hub {
            hub.confirm(id);
        }
    }

    /// "Not this drive" answered: the guard forgets the volume until it is plugged in again.
    pub(super) fn decline(&self, id: DriveId) {
        if let Some(hub) = &self.hub {
            hub.decline(id);
        }
    }

    /// Device events for another part of the app; the guard thread is the only watcher.
    pub(super) fn subscribe(&mut self) -> Receiver<DeviceEvent> {
        let (tx, rx) = unbounded();
        if self.enabled {
            self.subscribed = true;
            self.subs.push(tx);
        }
        rx
    }

    /// A link over a hub made with a fake device source.
    #[cfg(test)]
    pub(super) fn with_hub(hub: Hub) -> Self {
        Self {
            enabled: true,
            hub: Some(hub),
            ..Self::default()
        }
    }
}

/// The settings the guard needs, from the page and the preferences.
pub(super) fn config_of(drives: &Drives, prefs: &Prefs) -> Config {
    Config {
        settings: Settings::from_prefs(prefs),
        drives: drives
            .cfg
            .drives
            .iter()
            .map(KeyDrive::from_config)
            .collect(),
        vault_folder: (drives.vault_file)().and_then(|file| file.parent().map(ToOwned::to_owned)),
    }
}

/// True when the vault folder is on a drive other than the system drive.
fn vault_off_system_drive(cfg: &Config) -> bool {
    let letter = |text: &str| text.chars().next().map(|c| c.to_ascii_uppercase());
    let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned());
    cfg.vault_folder.as_ref().is_some_and(|folder| {
        let folder = folder.to_string_lossy();
        folder.chars().nth(1) == Some(':') && letter(&folder) != letter(&system)
    })
}

fn needs_of(drives: &Drives, prefs: &Prefs, cfg: &Config) -> ListenNeeds {
    ListenNeeds {
        drives_configured: !drives.cfg.drives.is_empty(),
        vault_lock_on_os_lock: prefs.vault.vault_lock_on_os_lock,
        vault_on_removable_volume: vault_off_system_drive(cfg),
        subscriber: drives.link.subscribed,
    }
}

fn start(drives: &mut Drives, ctx: &egui::Context, cfg: &Config) {
    let clear = Box::new(|| {
        sweeploom_vault::Layout::current()
            .clear_session()
            .map_err(|error| io::Error::other(error.to_string()))
    });
    let ctx = ctx.clone();
    let repaint = Arc::new(move || ctx.request_repaint());
    match Hub::start_real(cfg.clone(), clear, repaint) {
        Ok(hub) => {
            drives.link.hub = Some(hub);
            drives.link.sent = Some(cfg.clone());
        }
        Err(error) => {
            drives.link.failed = true;
            drives
                .log
                .line(&format!("listening could not start: {error}"));
        }
    }
}

fn pull(drives: &Drives) -> Option<Pulled> {
    let hub = drives.link.hub.as_ref()?;
    let rows = hub.rows();
    let guids = drives
        .cfg
        .drives
        .iter()
        .filter_map(|drive| {
            let id = DriveId(drive.id.clone());
            let path = hub.detail(&id)?.guid_path?;
            Some((drive.id.clone(), path))
        })
        .collect();
    Some(Pulled {
        rows,
        guids,
        runs: hub.take_runs(),
        strips: hub.take_strips(),
        adopted: hub.take_adopted(),
        vault: hub.take_vault_events(),
        notices: hub.take_notices(),
        log: hub.take_log(),
        locked: hub.session_locked(),
    })
}

/// One frame of the link: start or stop the thread, send the settings, take what it has.
pub(super) fn pump(drives: &mut Drives, ctx: &egui::Context, prefs: &Prefs) {
    if !drives.link.enabled || drives.link.failed {
        return;
    }
    let cfg = config_of(drives, prefs);
    if !needs_of(drives, prefs, &cfg).any() {
        if drives.link.hub.take().is_some() {
            drives.link.sent = None;
            drives.hub.clear();
        }
        return;
    }
    if drives.link.hub.is_none() {
        start(drives, ctx, &cfg);
    }
    let Some(hub) = &drives.link.hub else {
        return;
    };
    for tx in std::mem::take(&mut drives.link.subs) {
        hub.subscribe_with(tx);
    }
    if drives.link.sent.as_ref() != Some(&cfg) {
        hub.set_config(cfg.clone());
        drives.link.sent = Some(cfg);
    }
    if let Some(pulled) = pull(drives) {
        apply(drives, pulled);
    }
    tell_progress(drives);
}

fn apply(drives: &mut Drives, pulled: Pulled) {
    drives.apply_hub_rows(pulled.rows);
    drives.set_windows_locked(pulled.locked);
    for (id, path) in pulled.guids {
        drives.set_guid(&DriveId(id), &path);
    }
    for (id, serial) in pulled.adopted {
        super::rows::adopt_serial(drives, &id, serial);
    }
    for signal in pulled.vault {
        drives.push_vault_signal(signal);
    }
    for text in pulled.notices {
        flow::toast(drives, text, Tone::Caution);
    }
    for line in pulled.log {
        drives.log.line(&line);
    }
    // Before the runs: the strip goes first in the worker's queue.
    for (id, guid) in pulled.strips {
        drives.set_guid(&id, &guid);
        super::strip_note::request_strip(drives, &id.0);
    }
    for run in pulled.runs {
        drives.set_guid(&run.drive, &run.guid_path);
        let id = run.drive.0;
        if !flow::request_sync(drives, &id, false, None) {
            drives.link.report(&id, RunStatus::Finished { done: false });
        }
    }
}

fn tell_progress(drives: &mut Drives) {
    let Some(run) = &drives.worker.running else {
        return;
    };
    let now = (run.drive.clone(), run.pct());
    if drives.link.pct.as_ref() != Some(&now) {
        drives.link.report(&now.0, RunStatus::Running(now.1));
        drives.link.pct = Some(now);
    }
}

/// A sync command of the worker ended: the guard may start the next run.
pub(super) fn finished(drives: &mut Drives, id: &str, status: RunStatus) {
    drives.link.pct = None;
    drives.link.report(id, status);
}
