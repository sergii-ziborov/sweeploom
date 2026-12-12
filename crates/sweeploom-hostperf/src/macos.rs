//! macOS readers: `host_statistics` (CPU ticks), `host_statistics64` (memory pages), `sysctl`
//! (swap, pressure level, model, topology, caches) and `getifaddrs` (interface bytes). No root,
//! no private keys, no subprocess; the Mac App Store sandbox allows all of them.
//!
//! The conversion from page counts to [`MemParts`] is pure and tested on every platform; the FFI
//! sits in `macos_sys.rs` and `macos_net.rs`, compiled on macOS only. Interface counters from
//! `getifaddrs` are 32-bit and can wrap on a fast link; the sampler treats a counter that went
//! down as a reset (one interval lost).

#[cfg(target_os = "macos")]
#[path = "macos_net.rs"]
mod net;
#[cfg(target_os = "macos")]
#[path = "macos_sys.rs"]
mod sys;

use crate::{HostSource, HostStatic, IfDetail, MemParts, ProcMem, Reading, Want, pressure};

/// The macOS source. A unit value (the frozen `source()` builds it that way).
pub struct MacSource;

/// Page counts of `vm_statistics64` that the composition needs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pages {
    /// Free pages.
    pub free: u64,
    /// Wired pages.
    pub wired: u64,
    /// Anonymous (app) pages.
    pub internal: u64,
    /// File-backed pages.
    pub external: u64,
    /// Purgeable pages.
    pub purgeable: u64,
    /// Speculative pages.
    pub speculative: u64,
    /// Pages held by the compressor.
    pub compressor: u64,
}

/// Activity Monitor's composition: Wired, App (internal - purgeable), Compressed, Cached files
/// (external + purgeable + speculative), Free; used = app + wired + compressed.
#[must_use]
pub fn mem_parts(
    p: Pages,
    page: u64,
    total: u64,
    swap: Option<(u64, u64)>,
    level: Option<u32>,
) -> MemParts {
    let app = p.internal.saturating_sub(p.purgeable) * page;
    let wired = p.wired * page;
    let compressed = p.compressor * page;
    let used = (app + wired + compressed).min(total);
    let (pressure, why) = pressure::macos(level);
    MemParts {
        total,
        available: total - used,
        wired: Some(wired),
        app: Some(app),
        compressed: Some(compressed),
        cached: Some((p.external + p.purgeable + p.speculative) * page),
        free: Some(p.free * page),
        swap_used: swap.map(|(used, _)| used),
        swap_total: swap.map(|(_, total)| total),
        pressure,
        pressure_why: why,
        ..MemParts::default()
    }
}

#[cfg(target_os = "macos")]
impl HostSource for MacSource {
    fn read(&mut self, _want: Want) -> Reading {
        sys::read()
    }

    fn gpu_present(&mut self) -> bool {
        false
    }

    fn static_info(&mut self) -> HostStatic {
        sys::static_info()
    }

    fn net_detail(&mut self) -> Vec<IfDetail> {
        net::net_detail()
    }

    fn process_memory(&mut self, _pids: &[u32]) -> Vec<ProcMem> {
        Vec::new()
    }
}

#[cfg(not(target_os = "macos"))]
impl HostSource for MacSource {
    fn read(&mut self, _want: Want) -> Reading {
        crate::blank_reading()
    }

    fn gpu_present(&mut self) -> bool {
        false
    }

    fn static_info(&mut self) -> HostStatic {
        HostStatic::default()
    }

    fn net_detail(&mut self) -> Vec<IfDetail> {
        Vec::new()
    }

    fn process_memory(&mut self, _pids: &[u32]) -> Vec<ProcMem> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Pressure;

    #[test]
    fn page_counts_become_activity_monitor_parts() {
        let page = 16_384;
        let pages = Pages {
            free: 10_000,
            wired: 100_000,
            internal: 300_000,
            external: 150_000,
            purgeable: 20_000,
            speculative: 5_000,
            compressor: 50_000,
        };
        let total = 16 << 30;
        let mem = mem_parts(pages, page, total, Some((1 << 30, 2 << 30)), Some(2));
        assert_eq!(mem.app, Some(280_000 * page));
        assert_eq!(mem.wired, Some(100_000 * page));
        assert_eq!(mem.compressed, Some(50_000 * page));
        assert_eq!(mem.cached, Some(175_000 * page));
        assert_eq!(mem.used(), 430_000 * page);
        assert_eq!(
            (mem.swap_used, mem.swap_total),
            (Some(1 << 30), Some(2 << 30))
        );
        assert_eq!(mem.pressure, Pressure::Elevated);
        let full = mem_parts(
            Pages {
                wired: u64::MAX / page / 2,
                ..pages
            },
            page,
            total,
            None,
            None,
        );
        assert_eq!(full.available, 0, "used never passes the total");
        assert_eq!(full.pressure, Pressure::Unknown);
    }
}
