use sweeploom_history::ringfile::Record;
use sweeploom_history::tiered::{Fold, Tiered};

use super::*;
use crate::vitals::fake::{seeded_history, wave};

#[test]
fn a_host_point_round_trips_through_its_48_bytes() {
    let point = HostPoint {
        at: 1_796_904_000,
        secs: 60,
        flags: HAS_GPU,
        cpu_avg_x100: 1234,
        cpu_max_x100: 9876,
        mem_used_mb: 20_000,
        mem_total_mb: 32_768,
        commit_mb: 26_000,
        swap_mb: 900,
        rx: 123_456_789_012,
        tx: 9_876_543,
        gpu_avg_x100: 1500,
        gpu_max_x100: 4000,
    };
    let mut bytes = [0_u8; HostPoint::SIZE];
    point.write(&mut bytes);
    assert_eq!(HostPoint::read(&bytes), point);
    assert_eq!(
        HostPoint::read(&bytes[..10]).at,
        point.at,
        "short input never panics"
    );
}

#[test]
fn folding_weights_averages_by_seconds_keeps_maxima_and_adds_bytes() {
    let mut a = HostPoint {
        secs: 30,
        cpu_avg_x100: 1000,
        cpu_max_x100: 2000,
        rx: 300,
        mem_used_mb: 100,
        ..HostPoint::default()
    };
    let b = HostPoint {
        secs: 10,
        cpu_avg_x100: 5000,
        cpu_max_x100: 9000,
        rx: 100,
        mem_used_mb: 500,
        ..HostPoint::default()
    };
    a.fold(&b);
    assert_eq!(
        (a.secs, a.cpu_avg_x100, a.cpu_max_x100, a.rx, a.mem_used_mb),
        (40, 2000, 9000, 400, 200)
    );
    let half = b.part(0, 5);
    assert_eq!((half.rx, half.cpu_max_x100, half.secs), (50, 9000, 5));
}

#[test]
fn a_seeded_week_gives_day_and_week_lines_with_the_sleep_as_a_gap() {
    let now = 1_796_904_000;
    let tiered: Tiered<HostPoint> = seeded_history(now);
    let rings = Rings {
        fast: tiered.fast.clone(),
        minute: tiered.minute.clone(),
        hour: tiered.hour.clone(),
    };
    let week = rings.series(Range::Week, now, cpu);
    assert!(
        week.len() >= 150,
        "one point per hour for a week: {}",
        week.len()
    );
    // A gap is a missing value or a jump longer than two steps: both break the chart's line.
    let jump = week
        .windows(2)
        .any(|w| w[1].0 - w[0].0 > 2.0 * Range::Week.step_s());
    assert!(
        jump || week.iter().any(|(_, v)| v.is_none()),
        "the night the machine slept is a gap"
    );
    let day = rings.series(Range::Day, now, cpu);
    assert!(day.len() > 1300 && day.iter().all(|(t, _)| *t >= f64::from(now - 86_400)));
    let recent = rings.series(Range::Recent, now, down);
    assert!(recent.len() >= 590 && recent.iter().all(|(_, v)| v.is_some()));
    let (avg, peak) = rings
        .recent_stats(now, 600, cpu)
        .expect("ten minutes of live points");
    assert!(avg > 0.0 && peak >= avg);
    assert!(rings.bytes_since(now - 86_400).0 > 0);
    assert!(wave(now, 60).gpu_avg_x100 > 0);
}
