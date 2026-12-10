//! macOS readers (`host_statistics`, `sysctl`, `NET_RT_IFLIST2`). Owner: package O. Stub in P0.
//!
//! `mach_host_self` is deprecated in `libc`; the two calls will sit in one function with
//! `#[allow(deprecated)]` and a comment.

use crate::{HostSource, HostStatic, IfDetail, ProcMem, Reading, Want, blank_reading};

/// The macOS source.
pub struct MacSource;

impl HostSource for MacSource {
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
