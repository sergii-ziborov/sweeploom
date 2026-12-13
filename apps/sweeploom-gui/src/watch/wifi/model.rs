//! The data the Wi-Fi classifier and judge pass around: settled disconnects, what the listener
//! said, the current link, the shapes and what fired.

use std::time::{Duration, SystemTime};

use sweeploom_watchos::wifi::{Frame, Mac, Pmf, Security, Ssid, Status};

use super::Cause;
use crate::watch::types::Severity;

/// One disconnect, while it settles.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Gone {
    pub at: SystemTime,
    pub iface: String,
    pub ssid: Option<Ssid>,
    pub bssid: Option<Mac>,
    pub by_ap: Option<bool>,
    pub reason: Option<u16>,
    pub os_code: Option<u32>,
    pub os_text: Option<String>,
    /// The event log's own reason code (8003), kept apart: `os_code` keeps the first code seen.
    pub log_code: Option<u32>,
    /// Windows said `disconnecting` first.
    pub windows_first: bool,
    /// A frame from this computer ended it.
    pub sa_own: bool,
    /// Frames from the access point around it.
    pub frames: u32,
    pub roam: bool,
    pub local_before: bool,
    /// Signal quality just before.
    pub signal: Option<u8>,
}

/// What the judge gets.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Out {
    /// A settled disconnect and its cause.
    Gone(Box<Gone>, Cause),
    /// A deauthentication or disassociation frame.
    Frame {
        at: SystemTime,
        frame: Frame,
        bssid: Mac,
        reason: Option<u16>,
        dropped: bool,
        monitor: bool,
    },
    /// A link came up, or more is known about it.
    Join {
        at: SystemTime,
        iface: String,
        ssid: Option<Ssid>,
        bssid: Option<Mac>,
        security: Security,
        pmf: Pmf,
    },
    /// The listener's status.
    Status(Status),
}

/// Which shape fired.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shape {
    Unprot,
    Frames,
    Monitor,
    Drops,
    Twin,
    NoPmf,
}

impl Shape {
    /// The target suffix.
    pub(super) const fn id(self) -> &'static str {
        match self {
            Self::Unprot => "unprot",
            Self::Frames => "frames",
            Self::Monitor => "monitor",
            Self::Drops => "drops",
            Self::Twin => "twin",
            Self::NoPmf => "nopmf",
        }
    }
}

/// The settings the judge reads.
#[derive(Clone, Copy, Debug)]
pub(super) struct Limits {
    /// `drops` and `frames`: this many in this many minutes.
    pub drops: (u8, u8),
    /// Raise `nopmf`.
    pub pmf_note: bool,
}

/// The current link.
#[derive(Clone, Debug)]
pub(super) struct Now {
    pub iface: String,
    pub ssid: Option<Ssid>,
    pub bssid: Option<Mac>,
    pub security: Option<Security>,
    pub pmf: Pmf,
    pub up: bool,
    /// When the link came up.
    pub since: Option<SystemTime>,
}

impl Default for Now {
    fn default() -> Self {
        Self {
            iface: String::new(),
            ssid: None,
            bssid: None,
            security: None,
            pmf: Pmf::Unknown,
            up: false,
            since: None,
        }
    }
}

/// What fired.
#[derive(Clone, Debug)]
pub(super) struct Fired {
    pub shape: Shape,
    pub severity: Severity,
    pub at: SystemTime,
    pub n: usize,
    pub mins: u64,
    pub reason: Option<u16>,
    /// The access point of the frames, or the one before the twin.
    pub bssid: Option<Mac>,
    /// The twin's access point.
    pub after: Option<Mac>,
    pub security: Option<(Security, Security)>,
    pub local_twin: bool,
    pub link: Now,
}

impl Fired {
    /// A shape that fired now, about `link`; the counts are filled in by the caller.
    pub(super) fn new(shape: Shape, severity: Severity, at: SystemTime, link: &Now) -> Self {
        Self {
            shape,
            severity,
            at,
            n: 0,
            mins: 0,
            reason: None,
            bssid: link.bssid,
            after: None,
            security: None,
            local_twin: false,
            link: link.clone(),
        }
    }
}
/// Reasons 3, 4, 5 and 8 (restart, inactivity, full, leaving) count half.
pub(super) const fn weight(reason: Option<u16>) -> f32 {
    match reason {
        Some(3 | 4 | 5 | 8) => 0.5,
        _ => 1.0,
    }
}

pub(super) fn keep_since<T>(
    list: &mut Vec<T>,
    at: impl Fn(&T) -> SystemTime,
    now: SystemTime,
    span: Duration,
) {
    let old = now.checked_sub(span).unwrap_or(SystemTime::UNIX_EPOCH);
    list.retain(|item| at(item) >= old);
}

pub(super) fn mins(first: SystemTime, last: SystemTime) -> u64 {
    last.duration_since(first)
        .map_or(1, |d| d.as_secs().div_ceil(60).max(1))
}
