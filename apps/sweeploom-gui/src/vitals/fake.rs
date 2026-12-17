//! A fake host for tests and shots: readings from `FakeSource`, seven days of history with a gap
//! (the machine slept one night), no threads, no files.

use sweeploom_history::tiered::Tiered;
use sweeploom_hostperf::fake::FakeSource;
use sweeploom_hostperf::{HostSource, Want};

use super::history::{FAST, HAS_GPU, HOURS, HostPoint, MINUTES};
use super::sampler::Core;
use super::{HostNow, Vitals};
use crate::app::SweepLoomApp;

const GIB_MB: u32 = 1024;

/// A plausible point at `at` covering `secs`: a working day rhythm, a nightly backup burst.
pub(super) fn wave(at: u32, secs: u16) -> HostPoint {
    let hour = (at / 3600) % 24;
    let t = at as f32 / 977.0;
    let busy = if (9..19).contains(&hour) { 1.0 } else { 0.35 };
    let cpu = (busy * (22.0 + 14.0 * t.sin() + 6.0 * (t * 3.1).cos())).clamp(2.0, 96.0);
    let backup = hour == 2;
    let rx_rate = if backup {
        9.0e6
    } else {
        busy * (2.2e5 + 1.6e5 * (t * 1.7).sin().abs())
    };
    let mem = 18 * GIB_MB + (busy * 4.0 * 1024.0 * (0.6 + 0.4 * (t * 0.3).sin())) as u32;
    let x100 = |v: f32| (v * 100.0) as u16;
    HostPoint {
        at,
        secs,
        flags: HAS_GPU,
        cpu_avg_x100: x100(cpu),
        cpu_max_x100: x100((cpu * 1.6).min(100.0)),
        mem_used_mb: mem,
        mem_total_mb: 32 * GIB_MB,
        commit_mb: mem + 6 * GIB_MB,
        swap_mb: 900 + (busy * 300.0) as u32,
        rx: (rx_rate * f32::from(secs)) as u64,
        tx: (rx_rate * 0.18 * f32::from(secs)) as u64,
        gpu_avg_x100: x100(busy * 18.0 + 4.0 * t.cos().abs()),
        gpu_max_x100: x100(busy * 40.0),
    }
}

/// Seven days of minutes up to `now - 600`, then ten minutes of one-second points.
pub(super) fn seeded_history(now: u32) -> Tiered<HostPoint> {
    let mut tiered = Tiered::new(FAST, MINUTES, HOURS);
    let start = now - 7 * 86_400;
    let sleep = (now - 3 * 86_400) / 86_400 * 86_400;
    let mut at = start;
    while at + 600 < now {
        if (sleep..sleep + 8 * 3600).contains(&at) {
            at = sleep + 8 * 3600;
            tiered.gap(at);
            continue;
        }
        at += 60;
        tiered.push(wave(at, 60), 60.0);
    }
    while at < now {
        at += 1;
        tiered.push(wave(at, 1), 1.0);
    }
    tiered
}

impl Vitals {
    /// A fake host with a reading and seven days of history in place, no threads, no files.
    pub(crate) fn for_tests() -> Self {
        Self::fake_host(FakeSource::new(1))
    }

    /// The same host with a stopped GPU, a nearly full iGPU memory and an old driver (shots).
    #[cfg(debug_assertions)]
    pub(crate) fn for_gpu_problems() -> Self {
        Self::fake_host(FakeSource::new(1).with_gpu_problems())
    }

    fn fake_host(mut source: FakeSource) -> Self {
        let want = Want {
            gpu: true,
            mem_detail: true,
            cpu_detail: true,
        };
        let now = (source.read(want).at_ms / 1000) as u32;
        let mut core = Core::new(seeded_history(now));
        let mut latest = HostNow::default();
        for _ in 0..60 {
            latest = core.take(source.read(want));
        }
        latest.info = source.static_info();
        latest.adapters = source.net_detail();
        latest.proc_mem = source.process_memory(&[100, 200, 300]);
        let mut vitals = Self::new();
        vitals.inert = true;
        vitals.rings = core.rings();
        vitals.extra = core.extra.clone();
        vitals.latest = Some(latest);
        vitals.note_npu();
        vitals.gpu_present = source.gpu_present();
        vitals
    }
}

/// Shots: put a fake host with history in place.
#[cfg(debug_assertions)]
pub(crate) fn inject_fake(app: &mut SweepLoomApp) {
    adopt(app, Vitals::for_tests());
}

/// Shots: the fake host with GPU problems.
#[cfg(debug_assertions)]
pub(crate) fn inject_fake_gpu_problems(app: &mut SweepLoomApp) {
    adopt(app, Vitals::for_gpu_problems());
}

#[cfg(debug_assertions)]
fn adopt(app: &mut SweepLoomApp, vitals: Vitals) {
    app.vitals = vitals;
    let pids = biggest_pids(app);
    app.vitals.adopt_pids(&pids);
}

/// Process ids of the snapshot, largest resident memory first.
pub(super) fn biggest_pids(app: &SweepLoomApp) -> Vec<u32> {
    let mut procs: Vec<_> = app.snapshot.iter().flat_map(|s| &s.processes).collect();
    procs.sort_by_key(|p| std::cmp::Reverse(p.rss_bytes));
    procs.iter().map(|p| p.pid).collect()
}

impl Vitals {
    /// Shots and tests: the history range every chart shows.
    pub(crate) fn set_range(&mut self, range: super::Range) {
        self.view.range = range;
    }

    /// Shots and tests: move the fake per-process GPU and memory readings onto `pids` (the
    /// snapshot's processes), so their rows name real processes and open the Inspector.
    pub(crate) fn adopt_pids(&mut self, pids: &[u32]) {
        let Some(now) = &mut self.latest else {
            return;
        };
        if let Some(gpu) = &mut now.reading.gpu {
            // One fake pid becomes one real pid everywhere it appears: the totals, each adapter's
            // processes and the NPU's.
            let mut map = std::collections::HashMap::new();
            let mut next = 0;
            let mut real = |pid: u32| -> u32 {
                *map.entry(pid).or_insert_with(|| {
                    let at = next;
                    next += 1;
                    pids.get(at).copied().unwrap_or(pid)
                })
            };
            let adapters = gpu.adapters.iter_mut().chain(gpu.npu.as_mut());
            let procs = gpu
                .per_pid
                .iter_mut()
                .chain(adapters.flat_map(|a| a.procs.iter_mut()));
            for proc in procs {
                proc.pid = real(proc.pid);
            }
        }
        let pattern = std::mem::take(&mut now.proc_mem);
        now.proc_mem = pids
            .iter()
            .zip(pattern.iter().cycle())
            .map(|(pid, mem)| sweeploom_hostperf::ProcMem {
                pid: *pid,
                ..mem.clone()
            })
            .collect();
    }

    /// Shots and tests: replace the memory pressure of the latest reading.
    pub(crate) fn fake_pressure(&mut self, pressure: sweeploom_hostperf::Pressure, why: &str) {
        if let Some(now) = &mut self.latest {
            now.reading.mem.pressure = pressure;
            why.clone_into(&mut now.reading.mem.pressure_why);
        }
    }
}
