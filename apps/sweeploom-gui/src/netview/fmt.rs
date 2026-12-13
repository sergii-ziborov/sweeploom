//! Compact text for ages, offsets and rates.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::format::format_bytes;

/// Age as `12 s`, `3 m`, `1 h 05 m`.
#[must_use]
pub(crate) fn age(span: Duration) -> String {
    let secs = span.as_secs();
    match secs {
        0..60 => format!("{secs} s"),
        60..3600 => format!("{} m", secs / 60),
        _ => format!("{} h {:02} m", secs / 3600, (secs % 3600) / 60),
    }
}

/// How long ago, for a narrow column: `now`, `4 s`, `2 m`, `1 h`.
#[must_use]
pub(crate) fn relative(span: Duration) -> String {
    let secs = span.as_secs();
    match secs {
        0..=1 => "now".to_owned(),
        2..60 => format!("{secs} s"),
        60..3600 => format!("{} m", secs / 60),
        _ => format!("{} h", secs / 3600),
    }
}

/// Time since `from`, never negative.
#[must_use]
pub(crate) fn since(from: SystemTime, now: SystemTime) -> Duration {
    now.duration_since(from).unwrap_or_default()
}

/// Offset from the start of watching, Wireshark style: `0:12` or `1:02:03`.
#[must_use]
pub(crate) fn offset(span: Duration) -> String {
    let secs = span.as_secs();
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, (secs % 3600) / 60, secs % 60)
    } else {
        format!("{}:{:02}", secs / 60, secs % 60)
    }
}

/// Local wall-clock time of day, `14:02:11`.
#[must_use]
pub(crate) fn clock(at: SystemTime) -> String {
    clock_with(at, sweeploom_network::local_utc_offset_secs(at))
}

/// `clock` for a known zone offset in seconds.
fn clock_with(at: SystemTime, offset_secs: i64) -> String {
    let unix = at
        .duration_since(UNIX_EPOCH)
        .map_or(0, |span| i64::try_from(span.as_secs()).unwrap_or(0));
    let day = (unix + offset_secs).rem_euclid(86_400);
    format!("{:02}:{:02}:{:02}", day / 3600, (day % 3600) / 60, day % 60)
}
/// Bytes per second, `1.3 MB/s`.
#[must_use]
pub(crate) fn rate(bytes_per_second: f64) -> String {
    format!("{}/s", format_bytes(bytes_per_second.max(0.0) as u64))
}

/// Bytes, or a dash when the OS does not count them.
#[must_use]
pub(crate) fn bytes(value: Option<u64>) -> String {
    value.map_or_else(|| "-".to_owned(), format_bytes)
}

/// Percent of a total with no decimals, `38 %`.
#[must_use]
pub(crate) fn percent(part: f64, total: f64) -> String {
    if total <= 0.0 {
        return "0 %".to_owned();
    }
    format!("{:.0} %", (part / total * 100.0).clamp(0.0, 100.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_read_naturally() {
        assert_eq!(age(Duration::from_secs(12)), "12 s");
        assert_eq!(age(Duration::from_secs(185)), "3 m");
        assert_eq!(age(Duration::from_secs(3900)), "1 h 05 m");
        assert_eq!(relative(Duration::from_secs(0)), "now");
        assert_eq!(relative(Duration::from_secs(1)), "now");
        assert_eq!(relative(Duration::from_secs(4)), "4 s");
        assert_eq!(relative(Duration::from_secs(125)), "2 m");
        assert_eq!(relative(Duration::from_secs(3900)), "1 h");
        assert_eq!(offset(Duration::from_secs(72)), "1:12");
        assert_eq!(offset(Duration::from_secs(3723)), "1:02:03");
        assert_eq!(percent(38.0, 100.0), "38 %");
        assert_eq!(percent(1.0, 0.0), "0 %");
        assert_eq!(bytes(None), "-");
        let noon = UNIX_EPOCH + Duration::from_secs(12 * 3600 + 61);
        assert_eq!(clock_with(noon, 0), "12:01:01");
        assert_eq!(clock_with(noon, -13 * 3600), "23:01:01");
        assert_eq!(clock_with(noon, 2 * 3600 + 1800), "14:31:01");
    }
}
