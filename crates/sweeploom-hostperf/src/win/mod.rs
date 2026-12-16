//! Windows readers. Everything is read without admin rights and without a subprocess.
//!
//! CPU from per-processor times (`NtQuerySystemInformation`), PDH `Processor Information`,
//! `GetPerformanceInfo` and `CallNtPowerInformation`; memory from `GlobalMemoryStatusEx`,
//! `GetPerformanceInfo`, PDH and the SMBIOS table; interfaces from `GetIfTable2` and
//! `GetAdaptersAddresses`; Wi-Fi from the WLAN API; GPU from PDH `GPU Engine`, `GPU Adapter Memory`
//! and `GPU Process Memory`, with adapter facts from D3DKMT, CfgMgr32 and the System event log.
//!
//! [`WinSource`] is a unit value (the frozen `source()` builds it that way), so the readers' state
//! lives with the thread that reads: one sampler thread, one set of PDH queries.

pub mod calc;
#[cfg(windows)]
pub mod cpu;
#[cfg(windows)]
mod ffi;
#[cfg(windows)]
pub mod gpu;
pub mod gpu_build;
#[cfg(windows)]
mod gpu_facts;
pub mod gpu_match;
pub mod gpu_split;
#[cfg(windows)]
mod kmt;
#[cfg(windows)]
pub mod mem;
#[cfg(windows)]
pub mod net;
#[cfg(windows)]
pub mod pdh;
#[cfg(windows)]
mod pnp;
pub mod smbios;
#[cfg(windows)]
mod tdr;
pub mod topology;
pub mod wifi_text;
#[cfg(windows)]
mod wlan;

use crate::{HostSource, HostStatic, IfDetail, ProcMem, Reading, Want};

/// The Windows source.
pub struct WinSource;

#[cfg(windows)]
mod state {
    use std::cell::RefCell;

    use super::{cpu::CpuReader, gpu::GpuReader, mem::MemReader};

    /// Readers of the thread that samples.
    #[derive(Default)]
    pub struct State {
        pub cpu: CpuReader,
        pub mem: MemReader,
        pub gpu: GpuReader,
    }

    thread_local! {
        static STATE: RefCell<State> = RefCell::new(State::default());
    }

    /// Run `f` with this thread's readers.
    pub fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
        STATE.with(|state| f(&mut state.borrow_mut()))
    }
}

#[cfg(windows)]
impl HostSource for WinSource {
    fn read(&mut self, want: Want) -> Reading {
        state::with(|s| Reading {
            at_ms: crate::now_ms(),
            cpu: s.cpu.read(want.cpu_detail),
            mem: s.mem.read(want.mem_detail),
            net: net::totals(),
            gpu: if want.gpu { s.gpu.read() } else { None },
        })
    }

    fn gpu_present(&mut self) -> bool {
        state::with(|s| s.gpu.present())
    }

    fn static_info(&mut self) -> HostStatic {
        let build = ffi::reg_text(
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            "CurrentBuild",
        );
        let name = ffi::reg_text(
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            "ProductName",
        );
        // ProductName still says "Windows 10" on Windows 11; the build number tells them apart.
        let os = name.map(
            |name| match build.as_deref().and_then(|b| b.parse::<u32>().ok()) {
                Some(b) if b >= 22_000 => {
                    format!("{} {b}", name.replace("Windows 10", "Windows 11"))
                }
                Some(b) => format!("{name} {b}"),
                None => name,
            },
        );
        HostStatic {
            cpu: cpu::static_info(),
            ram: smbios::parse(&ffi::smbios()),
            os,
        }
    }

    fn net_detail(&mut self) -> Vec<IfDetail> {
        net::detail()
    }

    fn process_memory(&mut self, pids: &[u32]) -> Vec<ProcMem> {
        state::with(|s| s.mem.process_memory(pids))
    }
}

#[cfg(not(windows))]
impl HostSource for WinSource {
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
