//! Memory pressure rules. Pure and tested (M0).
//!
//! Windows: High when available memory is under 10 % or commit is at 90 % of its limit; Elevated
//! when available is under 20 % or hard faults stay above 500 per second for 10 seconds. macOS: the
//! kernel level 1, 2 and 4 map to Normal, Elevated and High. Linux: PSI "some" avg10 of 10 or more
//! is High, 1 or more is Elevated; without PSI the available-memory ratio decides.

use crate::Pressure;

/// Hard faults per second above which memory counts as thrashing.
pub const FAULTS_ELEVATED_PS: f32 = 500.0;
/// Seconds the faults must stay above the limit.
pub const FAULTS_FOR_S: u32 = 10;

fn percent(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        100.0
    } else {
        part as f64 * 100.0 / whole as f64
    }
}

fn by_ratio(total: u64, available: u64) -> (Pressure, String) {
    let free = percent(available, total);
    if free < 10.0 {
        (
            Pressure::High,
            format!("Only {free:.0} % of memory is available (High under 10 %)."),
        )
    } else if free < 20.0 {
        (
            Pressure::Elevated,
            format!("Only {free:.0} % of memory is available (Elevated under 20 %)."),
        )
    } else {
        (
            Pressure::Normal,
            format!("{free:.0} % of memory is available."),
        )
    }
}

/// Windows rule. `hard_fault_secs` counts the seconds in a row with hard faults above
/// [`FAULTS_ELEVATED_PS`].
#[must_use]
pub fn windows(
    total: u64,
    available: u64,
    commit: Option<(u64, u64)>,
    hard_fault_secs: u32,
) -> (Pressure, String) {
    if let Some((used, limit)) = commit
        && limit > 0
        && percent(used, limit) >= 90.0
    {
        let share = percent(used, limit);
        return (
            Pressure::High,
            format!("Commit is at {share:.0} % of its limit (High from 90 %)."),
        );
    }
    let (level, why) = by_ratio(total, available);
    if level == Pressure::Normal && hard_fault_secs >= FAULTS_FOR_S {
        return (
            Pressure::Elevated,
            format!(
                "Hard faults stayed above {FAULTS_ELEVATED_PS:.0} per second for {FAULTS_FOR_S} seconds."
            ),
        );
    }
    (level, why)
}

/// macOS rule from `kern.memorystatus_vm_pressure_level`.
#[must_use]
pub fn macos(level: Option<u32>) -> (Pressure, String) {
    match level {
        Some(1) => (
            Pressure::Normal,
            "The kernel reports normal memory pressure.".to_owned(),
        ),
        Some(2) => (
            Pressure::Elevated,
            "The kernel reports warning memory pressure.".to_owned(),
        ),
        Some(4) => (
            Pressure::High,
            "The kernel reports critical memory pressure.".to_owned(),
        ),
        _ => (
            Pressure::Unknown,
            "The kernel did not report a pressure level.".to_owned(),
        ),
    }
}

/// Linux rule: PSI "some" avg10 when `/proc/pressure/memory` exists, else the ratio.
#[must_use]
pub fn linux(total: u64, available: u64, psi_some_avg10: Option<f32>) -> (Pressure, String) {
    match psi_some_avg10 {
        Some(avg) if avg >= 10.0 => (
            Pressure::High,
            format!("Tasks stalled {avg:.1} % of the last 10 s on memory (High from 10 %)."),
        ),
        Some(avg) if avg >= 1.0 => (
            Pressure::Elevated,
            format!("Tasks stalled {avg:.1} % of the last 10 s on memory (Elevated from 1 %)."),
        ),
        Some(avg) => (
            Pressure::Normal,
            format!("Tasks stalled {avg:.1} % of the last 10 s on memory."),
        ),
        None => by_ratio(total, available),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1 << 30;

    #[test]
    fn windows_ratio_commit_and_faults_rules() {
        assert_eq!(
            windows(32 * GIB, 16 * GIB, Some((10, 100)), 0).0,
            Pressure::Normal
        );
        assert_eq!(
            windows(32 * GIB, 3 * GIB, None, 0).0,
            Pressure::High,
            "9 % available"
        );
        assert_eq!(
            windows(32 * GIB, 6 * GIB, None, 0).0,
            Pressure::Elevated,
            "19 % available"
        );
        assert_eq!(
            windows(32 * GIB, 16 * GIB, Some((91, 100)), 0).0,
            Pressure::High
        );
        let (level, why) = windows(32 * GIB, 16 * GIB, Some((89, 100)), 10);
        assert_eq!(level, Pressure::Elevated);
        assert!(why.contains("Hard faults"));
        assert_eq!(
            windows(32 * GIB, 16 * GIB, None, 9).0,
            Pressure::Normal,
            "9 s is not enough"
        );
        assert_eq!(
            windows(32 * GIB, 3 * GIB, None, 99).0,
            Pressure::High,
            "High wins over faults"
        );
        assert_eq!(
            windows(0, 0, None, 0).0,
            Pressure::Normal,
            "no total, no alarm"
        );
    }

    #[test]
    fn the_why_names_the_rule_that_fired() {
        assert!(windows(100, 5, None, 0).1.contains("under 10 %"));
        assert!(windows(100, 15, None, 0).1.contains("under 20 %"));
        assert!(windows(100, 50, Some((95, 100)), 0).1.contains("Commit"));
    }

    #[test]
    fn macos_levels_map_one_two_four() {
        assert_eq!(macos(Some(1)).0, Pressure::Normal);
        assert_eq!(macos(Some(2)).0, Pressure::Elevated);
        assert_eq!(macos(Some(4)).0, Pressure::High);
        assert_eq!(macos(Some(3)).0, Pressure::Unknown);
        assert_eq!(macos(None).0, Pressure::Unknown);
    }

    #[test]
    fn linux_uses_psi_when_present_and_the_ratio_without_it() {
        assert_eq!(linux(100, 90, Some(12.0)).0, Pressure::High);
        assert_eq!(linux(100, 90, Some(1.0)).0, Pressure::Elevated);
        assert_eq!(
            linux(100, 5, Some(0.2)).0,
            Pressure::Normal,
            "PSI says calm even with low free"
        );
        assert_eq!(linux(100, 5, None).0, Pressure::High);
        assert_eq!(linux(100, 15, None).0, Pressure::Elevated);
        assert_eq!(linux(100, 60, None).0, Pressure::Normal);
    }
}
