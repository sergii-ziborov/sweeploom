//! CPU: load split, clock, scheduler counters, topology and caches. Owner: O. Stub.

use crate::{CpuExtra, CpuStatic};

/// One CPU reading. `detail` adds per-processor clocks, parking and scheduler counters.
#[must_use]
pub fn read(_detail: bool) -> CpuExtra {
    CpuExtra::default()
}

/// Model, topology and caches (`GetLogicalProcessorInformationEx`, the registry).
#[must_use]
pub fn static_info() -> CpuStatic {
    CpuStatic::default()
}
