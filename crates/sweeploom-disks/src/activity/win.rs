//! Windows disk counters: `IOCTL_DISK_PERFORMANCE` on `\\.\PhysicalDriveN`, opened with access 0.
//! Owner: package D4. **Stub.**

use crate::DiskError;

use super::{CounterSource, Counters, Device};

/// Reads the 88-byte `DISK_PERFORMANCE` of every disk (D4).
pub struct WinCounters;

impl CounterSource for WinCounters {
    fn devices(&mut self) -> Vec<Device> {
        Vec::new()
    }

    fn read(&mut self) -> Vec<(String, Result<Counters, DiskError>)> {
        Vec::new()
    }
}
