//! Time text for the pill and the bar, and the stall detector.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sweeploom_rewind::STALL_CLEAR;

/// Local time of day, `14:03:12`.
#[must_use]
pub(crate) fn hms(at: SystemTime) -> String {
    hms_with(at, sweeploom_network::local_utc_offset_secs(at))
}

/// `hms` for a known zone offset in seconds.
#[must_use]
pub(crate) fn hms_with(at: SystemTime, offset_secs: i64) -> String {
    let unix = at
        .duration_since(UNIX_EPOCH)
        .map_or(0, |span| i64::try_from(span.as_secs()).unwrap_or(0));
    let day = (unix + offset_secs).rem_euclid(86_400);
    format!("{:02}:{:02}:{:02}", day / 3600, (day % 3600) / 60, day % 60)
}

/// How long ago: `45 s`, `2 m 14 s`, `1 h 03 m`.
#[must_use]
pub(crate) fn ago(span: Duration) -> String {
    let secs = span.as_secs();
    match secs {
        0..60 => format!("{secs} s"),
        60..3600 => format!("{} m {:02} s", secs / 60, secs % 60),
        _ => format!("{} h {:02} m", secs / 3600, (secs % 3600) / 60),
    }
}

/// Offset before now for the readout: `\u{2212}2:14`, or `\u{2212}1:03:12` from an hour.
#[must_use]
pub(crate) fn minus(span: Duration) -> String {
    let secs = span.as_secs();
    if secs >= 3600 {
        format!(
            "\u{2212}{}:{:02}:{:02}",
            secs / 3600,
            (secs % 3600) / 60,
            secs % 60
        )
    } else {
        format!("\u{2212}{}:{:02}", secs / 60, secs % 60)
    }
}

/// Notices a stall between two UI frames by wall clock. The app repaints at
/// least every 2 s while visible, so a longer silence means the machine slept
/// or the process was frozen.
#[derive(Default)]
pub(crate) struct Heartbeat {
    last: Option<SystemTime>,
}

impl Heartbeat {
    /// Record a drawn frame. True when it came more than `STALL_CLEAR` after
    /// the one before. A clock that moved backwards is not a stall.
    pub(crate) fn beat(&mut self, now: SystemTime) -> bool {
        self.beat_with(now, false)
    }

    /// `beat` that knows the window is `away` (minimized or hidden). Frames
    /// are not expected then, so silence is no stall, and the clock starts over:
    /// the first frame after the window is back compares with nothing.
    pub(crate) fn beat_with(&mut self, now: SystemTime, away: bool) -> bool {
        if away {
            self.last = None;
            return false;
        }
        let stalled = self
            .last
            .and_then(|last| now.duration_since(last).ok())
            .is_some_and(|gap| gap > STALL_CLEAR);
        self.last = Some(now);
        stalled
    }

    /// Forget the last frame: the window was hidden, or has just been shown.
    pub(crate) fn reset(&mut self) {
        self.last = None;
    }
}
