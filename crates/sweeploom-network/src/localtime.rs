//! Offset of the local time zone from UTC, for clock times in the UI.

use std::time::{SystemTime, UNIX_EPOCH};

/// Seconds to add to a Unix time to get local wall-clock time at `at`.
/// Zero when the zone cannot be read.
#[must_use]
pub fn local_utc_offset_secs(at: SystemTime) -> i64 {
    let unix = at
        .duration_since(UNIX_EPOCH)
        .map_or(0, |span| i64::try_from(span.as_secs()).unwrap_or(0));
    offset(unix)
}

#[cfg(unix)]
fn offset(unix: i64) -> i64 {
    let Ok(time) = libc::time_t::try_from(unix) else {
        return 0;
    };
    // SAFETY: `tm` is a writable zeroed struct and `time` outlives the call;
    // `localtime_r` is thread-safe and fills only `tm`.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&raw const time, &raw mut tm).is_null() {
            return 0;
        }
        i64::from(tm.tm_gmtoff)
    }
}

#[cfg(windows)]
fn offset(_unix: i64) -> i64 {
    use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    const DAYLIGHT: u32 = 2;
    // SAFETY: an all-zero TIME_ZONE_INFORMATION is valid and the call fills it.
    let (id, info) = unsafe {
        let mut info: TIME_ZONE_INFORMATION = std::mem::zeroed();
        (GetTimeZoneInformation(&raw mut info), info)
    };
    let bias = info.Bias
        + if id == DAYLIGHT {
            info.DaylightBias
        } else {
            info.StandardBias
        };
    -i64::from(bias) * 60
}

#[cfg(not(any(unix, windows)))]
fn offset(_unix: i64) -> i64 {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_offset_is_a_real_zone_offset() {
        let seconds = local_utc_offset_secs(SystemTime::now());
        assert!(seconds.abs() <= 15 * 3600, "{seconds}");
        assert_eq!(seconds % 900, 0, "zones are whole quarter hours");
    }
}
