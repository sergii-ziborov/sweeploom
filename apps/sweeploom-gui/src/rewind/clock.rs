//! Time text for the pill and the bar, and the stall detector.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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

/// Notices a stall between two UI frames. The app repaints at least every 2 s
/// while visible, so a longer wall-clock silence means the machine slept or
/// the process was frozen. A minimized or hidden window draws few frames, so
/// there only the part of the gap that the monotonic clock did not see counts:
/// `Instant` stands still while the machine is suspended (Linux, macOS), the
/// wall clock does not. On Windows the OS suspend notification covers it.
#[derive(Default)]
pub(crate) struct Heartbeat {
    last: Option<Frame>,
}

/// The last drawn frame on both clocks.
struct Frame {
    wall: SystemTime,
    mono: Instant,
    away: bool,
}

impl Heartbeat {
    /// Record a drawn frame of a window that is up. True when it came more than
    /// `STALL_CLEAR` after the one before. A clock that moved backwards is not
    /// a stall.
    pub(crate) fn beat(&mut self, now: SystemTime) -> bool {
        self.beat_at(now, Instant::now(), false)
    }

    /// `beat` with the monotonic time of the frame, and whether the window is
    /// `away` (minimized or hidden). Next to an away frame, silence is no
    /// stall by itself: only wall-clock time the monotonic clock missed is.
    pub(crate) fn beat_at(&mut self, now: SystemTime, mono: Instant, away: bool) -> bool {
        let stalled = self.last.as_ref().is_some_and(|last| {
            let wall = now.duration_since(last.wall).unwrap_or_default();
            if away || last.away {
                let seen = mono.saturating_duration_since(last.mono);
                wall.saturating_sub(seen) > STALL_CLEAR
            } else {
                wall > STALL_CLEAR
            }
        });
        self.last = Some(Frame {
            wall: now,
            mono,
            away,
        });
        stalled
    }

    /// Forget the last frame: the window was hidden, or has just been shown.
    pub(crate) fn reset(&mut self) {
        self.last = None;
    }
}
