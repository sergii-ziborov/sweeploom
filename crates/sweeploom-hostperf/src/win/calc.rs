//! Pure arithmetic of the Windows readers: CPU time split, clock verdict, GPU sums, interface
//! rules and name clean-up. No OS call, so every rule is tested on every platform.

use std::collections::BTreeMap;

use crate::{GpuEngine, GpuProc, IfKind, Throttle};

/// Processor times of one moment, summed over processors, in 100-ns ticks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Times {
    /// Idle.
    pub idle: u64,
    /// Kernel, idle included (as Windows reports it).
    pub kernel: u64,
    /// User.
    pub user: u64,
    /// Deferred procedure calls (part of kernel).
    pub dpc: u64,
    /// Interrupts (part of kernel).
    pub interrupt: u64,
    /// Interrupts taken.
    pub interrupts: u64,
}

/// Shares of the interval between two readings, percent of all processors.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Split {
    /// Busy.
    pub total: f32,
    /// User mode.
    pub user: f32,
    /// Kernel mode without interrupts and DPCs.
    pub kernel: f32,
    /// Interrupts.
    pub interrupt: f32,
    /// DPCs.
    pub dpc: f32,
}

/// The split between `before` and `after`; `None` when no time passed or a counter went back.
#[must_use]
pub fn split(before: Times, after: Times) -> Option<Split> {
    let d = |a: u64, b: u64| b.checked_sub(a);
    let idle = d(before.idle, after.idle)?;
    let kernel = d(before.kernel, after.kernel)?;
    let user = d(before.user, after.user)?;
    let dpc = d(before.dpc, after.dpc)?;
    let interrupt = d(before.interrupt, after.interrupt)?;
    let all = kernel + user;
    if all == 0 {
        return None;
    }
    let pct = |v: u64| (v as f64 * 100.0 / all as f64).clamp(0.0, 100.0) as f32;
    let busy_kernel = kernel.saturating_sub(idle);
    Some(Split {
        total: pct(all.saturating_sub(idle)),
        user: pct(user),
        kernel: pct(busy_kernel.saturating_sub(dpc + interrupt)),
        interrupt: pct(interrupt),
        dpc: pct(dpc),
    })
}

/// Whether the clock is held down. `limit_pct` is PDH `% Performance Limit` (100 = no limit).
#[must_use]
pub fn throttle(
    clock: Option<u32>,
    base: Option<u32>,
    limit_pct: Option<f64>,
    load: f32,
) -> Throttle {
    if let (Some(clock), Some(base)) = (clock, base)
        && load >= 50.0
        && f64::from(clock) < f64::from(base) * 0.9
    {
        return Throttle::Throttled;
    }
    if limit_pct.is_some_and(|limit| limit < 99.5) {
        return Throttle::Limited;
    }
    Throttle::None
}

/// One `\GPU Engine(*)\Utilization Percentage` instance after parsing.
#[derive(Clone, Debug, PartialEq)]
pub struct EngineSample {
    /// Process id.
    pub pid: u32,
    /// Adapter.
    pub luid: String,
    /// Engine type.
    pub kind: String,
    /// Utilization.
    pub pct: f32,
}

/// Per engine type: the sum over its instances, clamped to 100, busiest first.
#[must_use]
pub fn engine_sums<'a>(samples: impl Iterator<Item = &'a EngineSample>) -> Vec<GpuEngine> {
    let mut sums: BTreeMap<&str, f32> = BTreeMap::new();
    for sample in samples {
        *sums.entry(sample.kind.as_str()).or_default() += sample.pct.max(0.0);
    }
    let mut out: Vec<GpuEngine> = sums
        .into_iter()
        .map(|(kind, pct)| GpuEngine {
            kind: kind.to_owned(),
            pct: pct.min(100.0),
        })
        .collect();
    out.sort_by(|a, b| b.pct.total_cmp(&a.pct));
    out
}

/// The busiest engine type, as Task Manager reports a GPU's load.
#[must_use]
pub fn busiest(engines: &[GpuEngine]) -> f32 {
    engines.iter().map(|e| e.pct).fold(0.0, f32::max)
}

/// Per process: the maximum over engine types of the per-type sum, busiest first. Idle
/// processes (under 0.05 %) are dropped.
#[must_use]
pub fn per_process(samples: &[EngineSample]) -> Vec<GpuProc> {
    let mut pids: Vec<u32> = samples.iter().map(|s| s.pid).filter(|p| *p != 0).collect();
    pids.sort_unstable();
    pids.dedup();
    let mut out: Vec<GpuProc> = pids
        .into_iter()
        .map(|pid| {
            let engines = engine_sums(samples.iter().filter(|s| s.pid == pid));
            GpuProc {
                pid,
                total_pct: busiest(&engines),
                engines,
                ..GpuProc::default()
            }
        })
        .filter(|proc| proc.total_pct >= 0.05)
        .collect();
    out.sort_by(|a, b| b.total_pct.total_cmp(&a.total_pct));
    out
}

/// IANA interface types the modals show and what kind they are.
#[must_use]
pub fn if_kind(if_type: u32) -> IfKind {
    match if_type {
        6 => IfKind::Ethernet,
        71 => IfKind::Wifi,
        243 | 244 => IfKind::Cellular,
        23 | 53 | 131 => IfKind::Vpn,
        _ => IfKind::Other,
    }
}

/// A hardware interface that is not a filter driver and not loopback.
#[must_use]
pub fn is_shown(hardware: bool, filter: bool, if_type: u32) -> bool {
    hardware && !filter && if_type != 24
}

/// `{6F1E0A21-3C7B-4D55-9A0E-1B2C3D4E5F60}` from the parts of a GUID.
#[must_use]
pub fn guid_text(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> String {
    format!(
        "{{{data1:08X}-{data2:04X}-{data3:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        data4[0], data4[1], data4[2], data4[3], data4[4], data4[5], data4[6], data4[7]
    )
}

/// `C:\pagefile.sys` from the kernel's `\??\C:\pagefile.sys`.
#[must_use]
pub fn dos_path(nt: &str) -> String {
    nt.strip_prefix(r"\??\").unwrap_or(nt).to_owned()
}

/// `AA:BB:CC:00:11:22` from hardware address bytes; `None` when empty or all zero.
#[must_use]
pub fn mac_text(bytes: &[u8]) -> Option<String> {
    (!bytes.is_empty() && bytes.iter().any(|b| *b != 0)).then(|| {
        bytes
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(":")
    })
}

#[cfg(test)]
#[path = "calc_tests.rs"]
mod tests;
