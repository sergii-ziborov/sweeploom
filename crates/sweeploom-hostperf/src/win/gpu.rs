//! GPU engines and memory from PDH. Owner: O. Stub.

use crate::GpuNow;

/// The GPU counters exist on this machine.
#[must_use]
pub fn present() -> bool {
    false
}

/// One reading; `None` on the first call (rates need two collections).
#[must_use]
pub fn read() -> Option<GpuNow> {
    None
}
