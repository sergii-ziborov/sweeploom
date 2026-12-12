//! Temperature readings and thresholds.

use sweeploom_disks::activity::DiskPoint;

use super::super::series::Info;
use super::*;

const NOW: u32 = 1_796_904_000;

fn rings(warn: Option<i16>, crit: Option<i16>) -> Rings {
    let mut r = Rings::new(
        "a".into(),
        Info {
            warn_c: warn,
            crit_c: crit,
            ..Info::default()
        },
    );
    for (i, temp) in [40_i8, NO_TEMP, 42].into_iter().enumerate() {
        let p = DiskPoint {
            at: NOW - 600 + 300 * i as u32,
            secs: 60,
            temp_c: temp,
            ..DiskPoint::default()
        };
        r.minute.push(p);
        r.hour.push(DiskPoint {
            at: NOW - 7200 + 3600 * i as u32,
            ..p
        });
    }
    r
}

#[test]
fn only_points_with_a_reading_are_drawn() {
    let r = rings(None, None);
    let day = readings(&r, Range::Day, NOW - 86_400, NOW);
    assert_eq!(
        day.iter().map(|(_, v)| v.unwrap()).collect::<Vec<_>>(),
        [40.0, 42.0]
    );
    let week = readings(&r, Range::Week, NOW - 7 * 86_400, NOW);
    assert_eq!(week.len(), 2);
    assert!(
        readings(&r, Range::Live, NOW - 86_400, NOW).len() == 2,
        "Live reads the minute ring"
    );
    assert!(readings(&r, Range::Day, NOW + 10, NOW + 20).is_empty());
    assert_eq!(
        readings(&r, Range::Day, NOW - 100, NOW).len(),
        1,
        "only the newest is in the window"
    );
}

#[test]
fn the_lowest_thresholds_of_the_picked_disks_are_drawn() {
    let (a, b) = (rings(Some(70), Some(88)), rings(Some(65), None));
    assert_eq!(thresholds(&[&a, &b]), (Some(65), Some(88)));
    assert_eq!(thresholds(&[]), (None, None));
    assert_eq!(thresholds(&[&rings(None, None)]), (None, None));
}
