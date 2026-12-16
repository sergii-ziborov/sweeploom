//! The fake machine's GPU: an integrated GPU, a discrete GPU and an NPU, with drivers, processes
//! and one issue. `problems` adds a device that is stopped and a nearly full integrated memory.

use crate::fake_data::{
    DGPU_NAME, GIB, GPU_LUIDS, IGPU_NAME, IGPU_RESERVED, NPU_LUID, NPU_NAME, SHARED_TOTAL,
};
use crate::gpu_kind::device_issues;
use crate::{AdapterKind, DriverInfo, GpuAdapter, GpuEngine, GpuIssue, GpuNow, GpuProc};

const DAY: u64 = 86_400;

fn engine(kind: &str, pct: f32) -> GpuEngine {
    GpuEngine {
        kind: kind.to_owned(),
        pct,
    }
}

fn proc(pid: u32, pct: f32, kind: &str, dedicated: u64, shared: u64) -> GpuProc {
    GpuProc {
        pid,
        total_pct: pct,
        engines: vec![engine(kind, pct)],
        dedicated: Some(dedicated),
        shared: Some(shared),
        committed: Some(dedicated + shared + dedicated / 4),
    }
}

fn driver(version: &str, date: (u16, u8, u8), provider: &str) -> DriverInfo {
    DriverInfo {
        version: Some(version.to_owned()),
        date: Some(date),
        provider: Some(provider.to_owned()),
    }
}

fn igpu(now: u64, problems: bool) -> GpuAdapter {
    let mut a = GpuAdapter {
        luid: GPU_LUIDS[0].to_owned(),
        name: Some(IGPU_NAME.to_owned()),
        kind: AdapterKind::Integrated,
        dedicated_used: Some(96 << 20),
        dedicated_total: Some(IGPU_RESERVED),
        shared_used: Some(2_405_892_096),
        shared_total: Some(SHARED_TOTAL),
        total_pct: 3.0,
        engines: vec![engine("3D", 3.0)],
        driver: driver("32.0.101.8991", (2026, 8, 24), "Intel Corporation"),
        procs: vec![
            proc(1032, 1.5, "3D", 60 << 20, GIB / 10),
            proc(4120, 1.2, "3D", 20 << 20, GIB / 8),
        ],
        ..GpuAdapter::default()
    };
    if problems {
        a.shared_used = Some(31_000_000_000);
    }
    a.issues = device_issues(&a, None, now);
    a
}

fn dgpu(wave: f32, now: u64) -> GpuAdapter {
    GpuAdapter {
        luid: GPU_LUIDS[1].to_owned(),
        name: Some(DGPU_NAME.to_owned()),
        kind: AdapterKind::Discrete,
        dedicated_used: Some(GIB + GIB / 10),
        dedicated_total: Some(8 * GIB),
        shared_used: Some(GIB * 2 / 5),
        shared_total: Some(16 * GIB),
        total_pct: 23.0 + wave,
        engines: vec![engine("3D", 23.0 + wave), engine("VideoDecode", 4.0)],
        driver: driver("32.0.15.6094", (2025, 11, 3), "NVIDIA"),
        issues: vec![GpuIssue::Resets {
            count: 2,
            last_unix: now - 3 * DAY,
        }],
        procs: vec![
            proc(3388, 21.0 + wave, "3D", GIB * 8 / 10, GIB / 10),
            proc(4120, 12.0, "3D", GIB / 5, GIB / 40),
            proc(1032, 0.0, "3D", GIB / 10, 0),
        ],
        ..GpuAdapter::default()
    }
}

fn npu() -> GpuAdapter {
    GpuAdapter {
        luid: NPU_LUID.to_owned(),
        name: Some(NPU_NAME.to_owned()),
        kind: AdapterKind::Npu,
        shared_used: Some(64 << 20),
        shared_total: Some(SHARED_TOTAL),
        total_pct: 34.0,
        engines: vec![engine("Neural", 34.0)],
        driver: driver("32.0.100.5540", (2026, 8, 20), "Intel Corporation"),
        procs: vec![
            proc(5516, 34.0, "Neural", 0, 48 << 20),
            proc(7240, 2.0, "Neural", 0, 16 << 20),
        ],
        ..GpuAdapter::default()
    }
}

/// A display device that Windows stopped (problem code 43): it has no adapter id.
fn stopped() -> GpuAdapter {
    GpuAdapter {
        name: Some("NVIDIA GeForce RTX 4060".to_owned()),
        kind: AdapterKind::Discrete,
        driver: driver("32.0.15.6094", (2025, 11, 3), "NVIDIA"),
        issues: vec![GpuIssue::Problem { code: 43 }],
        pnp_id: Some(r"PCI\VEN_10DE&DEV_28A0&SUBSYS_0C1B1043\4&1A2B3C4D&0&0008".to_owned()),
        ..GpuAdapter::default()
    }
}

/// The reading of step `step`; `now_unix` is the time of the reading, seconds.
pub(crate) fn gpu(step: u64, now_unix: u64, problems: bool) -> GpuNow {
    let wave = (step as f32 * 0.2).sin() * 6.0;
    GpuNow {
        total_pct: 23.0 + wave,
        engines: vec![
            engine("3D", 23.0 + wave),
            engine("VideoDecode", 4.0),
            engine("Copy", 2.0),
        ],
        adapters: vec![igpu(now_unix, problems), dgpu(wave, now_unix)],
        per_pid: vec![
            proc(3388, 21.0 + wave, "3D", GIB * 8 / 10, GIB / 10),
            proc(4120, 12.0, "3D", GIB / 5, GIB / 40),
            proc(1032, 1.5, "3D", GIB / 10, 0),
        ],
        npu: Some(npu()),
        offline: if problems {
            vec![stopped()]
        } else {
            Vec::new()
        },
    }
}
