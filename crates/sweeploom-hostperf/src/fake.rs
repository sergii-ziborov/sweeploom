//! A deterministic host for tests and shots: `FakeSource::new(seed)`.
//!
//! Every reading is a function of the seed and a step counter that advances with each `read`, so a
//! test can replay the same history. Counters only grow. Windows-style fields are filled; the GPU has
//! two adapters; the network has Wi-Fi and Ethernet.

use std::collections::HashMap;

use crate::fake_data::{self, ETH_ID, GIB, GPU_LUIDS, WIFI_ID};
use crate::pressure;
use crate::{
    CoreExtra, CpuExtra, GpuAdapter, GpuEngine, GpuNow, GpuProc, HostSource, HostStatic, IfDetail,
    IfKind, IfTotals, MemParts, PageFile, ProcMem, Reading, Throttle, Want,
};

/// Unix ms of the first reading: 2026-12-10 12:00:00 UTC. Each step adds one second.
pub const START_MS: u64 = 1_796_904_000_000;

/// The scripted host.
pub struct FakeSource {
    seed: u64,
    step: u64,
    rx: [u64; 2],
    tx: [u64; 2],
    last_private: HashMap<u32, u64>,
}

/// A small mix of `seed` and `step` in 0..1000.
fn noise(seed: u64, step: u64, lane: u64) -> u64 {
    let mut z =
        seed ^ step.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ lane.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    (z ^ (z >> 31)) % 1000
}

