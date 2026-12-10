//! Fake counters and fake history for tests and shots. Deterministic.
//!
//! The two disks are those of the fake machine (`crate::fake_data`). Disk 0 has a weekday build
//! pattern from 10:00 to 18:00 UTC; disk 1 has a backup at 02:00 UTC every day. History: 28 days of
//! hour points, 24 hours of minute points and 120 seconds of live points, ending at `NOW_MS`.

use sweeploom_history::tiered::{Fold, Tiered};

use crate::DiskError;
use crate::fake_data::{NOW_MS, disks};

use super::{CounterSource, Counters, Device, DiskPoint, NO_TEMP};

const SECOND: u64 = 10_000_000;

/// Counters that advance one second per read.
pub struct FakeCounters {
    reads: u64,
    state: [Counters; 2],
}

impl Default for FakeCounters {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeCounters {
    /// Two disks with a few days of uptime behind them.
    #[must_use]
    pub fn new() -> Self {
        let base = |bytes: u64| Counters {
            clock_100ns: 133_000_000_000_000_000,
            read_bytes: bytes,
            write_bytes: bytes / 2,
            reads: 1_000_000,
            writes: 2_000_000,
            read_time_100ns: Some(5_000_000_000),
            write_time_100ns: Some(9_000_000_000),
            idle_100ns: Some(1_000_000_000_000),
            in_flight: Some(0),
            ..Counters::default()
        };
        Self {
            reads: 0,
            state: [base(27_400_000_000_000), base(12_000_000_000_000)],
        }
    }

    /// Start counting from zero, as after a reboot or a re-plug of the first disk.
    pub fn reset(&mut self) {
        let clock = self.state[0].clock_100ns;
        self.state[0] = Counters {
            clock_100ns: clock,
            ..Counters::default()
        };
    }
}

impl CounterSource for FakeCounters {
    fn devices(&mut self) -> Vec<Device> {
        disks()
            .iter()
            .map(|disk| Device {
                local: format!("disk{}", disk.id.number),
                number: Some(disk.id.number),
                name: disk.model.clone(),
            })
            .collect()
    }

    fn read(&mut self) -> Vec<(String, Result<Counters, DiskError>)> {
        self.reads += 1;
        let busy = (self.reads % 20) * 30;
        for (index, counters) in self.state.iter_mut().enumerate() {
            let scale = 1 + index as u64 * 4;
            counters.clock_100ns += SECOND;
            counters.read_bytes += 2_000_000 * scale * (1 + busy / 100);
            counters.write_bytes += 500_000 * scale;
            counters.reads += 40 + busy;
            counters.writes += 90;
            counters.read_time_100ns = counters
                .read_time_100ns
                .map(|t| t + (40 + busy) * 1_500 * scale);
            counters.write_time_100ns = counters.write_time_100ns.map(|t| t + 90 * 2_000 * scale);
            counters.idle_100ns = counters
                .idle_100ns
                .map(|t| t + SECOND - SECOND * busy / 1000);
        }
        self.state
            .iter()
            .enumerate()
            .map(|(index, counters)| (format!("disk{index}"), Ok(counters.clone())))
            .collect()
    }
}

/// A deterministic 0..1000 value for one minute and lane.
fn noise(minute: u64, lane: u64) -> u64 {
    let mut z =
        minute.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ lane.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    (z ^ (z >> 31)) % 1000
}

/// Weekday of a unix time, 0 = Sunday.
fn weekday(unix_s: u64) -> u64 {
    (unix_s / 86_400 + 4) % 7
}

/// The minute-level model of one disk (60 s starting at `at`).
fn minute_point(disk: usize, at: u32) -> DiskPoint {
    let unix = u64::from(at);
    let (hour, day) = (unix / 3600 % 24, weekday(unix));
    let (busy, mb_read, mb_write) = if disk == 0 {
        let working = (1..=5).contains(&day) && (10..18).contains(&hour);
        // Compiles come in bursts: busy for about three minutes out of every five.
        let burst = working && (unix / 60) % 5 < 3;
        if burst {
            (
                350 + noise(unix / 60, 1) / 3,
                8 + noise(unix / 60, 2) / 25,
                12 + noise(unix / 60, 3) / 15,
            )
        } else {
            (3 + noise(unix / 60, 1) / 60, 0, 0)
        }
    } else if hour == 2 {
        (
            700 + noise(unix / 60, 1) / 5,
            90 + noise(unix / 60, 2) / 30,
            20 + noise(unix / 60, 3) / 50,
        )
    } else {
        (noise(unix / 60, 1) / 200, 0, 0)
    };
    let kb = |mb: u64, extra: u64| (mb * 1024 + extra) * 1024 * 60;
    let resp = if disk == 0 {
        150 + busy * 2
    } else {
        6_000 + busy * 9
    };
    DiskPoint {
        at,
        secs: 60,
        flags: 0,
        temp_c: if disk == 0 {
            38 + (busy / 70) as i8
        } else {
            36 + (busy / 110) as i8
        },
        read: kb(mb_read, noise(unix / 60, 4) / 20),
        write: kb(mb_write, 30 + noise(unix / 60, 5) / 10),
        busy_permille: busy as u16,
        busy_max_permille: (busy + 120).min(1000) as u16,
        resp_us: resp as u32,
        requests: (busy * 40 + 60) as u32,
        queue_x100: (busy / 4 + 1) as u16,
    }
}

/// History per disk key (`DiskId.unique`): 28 days of hours, 24 hours of minutes, 120 live seconds.
#[must_use]
pub fn fake_history() -> Vec<(String, Tiered<DiskPoint>)> {
    let end = u32::try_from(NOW_MS / 1000).unwrap_or(u32::MAX) / 60 * 60;
    let start = end - 28 * 86_400;
    disks()
        .iter()
        .enumerate()
        .map(|(index, disk)| {
            let mut tiered = Tiered::new(120, 1440, 672);
            let mut hour = DiskPoint::empty_at(start);
            for at in (start..end).step_by(60) {
                let point = minute_point(index, at);
                if at % 3600 == 0 && hour.secs > 0 {
                    tiered.hour.push(hour);
                    hour = DiskPoint::empty_at(at);
                } else if at % 3600 == 0 {
                    hour = DiskPoint::empty_at(at);
                }
                hour.fold(&point);
                if at >= end - 86_400 {
                    tiered.minute.push(point);
                }
            }
            tiered.hour.push(hour);
            for second in 0..120_u32 {
                let at = end - 120 + second;
                let mut live = minute_point(index, end - 60).part(at, 1);
                live.temp_c = if second % 40 == 0 {
                    live.temp_c
                } else {
                    NO_TEMP
                };
                tiered.fast.push(live);
            }
            (disk.id.unique.clone(), tiered)
        })
        .collect()
}

#[cfg(test)]
#[path = "fake_tests.rs"]
mod tests;
