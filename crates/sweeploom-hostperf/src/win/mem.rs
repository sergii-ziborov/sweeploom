//! Memory: composition, commit, pools, page files, RAM hardware, per-process memory. Owner: O. Stub.

use crate::{MemParts, ProcMem, RamInfo};

/// One memory reading. `detail` adds composition, pools and page files.
#[must_use]
pub fn read(_detail: bool) -> MemParts {
    MemParts::default()
}

/// The RAM modules from the SMBIOS table (`GetSystemFirmwareTable`), without admin rights.
#[must_use]
pub fn ram_info() -> RamInfo {
    RamInfo::default()
}

/// Memory of `pids` (`GetProcessMemoryInfo`), with the growth since the last call.
#[must_use]
pub fn process_memory(_pids: &[u32]) -> Vec<ProcMem> {
    Vec::new()
}
