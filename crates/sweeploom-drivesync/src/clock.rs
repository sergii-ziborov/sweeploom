//! Time without a date crate: nanoseconds, UTC calendar stamps, ISO weeks, mtime tolerances.
//!
//! Stamps in names on the drive are UTC (the engine has no time-zone database).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::types::TargetFsKind;

const SEC: i128 = 1_000_000_000;
const DAY: i64 = 86_400;

/// Nanoseconds since the Unix epoch, saturating.
pub(crate) fn to_ns(t: SystemTime) -> i64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_nanos()).unwrap_or(i64::MAX),
        Err(e) => i64::try_from(e.duration().as_nanos()).map_or(i64::MIN, |n| -n),
    }
}

/// The time `ns` nanoseconds after the Unix epoch.
pub(crate) fn from_ns(ns: i64) -> SystemTime {
    let d = Duration::from_nanos(ns.unsigned_abs());
    if ns >= 0 {
        UNIX_EPOCH + d
    } else {
        UNIX_EPOCH - d
    }
}

/// Whole seconds since the Unix epoch.
pub(crate) fn to_secs(t: SystemTime) -> i64 {
    to_ns(t).div_euclid(1_000_000_000)
}

/// True when two modification times count as the same on `fs` (B.4.1): 2 s on FAT32, 10 ms on
/// exFAT, exact elsewhere, and on FAT32 and exFAT also a ±3600 s shift (DST or time zone)
/// within the same tolerance: a FAT time is rounded, so the shift is rarely exact.
pub(crate) fn same_mtime(a: SystemTime, b: SystemTime, fs: TargetFsKind) -> bool {
    let d = (i128::from(to_ns(a)) - i128::from(to_ns(b))).abs();
    let fat = matches!(fs, TargetFsKind::Fat32 | TargetFsKind::ExFat);
    let tol = match fs {
        TargetFsKind::Fat32 => 2 * SEC,
        TargetFsKind::ExFat => SEC / 100,
        _ => 0,
    };
    d <= tol || (fat && (d - 3600 * SEC).abs() <= tol)
}

/// Year, month, day of a day number counted from 1970-01-01.
pub(crate) fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (
        y,
        u32::try_from(m).unwrap_or(1),
        u32::try_from(d).unwrap_or(1),
    )
}

/// Day number (from 1970-01-01) of a calendar date.
pub(crate) fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let (m, d) = (i64::from(m), i64::from(d));
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// A UTC calendar stamp of one second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    pub y: i64,
    pub mo: u32,
    pub d: u32,
    pub h: u32,
    pub mi: u32,
    pub s: u32,
}

impl Stamp {
    pub(crate) fn of(t: SystemTime) -> Self {
        Self::from_secs(to_secs(t))
    }

    pub(crate) fn from_secs(secs: i64) -> Self {
        let (y, mo, d) = civil(secs.div_euclid(DAY));
        let rem = u32::try_from(secs.rem_euclid(DAY)).unwrap_or(0);
        Self {
            y,
            mo,
            d,
            h: rem / 3600,
            mi: rem / 60 % 60,
            s: rem % 60,
        }
    }

    pub(crate) fn secs(&self) -> i64 {
        days_from_civil(self.y, self.mo, self.d) * DAY
            + i64::from(self.h * 3600 + self.mi * 60 + self.s)
    }

    /// `2026-12-10_140212`: archive folders.
    pub(crate) fn archive(&self) -> String {
        let Self { y, mo, d, h, mi, s } = *self;
        format!("{y:04}-{mo:02}-{d:02}_{h:02}{mi:02}{s:02}")
    }

    /// `20261210-140212`: vault copies.
    pub(crate) fn compact(&self) -> String {
        let Self { y, mo, d, h, mi, s } = *self;
        format!("{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}")
    }

    /// `2026-12-10 1402`: "(drive copy …)" names.
    pub(crate) fn minute(&self) -> String {
        let Self {
            y, mo, d, h, mi, ..
        } = *self;
        format!("{y:04}-{mo:02}-{d:02} {h:02}{mi:02}")
    }

    /// Parse [`Stamp::archive`] output.
    pub(crate) fn parse_archive(text: &str) -> Option<Self> {
        let b = text.as_bytes();
        let ok = b.len() == 17 && b[4] == b'-' && b[7] == b'-' && b[10] == b'_';
        ok.then(|| Self::parts(&text[0..4], &text[5..7], &text[8..10], &text[11..17]))?
    }

