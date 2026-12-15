//! The guard thread's brain: settle, identify, arm, decide, lock, clear the vault session.
//!
//! `Guard` has no threads and no egui types. It is driven by device events and timers with the
//! caller's clock (`now`), so tests run it with fake time and a fake device source, and the hub
//! thread runs it with `recv_timeout(next deadline)`. Nothing here waits on the UI loop.
//!
//! Identification and the run queue are in `guard_ident.rs` and `guard_run.rs`.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sweeploom_devices::{DeviceEvent, Ident};

use super::guard_run::Queued;
use super::hub::Detail;
use super::locker::Locker;
use super::state::{DriveState, KeyDrive, RunRequest, Settings};
use super::{DriveId, DriveRow, VaultSignal};

/// One lock per removal: the interface, broadcast and handle paths all report it.
pub(super) const DEBOUNCE: Duration = Duration::from_secs(2);

/// Where the guard reads the outside world. Real: `sweeploom_devices`; tests: a fake source.
pub(crate) trait Backend: Send {
    /// Read one volume (a few milliseconds, no scan).
    fn identify(&self, guid: &str) -> io::Result<Ident>;
    /// The marker id on the volume, if `.sweeploom-sync/drive.json` has one.
    fn marker(&self, guid: &str) -> Option<String>;
    /// GUID paths of the volumes present now.
    fn present(&self) -> Vec<String>;
    /// The volume that holds a folder.
    fn guid_of(&self, path: &Path) -> Option<String>;
    /// Replace the set of volumes with their own handle registration.
    fn watch_handles(&self, guids: Vec<String>);
}

/// Deletes the vault session files (`Layout::clear_session`); the GUI is not involved.
pub(crate) type SessionClear = Box<dyn Fn() -> io::Result<()> + Send>;

/// Drives, settings and the vault folder, as the GUI last said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Config {
    pub settings: Settings,
    pub drives: Vec<KeyDrive>,
    /// Where the vault lives; its volume's removal always clears the session.
    pub vault_folder: Option<PathBuf>,
}

/// What the guard wants done outside itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Out {
    /// A vault lock already happened here; the GUI clears its memory.
    Vault(VaultSignal),
    /// A toast: test mode or a closed gate.
    Notice(String),
    /// A line for `drive-sync.log`.
    Log(String),
    /// A run for the worker.
    Run(RunRequest),
    /// A drive became sure on this arrival (its volume path): strip its old vault copies.
    Strip(DriveId, String),
    /// The event, for subscribers (Disks).
    Event(DeviceEvent),
    /// A person said "use it" for a copy of a drive: the GUI stores this serial number.
    Adopt(DriveId, u32),
    /// Rows changed: repaint.
    Changed,
}

/// A volume the guard has seen.
pub(super) enum Vol {
    Settling {
        arrived: Instant,
        next: Instant,
    },
    /// BitLocker-locked; re-checked until `next` is `None`.
    Locked {
        since: Instant,
        next: Option<Instant>,
    },
    Known {
        ident: Ident,
        marker: Option<String>,
    },
}

pub(crate) struct Guard {
    pub(super) backend: Box<dyn Backend>,
    pub(super) locker: Box<dyn Locker>,
    pub(super) clear: SessionClear,
    pub(super) cfg: Config,
    pub(super) states: Vec<DriveState>,
    pub(super) vols: HashMap<String, Vol>,
    pub(super) vault_volume: Option<String>,
    pub(super) session_locked: bool,
    pub(super) resumed_at: Option<Instant>,
    pub(super) display_on_at: Option<Instant>,
    display_off: bool,
    pub(super) query_remove: HashMap<String, Instant>,
    pub(super) last_removal: HashMap<String, Instant>,
    pub(super) queue: VecDeque<Queued>,
    pub(super) running: Option<DriveId>,
    pub(super) busy: HashSet<String>,
    pub(super) confirmed: HashSet<String>,
    /// (drive id, volume) pairs answered "Not this drive" since the volume arrived.
    pub(super) declined: HashSet<(String, String)>,
    /// Volumes present when SweepLoom started: armed at once, auto-start after the grace.
    pub(super) initial: HashSet<String>,
    pub(super) started: Instant,
    pub(super) armed_set: Vec<String>,
    out: Vec<Out>,
}

