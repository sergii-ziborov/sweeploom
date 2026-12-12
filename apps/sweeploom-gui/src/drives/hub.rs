//! The hub: the `sweeploom-drive-guard` thread and what the GUI reads from it.
//!
//! The thread blocks on a channel with `recv_timeout(next deadline)`, so settling, identification,
//! arming and the lock all run without the egui loop. The GUI only mirrors `DriveRow`s and calls
//! `ctx.request_repaint()` through the `repaint` callback when a row changed. No egui types here.

use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, unbounded};
use sweeploom_devices::{DeviceEvent, Ident};

use super::guard::{Backend, Config, Guard, Out, SessionClear};
use super::lock_rule::{ArmSignal, LockInputs, decide, simulation_text};
use super::locker::{Locker, runtime_locker};
use super::state::{RunRequest, RunStatus, Settings, tooltip};
use super::{DriveId, DriveRow, VaultSignal};

type Repaint = Arc<dyn Fn() + Send + Sync>;

/// Why a hub is wanted (F.2): any of these starts listening.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ListenNeeds {
    pub drives_configured: bool,
    pub vault_lock_on_os_lock: bool,
    pub vault_on_removable_volume: bool,
    pub subscriber: bool,
}

impl ListenNeeds {
    pub(crate) fn any(self) -> bool {
        self.drives_configured
            || self.vault_lock_on_os_lock
            || self.vault_on_removable_volume
            || self.subscriber
    }
}

enum Msg {
    Event(DeviceEvent),
    Config(Config),
    SyncNow(Option<DriveId>),
    Run(DriveId, RunStatus),
    Busy(String, bool),
    Confirm(DriveId),
    Subscribe(Sender<DeviceEvent>),
    Stop,
}

/// What the guard knows about one drive beyond its row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Detail {
    pub id: DriveId,
    /// Which Windows signal fires the lock for this drive.
    pub signal: ArmSignal,
    /// "Drive serial changed...", "Use this drive for ...?", and so on.
    pub note: Option<String>,
    pub guid_path: Option<String>,
    pub ident: Option<Ident>,
}

#[derive(Default)]
struct Shared {
    rows: Vec<DriveRow>,
    details: Vec<Detail>,
    settings: Option<Settings>,
    session_locked: bool,
    vault: Vec<VaultSignal>,
    runs: Vec<RunRequest>,
    notices: Vec<String>,
    logs: Vec<String>,
}

fn held(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The guard thread and its mailbox.
pub(crate) struct Hub {
    tx: Sender<Msg>,
    shared: Arc<Mutex<Shared>>,
    thread: Option<JoinHandle<()>>,
}

impl Hub {
    /// Start the real thing: the OS device source, the runtime locker (real only when every
    /// gate is open) and the real session clear.
    pub(crate) fn start_real(
        cfg: Config,
        clear: SessionClear,
        repaint: Repaint,
    ) -> io::Result<Self> {
        Self::start_with(
            |sink| Ok(Box::new(super::backend::SysBackend::start(sink)?) as Box<dyn Backend>),
            runtime_locker(),
            clear,
            cfg,
            repaint,
        )
    }

    /// Start with a device source made from the event sink, a locker and a session clear.
    pub(crate) fn start_with(
        make: impl FnOnce(super::backend::Sink) -> io::Result<Box<dyn Backend>>,
        locker: Box<dyn Locker>,
        clear: SessionClear,
        cfg: Config,
        repaint: Repaint,
    ) -> io::Result<Self> {
        let (tx, rx) = unbounded();
        let events = tx.clone();
        let backend = make(Box::new(move |event| {
            let _ = events.send(Msg::Event(event));
        }))?;
        let shared = Arc::new(Mutex::new(Shared::default()));
        let mirror = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("sweeploom-drive-guard".to_owned())
            .spawn(move || {
                let guard = Guard::new(backend, locker, clear, cfg, Instant::now());
                run(guard, &rx, &mirror, &repaint);
            })?;
        Ok(Self {
            tx,
            shared,
            thread: Some(thread),
        })
    }

    /// New drives, settings or vault folder.
    pub(crate) fn set_config(&self, cfg: Config) {
        let _ = self.tx.send(Msg::Config(cfg));
    }

    /// Every configured drive, as the guard last published.
    pub(crate) fn rows(&self) -> Vec<DriveRow> {
        held(&self.shared).rows.clone()
    }

    /// Notes, signal and volume of one drive.
    pub(crate) fn detail(&self, id: &DriveId) -> Option<Detail> {
        held(&self.shared)
            .details
            .iter()
            .find(|d| d.id == *id)
            .cloned()
    }

    /// Vault locks the guard thread already did, to clear the GUI's memory.
    pub(crate) fn take_vault_events(&self) -> Vec<VaultSignal> {
        std::mem::take(&mut held(&self.shared).vault)
    }

    /// Runs for the worker, in order.
    pub(crate) fn take_runs(&self) -> Vec<RunRequest> {
        std::mem::take(&mut held(&self.shared).runs)
    }

    /// Toasts (test mode, closed gate).
    pub(crate) fn take_notices(&self) -> Vec<String> {
        std::mem::take(&mut held(&self.shared).notices)
    }

    /// Lines for `drive-sync.log` (lock decisions, vault clears, run starts).
    pub(crate) fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut held(&self.shared).logs)
    }

    /// Sync now: one drive (first in the queue) or every connected drive.
    pub(crate) fn sync_now(&self, id: Option<DriveId>) {
        let _ = self.tx.send(Msg::SyncNow(id));
    }

    /// The worker reports a run.
    pub(crate) fn run_status(&self, id: DriveId, status: RunStatus) {
        let _ = self.tx.send(Msg::Run(id, status));
    }

    /// A pin sync (or another writer) holds or frees a volume.
    pub(crate) fn set_busy(&self, guid: String, on: bool) {
        let _ = self.tx.send(Msg::Busy(guid, on));
    }

    /// "Use this drive?" was answered yes.
    pub(crate) fn confirm(&self, id: DriveId) {
        let _ = self.tx.send(Msg::Confirm(id));
    }

    /// Device events for Disks and the vault hub; the one fan-out, never a second watcher.
    pub(crate) fn subscribe(&self) -> Receiver<DeviceEvent> {
        let (tx, rx) = unbounded();
        let _ = self.tx.send(Msg::Subscribe(tx));
        rx
    }

    /// The sync line of the tray tooltip.
    pub(crate) fn tooltip_part(&self) -> Option<String> {
        tooltip(&held(&self.shared).rows)
    }

    /// "Simulate removal...": what would happen now if this drive were pulled out. It runs the
    /// same `decide` with the guard's last state and never touches the locker.
    pub(crate) fn simulate_removal(&self, id: &DriveId) -> Option<String> {
        let shared = held(&self.shared);
        let row = shared.rows.iter().find(|row| row.id == *id)?;
        let signal = shared.details.iter().find(|d| d.id == *id)?.signal;
        let settings = shared.settings?;
        let decision = decide(&LockInputs {
            master: settings.master,
            armed: row.armed,
            test_mode: settings.test_mode,
            skip_safe_remove: false,
            query_remove_at: None,
            resumed_at: None,
            display_on_at: None,
            session_locked: shared.session_locked,
            now: Instant::now(),
        });
        Some(simulation_text(decision, signal))
    }
}

