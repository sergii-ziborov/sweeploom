//! Linux disk counters from `/proc/diskstats`. Owner: package D4. **Stub.**

use crate::DiskError;

use super::{CounterSource, Counters, Device};

/// Reads whole disks from `/proc/diskstats` (D4).
pub struct LinuxCounters;

impl CounterSource for LinuxCounters {
    fn devices(&mut self) -> Vec<Device> {
        Vec::new()
    }

    fn read(&mut self) -> Vec<(String, Result<Counters, DiskError>)> {
        Vec::new()
    }
}
