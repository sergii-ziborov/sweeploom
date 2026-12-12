//! Calendar words for the Activity tab: pure, with the zone offset passed in so tests need no clock.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Weekday names, Monday first.
pub(super) const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Seconds east of UTC in the local zone at unix time `t`.
pub(super) fn local_offset(t: u32) -> i64 {
    sweeploom_network::local_utc_offset_secs(UNIX_EPOCH + Duration::from_secs(u64::from(t)))
}

/// The local zone's offset now.
pub(super) fn offset_now() -> i64 {
    sweeploom_network::local_utc_offset_secs(SystemTime::now())
}

/// Days since 1970-01-01 to (year, month 1..=12, day 1..=31).
pub(super) fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((yoe + era * 400) + i64::from(month <= 2), month, day)
}

/// Weekday of a day number, 0 = Monday (1970-01-01 was a Thursday).
pub(super) fn weekday(days: i64) -> usize {
    (days + 3).rem_euclid(7) as usize
}

/// Local day number of unix time `t` in a zone `offset` seconds east of UTC.
pub(super) fn day_of(t: i64, offset: i64) -> i64 {
    (t + offset).div_euclid(86_400)
}

/// Local hour of the day, 0..=23.
pub(super) fn hour_of(t: i64, offset: i64) -> usize {
    ((t + offset).rem_euclid(86_400) / 3600) as usize
}

/// "14:02", or "14:02:31" with `seconds`.
pub(super) fn clock(t: i64, offset: i64, seconds: bool) -> String {
    let in_day = (t + offset).rem_euclid(86_400);
    let (h, m, s) = (in_day / 3600, in_day % 3600 / 60, in_day % 60);
    if seconds {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{h:02}:{m:02}")
    }
}

/// "Mon 8": the row label of a day.
pub(super) fn short_day(day: i64) -> String {
    format!("{} {}", DAYS[weekday(day)], civil(day).2)
}

/// "Tue 9 Dec".
pub(super) fn long_day(day: i64) -> String {
    let (_, month, date) = civil(day);
    format!(
        "{} {date} {}",
        DAYS[weekday(day)],
        MONTHS[month as usize - 1]
    )
}

/// "May 2027".
pub(super) fn month_year(t: i64, offset: i64) -> String {
    let (year, month, _) = civil(day_of(t, offset));
    format!("{} {year}", MONTHS[month as usize - 1])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fake_now_is_a_thursday_in_december() {
        let now = 1_796_904_000_i64;
        assert_eq!(civil(day_of(now, 0)), (2026, 12, 10));
        assert_eq!(DAYS[weekday(day_of(now, 0))], "Thu");
        assert_eq!(long_day(day_of(now, 0)), "Thu 10 Dec");
        assert_eq!(short_day(day_of(now, 0)), "Thu 10");
        assert_eq!(clock(now, 0, false), "12:00");
        assert_eq!(clock(now + 31, 3600, true), "13:00:31");
        assert_eq!(hour_of(now, 3600 * 5), 17);
        assert_eq!(month_year(now, 0), "Dec 2026");
    }

    #[test]
    fn the_zone_moves_the_day_across_midnight() {
        let noon = 1_796_904_000;
        let late = noon + 13 * 3600;
        assert_eq!(day_of(late, 0), day_of(noon, 0) + 1);
        assert_eq!(day_of(late, -3600 * 2), day_of(noon, 0));
        assert_eq!(weekday(0), 3, "the epoch was a Thursday");
        assert_eq!(civil(0), (1970, 1, 1));
    }
}
