//! Host CPU, memory, network and GPU readings for the Overview metric modals.
//!
//! The process table already has per-process numbers; this crate adds what only the host knows:
//! the CPU load split and clock, memory composition and commit, interface counters and adapter
//! details, and GPU engines. Everything is read without admin rights and without a subprocess.
//!
//! **Contract status (Add-on M0):** the types, the trait and [`fake`] are final. Package O landed
//! the platform sources. M1 adds defaulted GPU fields (adapter kind, driver, issues, per-adapter
//! processes, the NPU) and renames nothing.

use std::time::{SystemTime, UNIX_EPOCH};

pub mod fake;
mod fake_data;
mod fake_gpu;
pub mod gpu_kind;
mod gpu_name;
pub mod linux;
pub mod macos;
pub mod pressure;
mod types_cpu;
mod types_gpu;
mod types_mem;
mod types_net;
pub mod win;

pub use gpu_kind::problem_text;
pub use gpu_name::{gpu_instance, gpu_luid, gpu_process_instance};
pub use types_cpu::{CacheInfo, CacheKind, CoreExtra, CpuExtra, CpuStatic, Throttle};
pub use types_gpu::{
    AdapterKind, DriverInfo, GpuAdapter, GpuEngine, GpuIssue, GpuNow, GpuProc, MemPool, MemUse,
};
pub use types_mem::{MemParts, PageFile, ProcMem, RamInfo, RamModule};
pub use types_net::{IfDetail, IfKind, IfTotals, WifiBand, WifiInfo, wifi_channel};

/// How tight memory is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pressure {
    /// Nothing to worry about.
    Normal,
    /// Memory is getting scarce.
    Elevated,
    /// Memory is scarce.
    High,
    /// The OS does not say.
    #[default]
    Unknown,
}

impl Pressure {
    /// "Normal", "Elevated", "High" or "Unknown".
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Elevated => "Elevated",
            Self::High => "High",
            Self::Unknown => "Unknown",
        }
    }
}

/// What the caller wants in this reading. The expensive parts are off unless asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Want {
    /// GPU counters (a few milliseconds on Windows).
    pub gpu: bool,
    /// Memory composition, pools and page files.
    pub mem_detail: bool,
    /// Per logical processor clock and parking, scheduler counters.
    pub cpu_detail: bool,
}

/// One reading of the host.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    /// When it was taken, unix milliseconds.
    pub at_ms: u64,
    /// CPU.
    pub cpu: CpuExtra,
    /// Memory.
    pub mem: MemParts,
    /// Hardware interfaces, cumulative bytes.
    pub net: Vec<IfTotals>,
    /// GPU; `None` when not asked for, not present, or on the first reading (rates need two).
    pub gpu: Option<GpuNow>,
}

/// What does not change while the program runs. Read once.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostStatic {
    /// Processor model, topology and caches.
    pub cpu: CpuStatic,
    /// Memory hardware.
    pub ram: RamInfo,
    /// Operating system name and build, such as "Windows 11 Enterprise 26300".
    pub os: Option<String>,
}

/// A source of host readings. One per sampler thread.
pub trait HostSource: Send {
    /// Read the host now. Counters are cumulative; the caller computes rates.
    fn read(&mut self, want: Want) -> Reading;
    /// The machine has GPU counters.
    fn gpu_present(&mut self) -> bool;
    /// Model, topology, caches and RAM hardware.
    fn static_info(&mut self) -> HostStatic;
    /// Adapter details: addresses, gateways, DNS, Wi-Fi. Slower than `read`; call about every 5 s.
    fn net_detail(&mut self) -> Vec<IfDetail>;
    /// Private bytes, working set and commit of `pids`, with the growth since the last call.
    fn process_memory(&mut self, pids: &[u32]) -> Vec<ProcMem>;
}

/// Unix milliseconds now.
#[must_use]
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |span| {
            u64::try_from(span.as_millis()).unwrap_or(u64::MAX)
        })
}

/// An empty reading stamped with the time. What a source answers while it is a stub.
#[must_use]
pub fn blank_reading() -> Reading {
    Reading {
        at_ms: now_ms(),
        ..Reading::default()
    }
}

/// The source for this platform. Until package O lands the platform readers it answers with
/// empty readings, which the modals show as "not available".
#[must_use]
pub fn source() -> Box<dyn HostSource> {
    if cfg!(windows) {
        Box::new(win::WinSource)
    } else if cfg!(target_os = "macos") {
        Box::new(macos::MacSource)
    } else {
        Box::new(linux::LinuxSource)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Package O landed the readers: the platform source reads this machine, read-only. The
    /// adapter details are left out because they also ask the Wi-Fi API.
    #[test]
    fn the_platform_source_reads_this_machine_and_stamps_the_reading() {
        let mut source = source();
        let want = Want {
            gpu: false,
            mem_detail: true,
            cpu_detail: true,
        };
        let reading = source.read(want);
        assert!(reading.at_ms > 1_700_000_000_000);
        assert!(reading.gpu.is_none(), "the GPU was not asked for");
        if cfg!(any(windows, target_os = "linux")) {
            assert!(reading.mem.total > 0 && reading.mem.available <= reading.mem.total);
            assert!(source.static_info().cpu.logical_cores >= 1);
        }
        let _ = source.process_memory(&[std::process::id()]);
    }

    #[test]
    fn labels_read_plainly() {
        assert_eq!(Pressure::default(), Pressure::Unknown);
        assert_eq!(Pressure::High.label(), "High");
        assert_eq!(IfKind::Wifi.label(), "Wi-Fi");
    }
}
