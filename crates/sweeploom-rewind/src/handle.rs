//! The UI's side of the worker: the non-blocking tap and the handle.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, TrySendError, bounded, unbounded};
use sweeploom_process::ProcessSnapshotSet;

use crate::worker::{Channels, Worker};
use crate::{Config, Control, Moment, NetReplay, Note, RecordKind, Sample, Shared};

/// Samples that may wait for the worker. A fifth is dropped, not waited for.
const SAMPLE_QUEUE: usize = 4;
/// Notes that may wait for the worker.
const NOTE_QUEUE: usize = 64;
/// How long `stop` waits for the thread.
const STOP_WAIT: Duration = Duration::from_secs(1);

/// Offers samples from the sampler thread. Never blocks.
#[derive(Clone)]
pub struct Tap {
    tx: Option<Sender<Sample>>,
    dropped: Arc<AtomicU64>,
    /// Bumped by every `Control::Clear`. A sample offered through a tap made
    /// before the bump is from before the clear and is never recorded.
    epoch: Arc<AtomicU64>,
    born: u64,
}

impl Tap {
    /// A tap that takes nothing (recording is off).
    #[must_use]
    pub fn off() -> Self {
        Self {
            tx: None,
            dropped: Arc::new(AtomicU64::new(0)),
            epoch: Arc::new(AtomicU64::new(0)),
            born: 0,
        }
    }

    /// True when offers go anywhere.
    #[must_use]
    pub fn is_on(&self) -> bool {
        self.tx.is_some()
    }

    /// Samples dropped because the queue was full.
    #[must_use]
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Clone `snapshot` and queue it. A full queue drops the sample and counts it.
    pub fn offer(&self, snapshot: &ProcessSnapshotSet, kind: RecordKind) -> bool {
        self.offer_with(snapshot, kind, false)
    }

    /// Like [`Tap::offer`], marking a sample taken while hidden in the tray.
    pub fn offer_with(
        &self,
        snapshot: &ProcessSnapshotSet,
        kind: RecordKind,
        hidden: bool,
    ) -> bool {
        let Some(tx) = &self.tx else {
            return false;
        };
        if self.born != self.epoch.load(Ordering::Acquire) {
            return false;
        }
        if tx.is_full() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return false;
        }
        let sample = Sample {
            snapshot: snapshot.clone(),
            kind,
            hidden,
            born: self.born,
        };
        match tx.try_send(sample) {
            Ok(()) => true,
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {
                self.dropped.fetch_add(1, Ordering::Relaxed);
                false
            }
        }
    }
}

/// Runs one pass of the worker on the caller (inline mode).
pub(crate) trait Pump: Send {
    fn pump(&mut self);
}

struct Runner {
    join: JoinHandle<()>,
    done: Receiver<()>,
}

/// Everything the UI holds of a running timeline.
pub struct Handle<N: Send + 'static> {
    tap: Tap,
    notes: Sender<Note>,
    control: Sender<Control>,
    moments: Receiver<Moment<N>>,
    shared: Arc<Mutex<Shared>>,
    inline: Option<Box<dyn Pump>>,
    runner: Option<Runner>,
}

impl<N: Send + 'static> Handle<N> {
    fn build<R: NetReplay<Out = N>>(config: Config, replay: R) -> (Worker<R>, Self) {
        let (sample_tx, samples) = bounded(SAMPLE_QUEUE);
        let (notes_tx, notes) = bounded(NOTE_QUEUE);
        let (control_tx, control) = unbounded();
        let (moment_tx, moments) = unbounded();
        let dropped = Arc::new(AtomicU64::new(0));
        let epoch = Arc::new(AtomicU64::new(0));
        let lives = Arc::new(Mutex::new(crate::lifetimes::Lifetimes::default()));
        let shared = Arc::new(Mutex::new(Shared::new(lives.clone())));
        let worker = Worker::new(
            config,
            replay,
            Channels {
                samples,
                notes,
                control,
                moments: moment_tx,
            },
            (shared.clone(), lives, dropped.clone(), epoch.clone()),
        );
        let handle = Self {
            tap: Tap {
                tx: Some(sample_tx),
                dropped,
                epoch,
                born: 0,
            },
            notes: notes_tx,
            control: control_tx,
            moments,
            shared,
            inline: None,
            runner: None,
        };
        (worker, handle)
    }

    /// Start the worker on its own thread, `sweeploom-rewind`.
    #[must_use]
    pub fn spawn<R: NetReplay<Out = N>>(config: Config, replay: R) -> Self {
        let (worker, mut handle) = Self::build(config, replay);
        let (done_tx, done) = bounded(1);
        let spawned = std::thread::Builder::new()
            .name("sweeploom-rewind".into())
            .spawn(move || {
                worker.run();
                let _ = done_tx.send(());
            });
        match spawned {
            Ok(join) => handle.runner = Some(Runner { join, done }),
            Err(_) => {
                handle.tap = Tap::off();
                if let Ok(mut shared) = handle.shared.lock() {
                    shared.error = Some("Timeline could not start".into());
                }
            }
        }
        handle
    }

    /// A worker that runs on the caller in [`Handle::pump`]. Deterministic;
    /// for tests and shots.
    #[must_use]
    pub fn inline<R: NetReplay<Out = N>>(config: Config, replay: R) -> Self {
        let (worker, mut handle) = Self::build(config, replay);
        handle.inline = Some(Box::new(worker));
        handle
    }

    /// The tap for the sampler thread. Take it when the sample starts: a clear
    /// sent after that discards what the tap offers, so no frame sampled
    /// before a clear survives it, whenever its sample thread finishes.
    #[must_use]
    pub fn tap(&self) -> Tap {
        Tap {
            born: self.tap.epoch.load(Ordering::Acquire),
            ..self.tap.clone()
        }
    }

    /// Queue a note. A full queue drops it; the worker counts late notes.
    pub fn note(&self, note: Note) {
        let _ = self.notes.try_send(note);
    }

    /// Send a control message.
    pub fn send(&self, control: Control) {
        if matches!(control, Control::Clear(_)) {
            self.tap.epoch.fetch_add(1, Ordering::AcqRel);
        }
        let _ = self.control.send(control);
    }

    /// The next finished moment, if any.
    #[must_use]
    pub fn poll(&self) -> Option<Moment<N>> {
        self.moments.try_recv().ok()
    }

    /// The published state.
    #[must_use]
    pub fn shared(&self) -> Arc<Mutex<Shared>> {
        self.shared.clone()
    }

    /// Run one worker pass now (inline mode only).
    pub fn pump(&mut self) {
        if let Some(worker) = &mut self.inline {
            worker.pump();
        }
    }

    /// True when the worker runs on the caller.
    #[must_use]
    pub fn is_inline(&self) -> bool {
        self.inline.is_some()
    }

    /// Stop the thread and wait up to a second; after that it is detached.
    pub fn stop(&mut self) {
        self.send(Control::Stop);
        self.inline = None;
        if let Some(runner) = self.runner.take()
            && runner.done.recv_timeout(STOP_WAIT).is_ok()
        {
            let _ = runner.join.join();
        }
    }
}
