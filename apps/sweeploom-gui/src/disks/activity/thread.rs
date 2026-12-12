//! The recorder's thread, `sweeploom-disk-activity`, and what it shares with the screen.
//!
//! It takes one reading at once (the baseline for the first rates), then sleeps in `Gate::wait`
//! (1 s while Activity is open, a minute in the background, not at all when paused) and reads at every
//! wake. The rings go to the screen through `Arc<Mutex<Shared>>`; the locks are short and the screen
//! copies what it draws. A panic is caught and shown as the "Could not read disk counters" state.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use eframe::egui;

use super::recorder::{Core, State, unix_now};
use super::series::Rings;
use crate::metrics_gate::{Gate, Who};

/// What the screen copies from the recorder.
#[derive(Clone)]
pub(super) struct Shared {
    /// Grows with every change.
    pub version: u64,
    /// Every disk's rings.
    pub series: Vec<Rings>,
    /// The recorder's state.
    pub state: State,
    /// This instance does not own the metrics folder: history is kept in memory only.
    pub memory_only: bool,
}

fn publish(shared: &Mutex<Shared>, core: &Core, version: u64) {
    let series = core.series();
    let mut guard = shared.lock().unwrap_or_else(PoisonError::into_inner);
    guard.version = version;
    guard.series = series;
    guard.state = core.state().clone();
    guard.memory_only = core.memory_only();
}

/// The recorder thread and what it shares with the screen.
pub(super) struct Handle {
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl Handle {
    /// Start the thread.
    pub(super) fn spawn(mut core: Core, gate: Gate, ctx: egui::Context) -> Self {
        let shared = Arc::new(Mutex::new(Shared {
            version: 0,
            series: Vec::new(),
            state: State::Running,
            memory_only: core.memory_only(),
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let (theirs, flag) = (shared.clone(), stop.clone());
        let join = std::thread::Builder::new()
            .name("sweeploom-disk-activity".into())
            .spawn(move || {
                let run = catch_unwind(AssertUnwindSafe(|| {
                    let mut version = 1;
                    core.step(unix_now());
                    publish(&theirs, &core, version);
                    while gate.wait(Who::Disks, &|| flag.load(Ordering::Relaxed)) {
                        core.step(unix_now());
                        version += 1;
                        publish(&theirs, &core, version);
                        if gate
                            .interval(Who::Disks)
                            .is_some_and(|every| every <= Duration::from_secs(2))
                        {
                            ctx.request_repaint();
                        }
                    }
                    core.save();
                }));
                if run.is_err() {
                    let mut guard = theirs.lock().unwrap_or_else(PoisonError::into_inner);
                    guard.state = State::Failed("The disk counter reader stopped.".into());
                    guard.version += 1;
                }
            })
            .ok();
        Self { shared, stop, join }
    }

    /// A copy of the shared state when it is newer than `seen`.
    pub(super) fn newer(&self, seen: u64) -> Option<Shared> {
        let guard = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        (guard.version != seen).then(|| guard.clone())
    }

    /// The thread has ended (panicked or was stopped).
    pub(super) fn finished(&self) -> bool {
        self.join.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Ask the thread to save and stop, and wait for it.
    pub(super) fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}
