//! The host sampler (spec 7.2): thread `sweeploom-host`, started on the first `vitals::tick` of a
//! real app. It waits on the gate, reads the platform source, turns counters into rates, pushes a
//! `HostPoint` into the tiered rings and hands the UI a copy through a short-held mutex.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use eframe::egui;
use sweeploom_history::tiered::Tiered;
use sweeploom_hostperf::{IfTotals, Reading, Want};

use super::HostNow;
use super::history::{HAS_GPU, HostPoint, Rings};
use super::store::Store;
use crate::metrics_gate::{Gate, Who};

/// Points kept for tile sparklines.
const SPARK: usize = 60;
/// Saves at most this often.
const SAVE_EVERY: Duration = Duration::from_secs(600);
/// Adapter details at most this often.
const ADAPTERS_EVERY: Duration = Duration::from_secs(5);

/// What the UI asks the next reading for.
#[derive(Clone, Debug, Default)]
pub(crate) struct Wants {
    /// GPU counters (a GPU tile or view is on screen).
    pub gpu: bool,
    /// A modal is open: page files, per-core state, adapters, per-process memory.
    pub detail: bool,
    /// Processes whose memory the open modal lists.
    pub pids: Vec<u32>,
}

/// Derived values that are not part of the frozen `HostNow`.
#[derive(Clone, Debug, Default)]
pub(crate) struct Extra {
    /// Down and up bytes per second per interface id.
    pub if_rates: HashMap<String, (f64, f64)>,
    /// Last 60 loads per GPU engine type.
    pub engines: BTreeMap<String, VecDeque<f32>>,
    /// Peak down and up rates over the live ring.
    pub peak: (f64, f64),
}

/// What the thread shares with the UI.
#[derive(Default)]
pub(crate) struct Shared {
    pub now: Option<HostNow>,
    pub extra: Extra,
    pub rings: Rings,
    pub version: u64,
    pub gpu_present: bool,
    pub wants: Wants,
    pub flush: bool,
}

/// The sampling state without the thread, so tests and the fake drive it directly.
pub(crate) struct Core {
    pub tiered: Tiered<HostPoint>,
    last: Option<Reading>,
    now: HostNow,
    pub extra: Extra,
}

fn push_spark(spark: &mut Vec<f32>, value: f32) {
    spark.push(value);
    if spark.len() > SPARK {
        spark.drain(..spark.len() - SPARK);
    }
}

/// Bytes per second per interface between two readings; an interface whose counter went down
/// (reset, re-plug) or that is new counts as zero for this interval.
pub(crate) fn rates(
    before: &[IfTotals],
    now: &[IfTotals],
    secs: f64,
) -> HashMap<String, (f64, f64)> {
    let secs = secs.max(0.001);
    now.iter()
        .map(|n| {
            let rate = before
                .iter()
                .find(|b| b.id == n.id)
                .filter(|b| n.rx >= b.rx && n.tx >= b.tx)
                .map_or((0.0, 0.0), |b| {
                    ((n.rx - b.rx) as f64 / secs, (n.tx - b.tx) as f64 / secs)
                });
            (n.id.clone(), rate)
        })
        .collect()
}

impl Core {
    /// Empty rings of the usual sizes.
    pub(crate) fn new(tiered: Tiered<HostPoint>) -> Self {
        Self {
            tiered,
            last: None,
            now: HostNow::default(),
            extra: Extra::default(),
        }
    }

    /// Fold one reading in. Returns the new `HostNow`.
    pub(crate) fn take(&mut self, reading: Reading) -> HostNow {
        let secs = self
            .last
            .as_ref()
            .map(|last| reading.at_ms.saturating_sub(last.at_ms) as f64 / 1000.0);
        let per_if = secs.map_or_else(HashMap::new, |secs| {
            rates(
                self.last.as_ref().map_or(&[][..], |l| &l.net),
                &reading.net,
                secs,
            )
        });
        let (rx, tx) = per_if
            .values()
            .fold((0.0, 0.0), |a, r| (a.0 + r.0, a.1 + r.1));
        let now = &mut self.now;
        now.rx_bps = rx;
        now.tx_bps = tx;
        let cpu = reading.cpu.total_pct.unwrap_or(0.0);
        let mem = &reading.mem;
        push_spark(&mut now.cpu_spark, cpu);
        push_spark(
            &mut now.mem_spark,
            mem.used() as f32 * 100.0 / mem.total.max(1) as f32,
        );
        push_spark(&mut now.net_spark, (rx + tx) as f32);
        if let Some(gpu) = &reading.gpu {
            push_spark(&mut now.gpu_spark, gpu.total_pct);
            for engine in &gpu.engines {
                let line = self.extra.engines.entry(engine.kind.clone()).or_default();
                line.push_back(engine.pct);
                while line.len() > SPARK {
                    line.pop_front();
                }
            }
        }
        self.extra.peak = (self.extra.peak.0.max(rx), self.extra.peak.1.max(tx));
        self.extra.if_rates = per_if;
        if let Some(secs) = secs {
            self.tiered.push(point(&reading, rx, tx, secs), secs as f32);
        }
        now.reading = reading.clone();
        self.last = Some(reading);
        now.clone()
    }

