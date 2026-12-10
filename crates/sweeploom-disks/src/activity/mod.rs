//! Disk activity: cumulative counters, the rates derived from them, and the points kept in the
//! history rings. Frozen (Add-on M0). The Windows, Linux and macOS readers are stubs (package D4).
//!
//! Counters are always cumulative, so a one-minute background read loses no bytes: only peaks.

use crate::{DiskError, Platform};

pub mod fake;
mod linux;
mod macos;
mod math;
mod win;

pub use math::{point_from, rates};

/// Cumulative counters of one disk at one read. Never rates.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counters {
    /// Interval clock in 100 ns: `QueryTime` on Windows, a monotonic clock elsewhere. Never wall time.
    pub clock_100ns: u64,
    /// Bytes read.
    pub read_bytes: u64,
    /// Bytes written.
    pub write_bytes: u64,
    /// Read requests. On Windows a `u32` that wraps.
    pub reads: u64,
    /// Write requests. On Windows a `u32` that wraps.
    pub writes: u64,
    /// Time spent reading, summed over requests, in 100 ns (overlap counts twice).
    pub read_time_100ns: Option<u64>,
    /// Time spent writing, summed over requests, in 100 ns.
    pub write_time_100ns: Option<u64>,
    /// Time with nothing in flight, in 100 ns (Windows).
    pub idle_100ns: Option<u64>,
    /// Time with something in flight, in ms (Linux `io_ticks`).
    pub busy_ms: Option<u64>,
    /// Weighted time in queue, in ms (Linux `time_in_queue`).
    pub weighted_ms: Option<u64>,
    /// Requests in flight right now.
    pub in_flight: Option<u32>,
}

/// A disk a source can read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// Key of this disk in `CounterSource::read`: "disk0", "nvme0n1".
    pub local: String,
    /// Windows disk number.
    pub number: Option<u32>,
    /// Name to show when the snapshot does not know the disk yet.
    pub name: String,
}

/// Reads the counters of every disk.
pub trait CounterSource: Send {
    /// The disks present now.
    fn devices(&mut self) -> Vec<Device>;
    /// Counters per `Device.local`. A disk that cannot be read carries its error.
    fn read(&mut self) -> Vec<(String, Result<Counters, DiskError>)>;
}

/// The source for `platform`: the real reader where this build has one, else the fake one.
#[must_use]
pub fn counter_source(platform: Platform) -> Box<dyn CounterSource> {
    match platform {
        Platform::Windows if cfg!(windows) => Box::new(win::WinCounters),
        Platform::Linux if cfg!(target_os = "linux") => Box::new(linux::LinuxCounters),
        Platform::MacFull | Platform::MacStore if cfg!(target_os = "macos") => {
            Box::new(macos::MacCounters)
        }
        _ => Box::new(fake::FakeCounters::new()),
    }
}

/// What changed between two reads, per second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rates {
    /// Seconds between the reads.
    pub secs: f32,
    /// Bytes read per second.
    pub read_bps: f64,
    /// Bytes written per second.
    pub write_bps: f64,
    /// Read requests per second.
    pub reads_ps: f32,
    /// Write requests per second.
    pub writes_ps: f32,
    /// Share of time with a request in flight, 0 to 100.
    pub busy_pct: Option<f32>,
    /// Average read response in ms.
    pub read_ms: Option<f32>,
    /// Average write response in ms.
    pub write_ms: Option<f32>,
    /// Average queue length (Little's law).
    pub queue: Option<f32>,
    /// Requests in flight at the second read.
    pub in_flight: Option<u32>,
}

/// One bucket of one disk: 40 bytes on disk.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiskPoint {
    /// Unix seconds of the bucket start (the end of the interval for a live point).
    pub at: u32,
    /// Seconds of data in the bucket.
    pub secs: u16,
    /// [`FLAG_SPREAD`] and friends.
    pub flags: u8,
    /// Temperature in Celsius; `i8::MIN` means none.
    pub temp_c: i8,
    /// Bytes read.
    pub read: u64,
    /// Bytes written.
    pub write: u64,
    /// Busy share in permille (0 to 1000), weighted by seconds.
    pub busy_permille: u16,
    /// Highest busy share of any finer point.
    pub busy_max_permille: u16,
    /// Average response in microseconds, weighted by requests.
    pub resp_us: u32,
    /// Requests.
    pub requests: u32,
    /// Average queue length times 100, weighted by seconds.
    pub queue_x100: u16,
}

/// The bucket was spread over a long interval (the data is an average, not exact).
pub const FLAG_SPREAD: u8 = 1;
/// `temp_c` value for "no reading".
pub const NO_TEMP: i8 = i8::MIN;

/// One bucket of one volume: 24 bytes on disk (with padding).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VolumePoint {
    /// Unix seconds of the bucket start.
    pub at: u32,
    /// Used bytes.
    pub used: u64,
    /// Total bytes.
    pub total: u64,
}