    /// Parse [`Stamp::compact`] output.
    pub(crate) fn parse_compact(text: &str) -> Option<Self> {
        let ok = text.len() == 15 && text.as_bytes()[8] == b'-';
        ok.then(|| Self::parts(&text[0..4], &text[4..6], &text[6..8], &text[9..15]))?
    }

    fn parts(y: &str, mo: &str, d: &str, hms: &str) -> Option<Self> {
        let all = [y, mo, d, hms];
        if !all.iter().all(|p| p.bytes().all(|c| c.is_ascii_digit())) {
            return None;
        }
        let n = |s: &str| s.parse::<u32>().ok();
        let st = Self {
            y: i64::from(n(y)?),
            mo: n(mo)?,
            d: n(d)?,
            h: n(&hms[0..2])?,
            mi: n(&hms[2..4])?,
            s: n(&hms[4..6])?,
        };
        let valid = (1..=12).contains(&st.mo)
            && (1..=31).contains(&st.d)
            && st.h < 24
            && st.mi < 60
            && st.s < 60;
        valid.then_some(st)
    }
}

/// The Monday (day number) of the ISO week holding `secs`: two times share an ISO week exactly
/// when they share this value.
pub(crate) fn iso_week(secs: i64) -> i64 {
    let days = secs.div_euclid(DAY);
    days - (days + 3).rem_euclid(7)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_round_trips() {
        for days in [-1, 0, 59, 365, 11_016, 20_797, 20_800, 2_932_896] {
            let (y, m, d) = civil(days);
            assert_eq!(days_from_civil(y, m, d), days, "{y}-{m}-{d}");
        }
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20_797), (2026, 12, 10));
    }

    #[test]
    fn stamps_format_and_parse() {
        let st = Stamp::from_secs(days_from_civil(2026, 12, 10) * DAY + 14 * 3600 + 2 * 60 + 12);
        assert_eq!(st.archive(), "2026-12-10_140212");
        assert_eq!(st.compact(), "20261210-140212");
        assert_eq!(st.minute(), "2026-12-10 1402");
        assert_eq!(Stamp::parse_archive(&st.archive()), Some(st));
        assert_eq!(Stamp::parse_compact(&st.compact()), Some(st));
        assert_eq!(
            Stamp::parse_compact(&st.compact()).unwrap().secs(),
            st.secs()
        );
        assert!(Stamp::parse_archive("2026-13-10_140212").is_none());
        assert!(Stamp::parse_compact("2026121-0140212").is_none());
    }

    #[test]
    fn iso_weeks_start_on_monday() {
        let mon = days_from_civil(2026, 12, 7) * DAY;
        let sun = days_from_civil(2026, 12, 13) * DAY + 80_000;
        let next = days_from_civil(2026, 12, 14) * DAY;
        assert_eq!(iso_week(mon), iso_week(sun));
        assert_ne!(iso_week(sun), iso_week(next));
    }

    #[test]
    fn tolerances_per_file_system() {
        let t = from_ns(1_765_000_000_000_000_000);
        let plus = |s: u64| t + Duration::from_secs(s);
        assert!(same_mtime(t, plus(2), TargetFsKind::Fat32));
        assert!(!same_mtime(t, plus(3), TargetFsKind::Fat32));
        assert!(same_mtime(plus(3600), t, TargetFsKind::Fat32));
        assert!(
            same_mtime(plus(3599), t, TargetFsKind::Fat32),
            "DST within 2 s"
        );
        assert!(!same_mtime(plus(3597), t, TargetFsKind::Fat32));
        let source = t + Duration::from_millis(1300);
        assert!(same_mtime(source, plus(3602), TargetFsKind::Fat32));
        assert!(!same_mtime(plus(3599), t, TargetFsKind::Ntfs));
        assert!(same_mtime(
            t,
            t + Duration::from_millis(10),
            TargetFsKind::ExFat
        ));
        assert!(!same_mtime(
            t,
            t + Duration::from_millis(11),
            TargetFsKind::ExFat
        ));
        assert!(!same_mtime(t, plus(3600), TargetFsKind::Ntfs));
        assert!(!same_mtime(
            t,
            t + Duration::from_nanos(100),
            TargetFsKind::Ntfs
        ));
        assert_eq!(from_ns(to_ns(t)), t);
        assert_eq!(from_ns(-5), UNIX_EPOCH - Duration::from_nanos(5));
    }
}
