//! Windows readers. Owner: package O. Stubs in P0: no counter is opened, nothing is read.
//!
//! Plan: CPU from `GetSystemTimes`, `NtQuerySystemInformation` (interrupt and DPC) and PDH
//! `Processor Information`; memory from `GlobalMemoryStatusEx`, `GetPerformanceInfo`, PDH and the
//! SMBIOS table; interfaces from `GetIfTable2` and `GetAdaptersAddresses`; Wi-Fi from the WLAN API;
//! GPU from PDH `GPU Engine`, `GPU Adapter Memory` and `GPU Process Memory`.

pub mod cpu;
pub mod gpu;
pub mod mem;
pub mod net;
pub mod pdh;

use crate::{HostSource, HostStatic, IfDetail, ProcMem, Reading, Want, blank_reading};

/// The Windows source.
pub struct WinSource;

impl HostSource for WinSource {
    fn read(&mut self, _want: Want) -> Reading {
        blank_reading()
    }

    fn gpu_present(&mut self) -> bool {
        false
    }

    fn static_info(&mut self) -> HostStatic {
        HostStatic::default()
    }

    fn net_detail(&mut self) -> Vec<IfDetail> {
        net::detail()
    }

    fn process_memory(&mut self, pids: &[u32]) -> Vec<ProcMem> {
        mem::process_memory(pids)
    }
}
