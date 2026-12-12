//! Settings of the activity and Wi-Fi rules, kept in `watch-w2.json` (frozen, W2-0).

use serde::{Deserialize, Serialize};
use sweeploom_watchos::wifi::Options;

/// How easily a spike is called.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Sensitivity {
    /// z 5.0 and x8.
    Low,
    /// z 4.0 and x5.
    #[default]
    Normal,
    /// z 3.0 and x3.
    High,
}

impl Sensitivity {
    /// `(z, ratio)` a rate must pass.
    pub(crate) const fn thresholds(self) -> (f32, f32) {
        match self {
            Self::Low => (5.0, 8.0),
            Self::Normal => (4.0, 5.0),
            Self::High => (3.0, 3.0),
        }
    }
}

/// Lowest rate that can be a spike, per metric: percent of a core, MB/s, or new per minute.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Floors {
    /// CPU, percent of one core.
    pub cpu: f32,
    /// Disk read, MB/s.
    pub read: f32,
    /// Disk write, MB/s.
    pub write: f32,
    /// Network upload, MB/s.
    pub up: f32,
    /// Network download, MB/s.
    pub down: f32,
    /// New connections per minute.
    pub conns: f32,
    /// New child processes per minute.
    pub kids: f32,
}

impl Default for Floors {
    fn default() -> Self {
        Self {
            cpu: 50.0,
            read: 20.0,
            write: 20.0,
            up: 1.0,
            down: 10.0,
            conns: 30.0,
            kids: 10.0,
        }
    }
}

/// Everything the Rules tab can change for the new rules.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Settings {
    /// Spike sensitivity.
    pub sensitivity: Sensitivity,
    /// Floors per metric.
    pub floors: Floors,
    /// Warn early (`app.trend`).
    pub trend: bool,
    /// How far ahead the trend looks, 1 to 5 minutes.
    pub horizon_min: u8,
    /// `file.usb_bulk`: read rate that counts, MB/s.
    pub usb_bulk_mbps: f32,
    /// `net.wifi_deauth`: this many drops in this many minutes.
    pub wifi_drops: (u8, u8),
    /// Note networks without frame protection.
    pub wifi_pmf_note: bool,
    /// Linux: read frames from an existing monitor interface.
    pub wifi_monitor: bool,
    /// macOS: read reasons from the system log.
    pub mac_log: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            sensitivity: Sensitivity::Normal,
            floors: Floors::default(),
            trend: true,
            horizon_min: 2,
            usb_bulk_mbps: 5.0,
            wifi_drops: (3, 10),
            wifi_pmf_note: true,
            wifi_monitor: false,
            mac_log: true,
        }
    }
}

impl Settings {
    /// What the Wi-Fi listener may read.
    pub(crate) const fn wifi_options(&self) -> Options {
        Options {
            monitor: self.wifi_monitor,
            mac_log: self.mac_log,
        }
    }
}

/// What is measured per app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Metric {
    /// CPU, percent of one core.
    Cpu,
    /// Disk read, MB/s (on Windows this counts all I/O of the process).
    Read,
    /// Disk write, MB/s.
    Write,
    /// Upload, MB/s (needs byte counts).
    Up,
    /// Download, MB/s (needs byte counts).
    Down,
    /// New connections per minute.
    Conns,
    /// New child processes per minute.
    Kids,
}

impl Metric {
    /// All seven, in table order.
    pub(crate) const ALL: [Self; 7] = [
        Self::Cpu,
        Self::Read,
        Self::Write,
        Self::Up,
        Self::Down,
        Self::Conns,
        Self::Kids,
    ];

    /// The id used in the store and in alert targets.
    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Read => "read",
            Self::Write => "write",
            Self::Up => "up",
            Self::Down => "down",
            Self::Conns => "conns",
            Self::Kids => "kids",
        }
    }

    /// Word for titles: "write jumped to ...".
    pub(crate) const fn word(self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::Read => "disk read",
            Self::Write => "write",
            Self::Up => "upload",
            Self::Down => "download",
            Self::Conns => "new connections",
            Self::Kids => "new child processes",
        }
    }
}