    /// Copies of the rings for the UI.
    pub(crate) fn rings(&self) -> Rings {
        Rings {
            fast: self.tiered.fast.clone(),
            minute: self.tiered.minute.clone(),
            hour: self.tiered.hour.clone(),
        }
    }
}

fn point(reading: &Reading, rx: f64, tx: f64, secs: f64) -> HostPoint {
    let mb = |bytes: u64| u32::try_from(bytes / 1_048_576).unwrap_or(u32::MAX);
    let x100 = |pct: f32| (pct.clamp(0.0, 100.0) * 100.0).round() as u16;
    let cpu = x100(reading.cpu.total_pct.unwrap_or(0.0));
    let gpu = reading.gpu.as_ref().map(|g| x100(g.total_pct));
    let mem = &reading.mem;
    HostPoint {
        at: (reading.at_ms / 1000) as u32,
        secs: secs.round().clamp(1.0, f64::from(u16::MAX)) as u16,
        flags: if gpu.is_some() { HAS_GPU } else { 0 },
        cpu_avg_x100: cpu,
        cpu_max_x100: cpu,
        mem_used_mb: mb(mem.used()),
        mem_total_mb: mb(mem.total),
        commit_mb: mb(mem.commit_used.unwrap_or(0)),
        swap_mb: mb(mem.swap_used.unwrap_or(0)),
        rx: (rx * secs).round() as u64,
        tx: (tx * secs).round() as u64,
        gpu_avg_x100: gpu.unwrap_or(0),
        gpu_max_x100: gpu.unwrap_or(0),
    }
}

/// The running thread.
pub(crate) struct Handle {
    pub shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Handle {
    /// Start `sweeploom-host`. History lives under `app_data`.
    pub(crate) fn start(gate: Gate, app_data: std::path::PathBuf, ctx: egui::Context) -> Self {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (s, st) = (Arc::clone(&shared), Arc::clone(&stop));
        let thread = std::thread::Builder::new()
            .name("sweeploom-host".into())
            .spawn(move || {
                let run = std::panic::AssertUnwindSafe(|| run(&gate, &app_data, &ctx, &s, &st));
                let _ = std::panic::catch_unwind(run);
            })
            .ok();
        Self {
            shared,
            stop,
            thread,
        }
    }

    /// Lock the shared state (a poisoned lock still holds usable data).
    pub(crate) fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Save and end the thread (exit). Waits up to two seconds for the write.
    pub(crate) fn flush(&mut self) {
        self.lock().flush = true;
        let started = Instant::now();
        while self.thread.as_ref().is_some_and(|t| !t.is_finished())
            && started.elapsed() < Duration::from_secs(2)
        {
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The thread is still running.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn alive(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        drop(self.thread.take());
    }
}

fn run(
    gate: &Gate,
    app_data: &std::path::Path,
    ctx: &egui::Context,
    shared: &Mutex<Shared>,
    stop: &AtomicBool,
) {
    let mut source = sweeploom_hostperf::source();
    let mut store = Store::open(app_data);
    let mut core = Core::new(store.load());
    let info = source.static_info();
    let gpu_present = source.gpu_present();
    let lock = || shared.lock().unwrap_or_else(PoisonError::into_inner);
    lock().gpu_present = gpu_present;
    let (mut saved, mut adapters_at) = (Instant::now(), None::<Instant>);
    let mut adapters = Vec::new();
    while gate.wait(Who::Host, &|| stop.load(Ordering::SeqCst) || lock().flush) {
        let wants = lock().wants.clone();
        let want = Want {
            gpu: wants.gpu && gpu_present,
            mem_detail: wants.detail,
            cpu_detail: wants.detail,
        };
        let mut now = core.take(source.read(want));
        if wants.detail && adapters_at.is_none_or(|at: Instant| at.elapsed() >= ADAPTERS_EVERY) {
            adapters = source.net_detail();
            adapters_at = Some(Instant::now());
        }
        now.adapters.clone_from(&adapters);
        now.info = info.clone();
        now.proc_mem = if wants.detail {
            source.process_memory(&wants.pids)
        } else {
            Vec::new()
        };
        let mut guard = lock();
        guard.now = Some(now);
        guard.extra = core.extra.clone();
        guard.rings = core.rings();
        guard.version += 1;
        drop(guard);
        if saved.elapsed() >= SAVE_EVERY {
            store.save(&core.tiered);
            saved = Instant::now();
        }
        ctx.request_repaint();
    }
    store.save(&core.tiered);
    store.release();
}
