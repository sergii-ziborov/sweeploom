//! macOS disk counters from `sysinfo::Disk::usage()`: bytes only, grouped by whole disk.
//! Owner: package D4. **Stub.**

use crate::DiskError;

use super::{CounterSource, Counters, Device};

/// Reads bytes read and written per whole disk (D4).
pub struct MacCounters;

impl CounterSource for MacCounters {
    fn devices(&mut self) -> Vec<Device> {
        Vec::new()
    }

    fn read(&mut self) -> Vec<(String, Result<Counters, DiskError>)> {
        Vec::new()
    }
}
