use super::*;
use crate::watch::fixtures::at;

fn stamps(starts: &[u64]) -> Vec<Stamp> {
    starts
        .iter()
        .enumerate()
        .map(|(no, secs)| Stamp {
            no: u32::try_from(no).unwrap_or(u32::MAX),
            start: at(*secs),
            closed_after: Some(5.0),
            gap: 5.0,
        })
        .collect()
}

#[test]
fn a_steady_rhythm_has_a_period() {
    let found = period(&stamps(&[0, 61, 119, 181, 240, 302, 359, 420]), 5.0).expect("period");
    assert!((found - 60.0).abs() < 2.0, "{found}");
}

#[test]
fn missed_beats_fold_into_multiples() {
    let found = period(&stamps(&[0, 60, 180, 240, 360, 420, 480, 600]), 5.0).expect("period");
    assert!((found - 60.0).abs() < 2.0, "{found}");
}

#[test]
fn random_gaps_and_short_periods_have_none() {
    assert_eq!(
        period(&stamps(&[0, 13, 90, 101, 260, 275, 420, 431]), 5.0),
        None
    );
    // 8 s apart at a 5-s cadence is below twice the sample gap.
    assert_eq!(period(&stamps(&[0, 8, 16, 24, 32, 40, 48, 56]), 5.0), None);
    assert_eq!(period(&stamps(&[0]), 5.0), None);
}
