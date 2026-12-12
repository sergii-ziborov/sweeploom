//! Linux disk counters from `/proc/diskstats`. Owner: package D4.
//!
//! One line per block device: major, minor, name, then eleven counters (4.18 adds four for discards
//! and 5.5 two for flushes; they are ignored, so lines of any length from 14 words up parse).
//! Sectors are always 512 bytes here, whatever the device's own sector size. Only whole disks are
//! kept: names that `/sys/block` lists, minus loop, RAM, zram, optical, floppy, device-mapper and md
//! devices.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::sync::OnceLock;
use std::time::Instant;

use crate::DiskError;

use super::{CounterSource, Counters, Device};

const SECTOR: u64 = 512;
const TICKS_PER_MS: u64 = 10_000;
/// Words in the shortest line that carries all eleven counters.
const MIN_WORDS: usize = 14;
/// Names that are not physical disks.
const SKIP: [&str; 7] = ["loop", "ram", "zram", "sr", "fd", "dm-", "md"];

/// Reads whole disks from `/proc/diskstats` (D4).
pub struct LinuxCounters;

/// A monotonic clock in 100 ns, from the first call. Counters carry no clock of their own here.
pub(super) fn mono_100ns() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    let nanos = START.get_or_init(Instant::now).elapsed().as_nanos();
    u64::try_from(nanos / 100).unwrap_or(u64::MAX)
}

/// Every device line of `/proc/diskstats` with its counters. Short or garbled lines are skipped.
pub(super) fn parse_diskstats(text: &str, clock_100ns: u64) -> Vec<(String, Counters)> {
    text.lines()
        .filter_map(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            if words.len() < MIN_WORDS {
                return None;
            }
            let at = |index: usize| words[index].parse::<u64>().ok();
            Some((
                words[2].to_owned(),
                Counters {
                    clock_100ns,
                    read_bytes: at(5)?.saturating_mul(SECTOR),
                    write_bytes: at(9)?.saturating_mul(SECTOR),
                    reads: at(3)?,
                    writes: at(7)?,
                    read_time_100ns: Some(at(6)?.saturating_mul(TICKS_PER_MS)),
                    write_time_100ns: Some(at(10)?.saturating_mul(TICKS_PER_MS)),
                    busy_ms: Some(at(12)?),
                    weighted_ms: Some(at(13)?),
                    in_flight: Some(u32::try_from(at(11)?).unwrap_or(u32::MAX)),
                    ..Counters::default()
                },
            ))
        })
        .collect()
}

/// A name that may be a physical disk: not loop, RAM, zram, optical, floppy, device-mapper or md.
pub(super) fn may_be_disk(name: &str) -> bool {
    !SKIP.iter().any(|prefix| name.starts_with(prefix))
}

/// Keep the whole disks: names that `/sys/block` lists (partitions are not there) and that
/// [`may_be_disk`] allows.
pub(super) fn whole_disks(
    stats: Vec<(String, Counters)>,
    sys_block: &[String],
) -> Vec<(String, Counters)> {
    stats
        .into_iter()
        .filter(|(name, _)| may_be_disk(name) && sys_block.iter().any(|b| b == name))
        .collect()
}

fn sys_block() -> Vec<String> {
    std::fs::read_dir("/sys/block")
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|entry| entry.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default()
}

fn current() -> Result<Vec<(String, Counters)>, DiskError> {
    let text = std::fs::read_to_string("/proc/diskstats")
        .map_err(|error| DiskError::Io(format!("Could not read /proc/diskstats: {error}")))?;
    Ok(whole_disks(
        parse_diskstats(&text, mono_100ns()),
        &sys_block(),
    ))
}

impl CounterSource for LinuxCounters {
    fn devices(&mut self) -> Vec<Device> {
        current()
            .unwrap_or_default()
            .into_iter()
            .map(|(name, _)| Device {
                local: name.clone(),
                number: None,
                name,
            })
            .collect()
    }

    fn read(&mut self) -> Vec<(String, Result<Counters, DiskError>)> {
        match current() {
            Ok(list) => list
                .into_iter()
                .map(|(name, counters)| (name, Ok(counters)))
                .collect(),
            Err(error) => vec![("diskstats".to_owned(), Err(error))],
        }
    }
}