impl Drop for Hub {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(mut guard: Guard, rx: &Receiver<Msg>, shared: &Mutex<Shared>, repaint: &Repaint) {
    let mut subs: Vec<Sender<DeviceEvent>> = Vec::new();
    publish(&mut guard, shared, repaint, &mut subs);
    loop {
        let now = Instant::now();
        let got = match guard.next_deadline(now) {
            Some(at) => rx.recv_timeout(
                at.saturating_duration_since(now)
                    .max(Duration::from_millis(1)),
            ),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let now = Instant::now();
        match got {
            Ok(Msg::Stop) | Err(RecvTimeoutError::Disconnected) => break,
            Ok(Msg::Subscribe(tx)) => subs.push(tx),
            Ok(Msg::Event(event)) => guard.event(event, now),
            Ok(Msg::Config(cfg)) => guard.configure(cfg, now),
            Ok(Msg::SyncNow(id)) => guard.sync_now(id.as_ref(), now),
            Ok(Msg::Run(id, status)) => guard.run_status(&id, status, now),
            Ok(Msg::Busy(guid, on)) => guard.set_busy(&guid, on, now),
            Ok(Msg::Confirm(id)) => guard.confirm(&id, now),
            Err(RecvTimeoutError::Timeout) => {}
        }
        guard.timer(now);
        publish(&mut guard, shared, repaint, &mut subs);
    }
}

fn publish(
    guard: &mut Guard,
    shared: &Mutex<Shared>,
    repaint: &Repaint,
    subs: &mut Vec<Sender<DeviceEvent>>,
) {
    let outs = guard.drain();
    let (rows, details) = guard.snapshot();
    let mut wake = false;
    let mut state = held(shared);
    if state.rows != rows || state.details != details {
        (state.rows, state.details) = (rows, details);
        wake = true;
    }
    (state.settings, state.session_locked) = (Some(guard.cfg.settings), guard.session_locked);
    for out in outs {
        wake |= !matches!(out, Out::Log(_) | Out::Event(_));
        match out {
            Out::Vault(signal) => state.vault.push(signal),
            Out::Notice(text) => state.notices.push(text),
            Out::Log(line) => state.logs.push(line),
            Out::Run(request) => state.runs.push(request),
            Out::Event(event) => subs.retain(|tx| tx.send(event.clone()).is_ok()),
            Out::Changed => {}
        }
    }
    drop(state);
    if wake {
        repaint();
    }
}
