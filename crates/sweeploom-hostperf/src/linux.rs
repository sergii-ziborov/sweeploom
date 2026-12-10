//! Linux readers (`/proc`, `/sys`). Owner: package O. Stub in P0.

use crate::{HostSource, HostStatic, IfDetail, ProcMem, Reading, Want, blank_reading};

/// The Linux source.
pub struct LinuxSource;

impl HostSource for LinuxSource {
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
        Vec::new()
    }

    fn process_memory(&mut self, _pids: &[u32]) -> Vec<ProcMem> {
        Vec::new()
    }
}
