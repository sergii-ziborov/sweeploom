//! The All-disks rules, the ranges, gaps and the KPIs.

use sweeploom_disks::activity::fake::fake_history;

use super::*;

const NOW: u32 = 1_796_904_000;

fn point(
    at: u32,
    secs: u16,
    read: u64,
    write: u64,
    busy: u16,
    resp: u32,
    requests: u32,
) -> DiskPoint {
    DiskPoint {
        at,
        secs,
        read,
        write,
        busy_permille: busy,
        busy_max_permille: busy,
        resp_us: resp,
        requests,
        queue_x100: busy / 2,
        temp_c: NO_TEMP,
        ..DiskPoint::default()
    }
}

fn rings(key: &str, points: &[DiskPoint]) -> Rings {
    let mut r = Rings::new(key.to_owned(), Info::default());
    points.iter().for_each(|p| r.fast.push(*p));
    r
}

fn fake() -> Vec<Rings> {
    fake_history()
        .into_iter()
        .map(|(key, t)| Rings::from_tiered(key, Info::default(), &t))
        .collect()
}

#[test]
fn all_disks_add_reads_and_writes_take_the_busiest_and_weigh_the_response() {
    let a = rings("a", &[point(NOW, 1, 1_000, 100, 200, 1_000, 10)]);
    let b = rings("b", &[point(NOW, 1, 3_000, 200, 800, 3_000, 30)]);
    let rows = rows(&[&a, &b], Range::Live, NOW - 60, NOW);
    assert_eq!(rows.len(), 1);
    let r = rows[0];
    assert_eq!((r.read_bps, r.write_bps), (4_000.0, 300.0));
    assert_eq!(r.busy, Some(80.0), "the busiest disk");
    assert_eq!(r.queue, Some(4.0), "the longest queue");
    assert!(
        (r.resp_ms.unwrap() - 2.5).abs() < 1e-4,
        "(1 ms x 10 + 3 ms x 30) / 40"
    );
}

#[test]
fn rates_are_bytes_per_covered_second() {
    let a = rings("a", &[point(NOW, 30, 3_000, 0, 0, 0, 0)]);
    assert_eq!(rows(&[&a], Range::Live, 0, NOW)[0].read_bps, 100.0);
    assert_eq!(
        rows(&[&a], Range::Live, 0, NOW)[0].resp_ms,
        None,
        "no requests, no response"
    );
}

#[test]
fn a_gap_record_is_not_covered_and_a_missing_load_is_not_zero() {
    let mut gap = point(NOW - 1, 0, 0, 0, 0, 0, 0);
    gap.flags = 0;
    let mut mac = point(NOW, 1, 10, 0, 0, 0, 0);
    mac.flags = FLAG_NO_LOAD;
    let a = rings("a", &[gap, mac]);
    let rows = rows(&[&a], Range::Live, 0, NOW);
    assert!(!rows[0].covered() && rows[1].covered());
    assert_eq!((rows[1].busy, rows[1].queue), (None, None));
    let read = line(&rows, |r| Some(r.read_bps as f32));
    assert_eq!(read[0].1, None, "a gap breaks the line");
    assert_eq!(read[1].1, Some(10.0));
}

#[test]
fn each_range_reads_its_own_ring() {
    let all = fake();
    let picked: Vec<&Rings> = all.iter().collect();
    let live = rows(&picked, Range::Live, NOW - 60, NOW);
    let day = rows(&picked, Range::Day, NOW - 86_400, NOW);
    let week = rows(&picked, Range::Week, NOW - 7 * 86_400, NOW);
    assert!((59..=61).contains(&live.len()), "{}", live.len());
    assert!(day.len() > 1_400, "{}", day.len());
    assert!(week.len() >= 167, "{}", week.len());
    assert!(week.windows(2).all(|w| w[0].at < w[1].at));
    assert_eq!(
        (
            Range::Live.step_s(),
            Range::Day.step_s(),
            Range::Week.step_s()
        ),
        (1.0, 60.0, 3600.0)
    );
}

#[test]
fn a_member_of_a_pool_stays_out_of_all_disks_unless_every_disk_is_one() {
    let mut all = fake();
    assert_eq!(pick(&all, None).len(), 2);
    all[0].info.member = true;
    assert_eq!(pick(&all, None).len(), 1);
    assert_eq!(
        pick(&all, Some(&all[0].key.clone())).len(),
        1,
        "alone, a member shows"
    );
    all[1].info.member = true;
    assert_eq!(pick(&all, None).len(), 2, "all members: show them all");
    assert!(pick(&all, Some("nothing")).is_empty());
}

#[test]
fn the_live_kpi_is_the_newest_value_and_the_others_a_weighted_mean_with_a_peak() {
    let a = rings(
        "a",
        &[
            point(NOW - 2, 1, 100, 0, 0, 0, 0),
            point(NOW - 1, 3, 900, 0, 0, 0, 0),
            point(NOW, 1, 400, 0, 0, 0, 0),
        ],
    );
    let rows = rows(&[&a], Range::Live, 0, NOW);
    let live = kpis(&rows, Range::Live);
    assert_eq!(live.read.value, Some(400.0));
    assert_eq!(live.read.peak, Some(400.0));
    let day = kpis(&rows, Range::Day);
    // (100 x 1 + 300 x 3 + 400 x 1) / 5 s
    assert!((day.read.value.unwrap() - 280.0).abs() < 1e-9);
    assert_eq!(day.read.peak, Some(400.0));
    assert_eq!(day.read.spark.len(), 3);
    assert_eq!(day.busy.value, Some(0.0));
    assert_eq!(kpis(&[], Range::Day).read.value, None);
}

#[test]
fn a_spark_is_at_most_forty_values() {
    let points: Vec<DiskPoint> = (0..120)
        .map(|i| point(NOW - 120 + i, 1, u64::from(i), 0, 0, 0, 0))
        .collect();
    let r = rings("a", &points);
    let rows = rows(&[&r], Range::Live, 0, NOW);
    let k = kpis(&rows, Range::Live);
    assert!(k.read.spark.len() <= 40 && k.read.spark.len() >= 30);
    assert!(
        k.read.spark.windows(2).all(|w| w[1] >= w[0]),
        "still rising"
    );
}

#[test]
fn the_hottest_disk_needs_a_reading_from_the_last_ten_minutes() {
    let mut a = rings("a", &[]);
    let mut hot = point(NOW - 300, 1, 0, 0, 0, 0, 0);
    hot.temp_c = 61;
    a.fast.push(hot);
    let mut b = rings("b", &[]);
    let mut warm = point(NOW - 60, 1, 0, 0, 0, 0, 0);
    warm.temp_c = 44;
    b.fast.push(warm);
    let picked = [&a, &b];
    assert_eq!(
        hottest(&picked, NOW).map(|(t, r)| (t, r.key.as_str())),
        Some((61, "a"))
    );
    assert_eq!(
        hottest(&picked, NOW + 400).map(|(t, _)| t),
        Some(44),
        "a is 700 s old"
    );
    assert_eq!(hottest(&picked, NOW + 1_000).map(|(t, _)| t), None);
    assert_eq!(a.temp(), Some((61, NOW - 300)));
    assert_eq!(rings("c", &[point(NOW, 1, 0, 0, 0, 0, 0)]).temp(), None);
}

#[test]
fn newest_is_the_latest_point_of_the_fast_or_minute_ring() {
    let all = fake();
    assert_eq!(all[0].newest(), Some(NOW - 1));
    assert_eq!(rings("x", &[]).newest(), None);
}