impl Guard {
    pub(super) fn push(&mut self, out: Out) {
        self.out.push(out);
    }

    pub(super) fn log(&mut self, line: String) {
        self.out.push(Out::Log(line));
    }

    pub(super) fn blank(
        backend: Box<dyn Backend>,
        locker: Box<dyn Locker>,
        clear: SessionClear,
        cfg: Config,
        now: Instant,
    ) -> Self {
        let states = cfg.drives.iter().map(|_| DriveState::new()).collect();
        Self {
            backend,
            locker,
            clear,
            cfg,
            states,
            vols: HashMap::new(),
            vault_volume: None,
            session_locked: false,
            resumed_at: None,
            display_on_at: None,
            display_off: false,
            query_remove: HashMap::new(),
            last_removal: HashMap::new(),
            queue: VecDeque::new(),
            running: None,
            busy: HashSet::new(),
            confirmed: HashSet::new(),
            declined: HashSet::new(),
            initial: HashSet::new(),
            started: now,
            armed_set: Vec::new(),
            out: Vec::new(),
        }
    }

    /// The rows and details the GUI mirrors.
    pub(crate) fn snapshot(&self) -> (Vec<DriveRow>, Vec<Detail>) {
        let pairs = self.states.iter().zip(&self.cfg.drives);
        let rows = pairs.clone().map(|(state, key)| state.row(key)).collect();
        let details = pairs
            .map(|(state, key)| Detail {
                id: key.id.clone(),
                signal: state.signal,
                note: state.note.clone(),
                guid_path: state.guid.clone(),
                ident: state.ident.clone(),
            })
            .collect();
        (rows, details)
    }

    /// Take what the guard wants done outside itself.
    pub(crate) fn drain(&mut self) -> Vec<Out> {
        std::mem::take(&mut self.out)
    }

    /// Delete the vault session now (the GUI is not involved), and say so in the log.
    pub(super) fn clear_vault(&mut self, why: &str) {
        match (self.clear)() {
            Ok(()) => self.log(format!("vault session cleared: {why}")),
            Err(error) => self.log(format!(
                "vault session could not be cleared ({why}): {error}"
            )),
        }
    }

    /// One device or session event, at `now`.
    pub(crate) fn event(&mut self, event: DeviceEvent, now: Instant) {
        self.push(Out::Event(event.clone()));
        match event {
            DeviceEvent::Arrived(guid) => self.arrived(guid, now),
            DeviceEvent::QueryRemove(guid) => {
                self.query_remove.insert(guid, now);
            }
            DeviceEvent::RemoveFailed(guid) => {
                self.query_remove.remove(&guid);
            }
            DeviceEvent::Removed(guid) | DeviceEvent::MediaRemoved(guid) => {
                self.removed(&guid, now);
            }
            DeviceEvent::VolumeLock(_) | DeviceEvent::VolumeUnlock(_) => {}
            DeviceEvent::SessionLocked => {
                self.session_locked = true;
                self.vault_on_os_event(VaultSignal::OsLocked, "Windows locked");
                self.push(Out::Changed);
            }
            DeviceEvent::SessionUnlocked => {
                self.session_locked = false;
                self.try_start(now);
                self.push(Out::Changed);
            }
            DeviceEvent::Suspend => self.vault_on_os_event(VaultSignal::Sleep, "the PC sleeps"),
            DeviceEvent::Resume => self.resumed_at = Some(now),
            DeviceEvent::DisplayOff => self.display_off = true,
            DeviceEvent::DisplayOn => {
                if self.display_off {
                    self.display_on_at = Some(now);
                }
                self.display_off = false;
            }
        }
    }

    fn vault_on_os_event(&mut self, signal: VaultSignal, why: &str) {
        if self.cfg.settings.vault_on_os_lock {
            self.clear_vault(why);
            self.push(Out::Vault(signal));
        }
    }
}