impl FakeSource {
    /// A host that replays the same readings for the same seed.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            step: 0,
            rx: [3 * GIB, 400_000_000],
            tx: [GIB, 90_000_000],
            last_private: HashMap::new(),
        }
    }

    /// Readings taken so far.
    #[must_use]
    pub fn step(&self) -> u64 {
        self.step
    }

    /// Whole-machine load now, percent.
    fn load(&self) -> f32 {
        let wave = (self.step as f32 * 0.35).sin() * 11.0;
        (22.0 + wave + noise(self.seed, self.step, 1) as f32 / 160.0).clamp(1.0, 99.0)
    }

    fn cpu(&self, want: Want) -> CpuExtra {
        let total = self.load();
        let clock = 2400 + (total * 24.0) as u32;
        let cores = if want.cpu_detail {
            (0..16)
                .map(|index| CoreExtra {
                    index,
                    clock_mhz: Some(clock - (index as u32 % 4) * 40),
                    perf_pct: Some(clock as f32 / 24.0),
                    parked: Some(index >= 12 && total < 15.0),
                })
                .collect()
        } else {
            Vec::new()
        };
        CpuExtra {
            total_pct: Some(total),
            user_pct: Some(total * 0.68),
            kernel_pct: Some(total * 0.24),
            interrupt_pct: Some(total * 0.05),
            dpc_pct: Some(total * 0.03),
            clock_mhz: Some(clock),
            base_mhz: Some(2400),
            max_mhz: Some(4800),
            limit_mhz: Some(4800),
            perf_pct: Some(clock as f32 / 24.0),
            throttle: Some(if total > 85.0 {
                Throttle::Limited
            } else {
                Throttle::None
            }),
            temp_c: None,
            queue_len: Some((total / 20.0) as u32),
            ctx_switches_ps: Some(24_000.0 + f64::from(total) * 300.0),
            interrupts_ps: Some(6_000.0 + f64::from(total) * 90.0),
            syscalls_ps: Some(90_000.0 + f64::from(total) * 1_100.0),
            processes: Some(312 + (self.step % 5) as u32),
            threads: Some(4_650 + (self.step % 11) as u32),
            handles: Some(128_400 + (self.step % 97) as u32),
            uptime_s: Some(3 * 86_400 + 4 * 3_600 + self.step),
            power_plan: Some("Balanced".to_owned()),
            cores,
        }
    }

    fn mem(&self) -> MemParts {
        let wobble = noise(self.seed, self.step, 2) * 1_000_000;
        let modified = GIB * 4 / 10;
        let standby = 12 * GIB + GIB / 2;
        let free = 4 * GIB;
        let (core, reserve) = (2 * GIB + GIB / 2, GIB * 4 / 10);
        let reserved = GIB / 2;
        let total = 32 * GIB - reserved;
        let in_use = total - modified - standby - free;
        let (commit_used, commit_limit) = (27 * GIB + GIB / 2 + wobble, 50 * GIB + GIB / 2);
        let (level, why) =
            pressure::windows(total, standby + free, Some((commit_used, commit_limit)), 0);
        MemParts {
            total,
            available: standby + free,
            in_use: Some(in_use),
            modified: Some(modified),
            standby: Some(standby),
            standby_normal: Some(standby - core - reserve),
            standby_core: Some(core),
            standby_reserve: Some(reserve),
            free: Some(free),
            zeroed: Some(GIB + GIB / 5),
            compressed: Some(GIB * 9 / 10),
            hardware_reserved: Some(reserved),
            cached: Some(12 * GIB + GIB * 9 / 10),
            commit_used: Some(commit_used),
            commit_limit: Some(commit_limit),
            commit_peak: Some(31 * GIB + GIB / 5),
            paged_pool: Some(GIB * 62 / 100),
            nonpaged_pool: Some(GIB * 38 / 100),
            page_files: vec![PageFile {
                path: "C:\\pagefile.sys".to_owned(),
                size: 16 * GIB,
                used: GIB + GIB / 10,
                peak: 3 * GIB + GIB * 4 / 10,
            }],
            swap_used: Some(GIB + GIB / 10),
            swap_total: Some(16 * GIB),
            faults_ps: Some(20.0 + noise(self.seed, self.step, 3) as f32 / 25.0),
            page_faults_ps: Some(9_500.0 + noise(self.seed, self.step, 4) as f32 * 4.0),
            pages_out_ps: Some(12.0),
            pressure: level,
            pressure_why: why,
            ..MemParts::default()
        }
    }

    fn net(&mut self) -> Vec<IfTotals> {
        let burst = noise(self.seed, self.step, 5);
        self.rx[0] += 800_000 + burst * 2_000;
        self.tx[0] += 60_000 + burst * 150;
        self.rx[1] += 1_200 + burst;
        self.tx[1] += 900;
        let one = |id: &str, name: &str, kind, speed, i: usize| IfTotals {
            id: id.to_owned(),
            name: name.to_owned(),
            kind,
            speed_bps: Some(speed),
            rx: self.rx[i],
            tx: self.tx[i],
        };
        vec![
            one(WIFI_ID, "Wi-Fi", IfKind::Wifi, 1_200_000_000, 0),
            one(ETH_ID, "Ethernet", IfKind::Ethernet, 1_000_000_000, 1),
        ]
    }

    fn gpu(&self) -> GpuNow {
        let engine = |kind: &str, pct: f32| GpuEngine {
            kind: kind.to_owned(),
            pct,
        };
        let wave = (self.step as f32 * 0.2).sin() * 6.0;
        let engines = vec![
            engine("3D", 23.0 + wave),
            engine("VideoDecode", 4.0),
            engine("Copy", 2.0),
        ];
        let adapter =
            |luid: &str, name: &str, used: u64, total: u64, shared: u64, busy: f32| GpuAdapter {
                luid: luid.to_owned(),
                name: Some(name.to_owned()),
                dedicated_used: Some(used),
                dedicated_total: Some(total),
                shared_used: Some(shared),
                shared_total: Some(16 * GIB),
                total_pct: busy,
                engines: vec![engine("3D", busy)],
            };
        let proc = |pid, pct: f32, dedicated: u64| GpuProc {
            pid,
            total_pct: pct,
            engines: vec![engine("3D", pct)],
            dedicated: Some(dedicated),
            shared: Some(dedicated / 8),
            committed: Some(dedicated + dedicated / 4),
        };
        GpuNow {
            total_pct: 23.0 + wave,
            engines,
            adapters: vec![
                adapter(
                    GPU_LUIDS[0],
                    "Intel(R) Arc(TM) Graphics",
                    GIB / 4,
                    GIB / 2,
                    GIB / 5,
                    3.0,
                ),
                adapter(
                    GPU_LUIDS[1],
                    "NVIDIA GeForce RTX 4060 Laptop GPU",
                    GIB + GIB / 10,
                    8 * GIB,
                    GIB * 2 / 5,
                    23.0 + wave,
                ),
            ],
            per_pid: vec![
                proc(3388, 21.0 + wave, GIB * 8 / 10),
                proc(4120, 12.0, GIB / 5),
                proc(1032, 1.5, GIB / 10),
            ],
        }
    }
}

impl HostSource for FakeSource {
    fn read(&mut self, want: Want) -> Reading {
        let reading = Reading {
            at_ms: START_MS + self.step * 1000,
            cpu: self.cpu(want),
            mem: self.mem(),
            net: self.net(),
            // Rates need two collections, so the very first reading has no GPU.
            gpu: (want.gpu && self.step > 0).then(|| self.gpu()),
        };
        self.step += 1;
        reading
    }

    fn gpu_present(&mut self) -> bool {
        true
    }

    fn static_info(&mut self) -> HostStatic {
        fake_data::host()
    }

    fn net_detail(&mut self) -> Vec<IfDetail> {
        fake_data::adapters()
    }

    fn process_memory(&mut self, pids: &[u32]) -> Vec<ProcMem> {
        let mib = 1_048_576_u64;
        pids.iter()
            .map(|&pid| {
                let private = (u64::from(pid) * 37 % 900 + 50) * mib + self.step * 4096;
                let before = self.last_private.insert(pid, private);
                ProcMem {
                    pid,
                    private_bytes: Some(private),
                    working_set: private + private / 5,
                    peak_working_set: Some(private + private / 3),
                    commit: Some(private + private / 8),
                    page_faults: Some(u64::from(pid) * 811 + self.step * 40),
                    growth_bps: before.map(|old| private as f64 - old as f64),
                }
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "fake_tests.rs"]
mod tests;
