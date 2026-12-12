//! macOS disk counters from `sysinfo::Disk::usage()`: bytes only, grouped by whole disk.
//! Owner: package D4.
//!
//! sysinfo reports the IOKit byte counters of each mounted volume. The volumes of one APFS container
//! (`disk3s1s1`, `disk3s5`, ...) share one block driver and report the same totals, so they are
//! grouped by the `diskN` prefix of the BSD name and counted once. Busy time, response time and queue
//! are not available without an administrator password, so they stay `None`.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use crate::DiskError;

use super::{CounterSource, Counters, Device};

/// Reads bytes read and written per whole disk (D4).
pub struct MacCounters;

/// `disk3` from `disk3s1s1` or `/dev/disk3s5`; `None` for a name that is not a BSD disk name.
pub(super) fn whole_disk(bsd_name: &str) -> Option<String> {
    let name = bsd_name.strip_prefix("/dev/").unwrap_or(bsd_name);
    let digits = name.strip_prefix("disk")?;
    let end = digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len());
    (end > 0).then(|| format!("disk{}", &digits[..end]))
}

/// `(bsd name, bytes read, bytes written)` per volume to one entry per whole disk. A disk's
/// volumes share the counters, so the group takes the largest value, not the sum.
pub(super) fn group(volumes: &[(String, u64, u64)]) -> Vec<(String, u64, u64)> {
    let mut out: Vec<(String, u64, u64)> = Vec::new();
    for (name, read, write) in volumes {
        let Some(whole) = whole_disk(name) else {
            continue;
        };
        match out.iter_mut().find(|(known, ..)| *known == whole) {
            Some(entry) => {
                entry.1 = entry.1.max(*read);
                entry.2 = entry.2.max(*write);
            }
            None => out.push((whole, *read, *write)),
        }
    }
    out.sort();
    out
}

#[cfg(target_os = "macos")]
fn current() -> Vec<(String, u64, u64)> {
    use std::cell::RefCell;

    use sysinfo::{DiskRefreshKind, Disks};

    thread_local! {
        static DISKS: RefCell<Option<Disks>> = const { RefCell::new(None) };
    }
    DISKS.with(|cell| {
        let mut slot = cell.borrow_mut();
        let disks = slot.get_or_insert_with(Disks::new);
        disks.refresh_specifics(true, DiskRefreshKind::nothing().with_io_usage());
        let volumes: Vec<(String, u64, u64)> = disks
            .list()
            .iter()
            .map(|disk| {
                let usage = disk.usage();
                (
                    disk.name().to_string_lossy().into_owned(),
                    usage.total_read_bytes,
                    usage.total_written_bytes,
                )
            })
            .collect();
        group(&volumes)
    })
}

#[cfg(not(target_os = "macos"))]
fn current() -> Vec<(String, u64, u64)> {
    Vec::new()
}

impl CounterSource for MacCounters {
    fn devices(&mut self) -> Vec<Device> {
        current()
            .into_iter()
            .map(|(name, ..)| Device {
                local: name.clone(),
                number: None,
                name,
            })
            .collect()
    }

    fn read(&mut self) -> Vec<(String, Result<Counters, DiskError>)> {
        let clock_100ns = super::linux::mono_100ns();
        current()
            .into_iter()
            .map(|(name, read_bytes, write_bytes)| {
                (
                    name,
                    Ok(Counters {
                        clock_100ns,
                        read_bytes,
                        write_bytes,
                        ..Counters::default()
                    }),
                )
            })
            .collect()
    }
}
