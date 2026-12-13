//! The pure part of the bar: bins, markers, spans, the scrubber pin and the cache key.

use std::sync::Arc;

use sweeploom_rewind::{Event, EventKind, Level, SparkPoint, Subject};

use super::binning::{Marker, bins, churn_alpha, pin};
use super::cache::data;
use crate::rewind::seam_tests::fake_app;

const T0: u64 = 1_000_000;
/// 100 s over 100 columns: one column per second.
const SPAN: (u64, u64) = (T0, T0 + 100_000);

fn event(second: u64, kind: EventKind, count: u16) -> Event {
    Event {
        at_ms: T0 + second * 1000,
        kind,
        subject: Subject::None,
        label: Arc::from("event"),
        count,
    }
}

fn point(second: u64, cpu: u8, net: f32) -> SparkPoint {
    SparkPoint {
        at_ms: T0 + second * 1000,
        net_bps: net,
        cpu,
        mem: 40,
        flags: 0,
    }
}

fn chunk<T: Clone>(items: &[T]) -> Vec<Arc<[T]>> {
    vec![Arc::from(items.to_vec())]
}

#[test]
fn one_column_per_second_takes_the_maximum_of_its_frames() {
    let spark = chunk(&[point(3, 20, 10.0), point(3, 70, 5.0), point(4, 10, 99.0)]);
    let out = bins(&spark, &[], SPAN, 100);
    assert_eq!(out.cols.len(), 100);
    assert_eq!((out.cols[3].cpu, out.cols[3].net), (70, 10.0));
    assert!(out.cols[3].data && out.cols[4].data && !out.cols[5].data);
    assert_eq!(out.net_max, 99.0);
    assert_eq!(out.points.len(), 3);
}

#[test]
fn frames_outside_the_window_are_left_out() {
    let spark = chunk(&[point(0, 1, 0.0), point(100, 2, 0.0)]);
    let late = vec![Arc::from(vec![SparkPoint {
        at_ms: T0 + 101_000,
        ..point(0, 3, 0.0)
    }])];
    let out = bins(&[spark, late].concat(), &[], SPAN, 100);
    assert_eq!(out.points.len(), 2, "the frame after the window is dropped");
    assert!(
        out.cols[99].data,
        "the newest frame lands in the last column"
    );
}

#[test]
fn the_highest_priority_marker_wins_a_column() {
    let kinds = [
        EventKind::SessionEnd,
        EventKind::Alert(Level::Low),
        EventKind::SessionStart,
        EventKind::ListenOpen,
        EventKind::Cleared,
        EventKind::Alert(Level::Medium),
        EventKind::Alert(Level::High),
    ];
    let wanted = [
        Marker::Ended,
        Marker::AlertLow,
        Marker::SessionStart,
        Marker::ListenOpen,
        Marker::Cleared,
        Marker::AlertMedium,
        Marker::AlertHigh,
    ];
    for (index, marker) in wanted.iter().enumerate() {
        // The marker alone, then with every weaker one in the same column.
        let weaker: Vec<Event> = kinds[..=index]
            .iter()
            .rev()
            .map(|kind| event(10, *kind, 1))
            .collect();
        let out = bins(&[], &chunk(&weaker), SPAN, 100);
        assert_eq!(out.cols[10].top, Some(*marker), "{marker:?}");
        assert_eq!(out.cols[10].events.len(), weaker.len());
    }
    let stronger = chunk(&[
        event(10, EventKind::ListenOpen, 1),
        event(10, EventKind::Alert(Level::Medium), 1),
    ]);
    assert_eq!(
        bins(&[], &stronger, SPAN, 100).cols[10].top,
        Some(Marker::AlertMedium)
    );
    assert!(Marker::AlertHigh > Marker::AlertMedium && Marker::AlertMedium > Marker::ListenOpen);
    assert!(Marker::ListenOpen > Marker::SessionStart && Marker::SessionStart > Marker::AlertLow);
    assert!(Marker::AlertLow > Marker::Ended);
}

#[test]
fn gaps_churn_and_tray_events_are_not_markers() {
    let events = chunk(&[
        event(5, EventKind::Gap, 3),
        event(7, EventKind::Churn, 2),
        event(7, EventKind::Churn, 3),
        event(20, EventKind::Tray, 1),
        event(30, EventKind::Tray, 0),
    ]);
    let out = bins(&[], &events, SPAN, 100);
    assert!(out.events.is_empty() && out.cols.iter().all(|bin| bin.top.is_none()));
    assert_eq!(out.cols[7].churn, 5, "churn adds up inside a column");
    assert_eq!(
        out.gaps,
        vec![(T0 + 2000, T0 + 5000)],
        "count is the length in seconds"
    );
    assert_eq!(out.hidden, vec![(T0 + 20_000, T0 + 30_000)]);
    assert!(out.gap_at(T0 + 3000) && !out.gap_at(T0 + 6000));
    assert!(out.hidden_at(T0 + 25_000) && !out.hidden_at(T0 + 35_000));
}

#[test]
fn churn_opacity_reaches_one_at_four() {
    assert_eq!(churn_alpha(0), 0.0);
    assert_eq!(churn_alpha(2), 0.5);
    assert_eq!(churn_alpha(4), 1.0);
    assert_eq!(churn_alpha(40), 1.0);
}

#[test]
fn spans_are_clipped_to_the_window_and_a_lost_start_begins_at_its_left_edge() {
    let events = chunk(&[
        event(2, EventKind::Gap, 60),
        event(40, EventKind::Tray, 0),
        event(90, EventKind::Tray, 1),
    ]);
    let out = bins(&[], &events, SPAN, 100);
    assert_eq!(
        out.gaps,
        vec![(T0, T0 + 2000)],
        "the part before the window is cut"
    );
    assert_eq!(
        out.hidden[0],
        (T0, T0 + 40_000),
        "back at 40 s, hidden before the ring remembers"
    );
    // Hidden at 90 s and never back: it ends at the first frame seen while visible.
    let spark = chunk(&[
        SparkPoint {
            flags: 2,
            ..point(92, 1, 0.0)
        },
        point(95, 1, 0.0),
    ]);
    let open = bins(&spark, &events, SPAN, 100);
    assert_eq!(open.hidden[1], (T0 + 90_000, T0 + 95_000));
}

#[test]
fn the_cap_cut_is_a_fraction_of_the_window() {
    let out = bins(&[], &[], SPAN, 100);
    assert_eq!(out.cut_frac(Some(T0 + 25_000)), Some(0.25));
    assert_eq!(
        out.cut_frac(Some(T0)),
        None,
        "nothing is cut at the left edge"
    );
    assert_eq!(out.cut_frac(None), None);
}

#[test]
fn a_frame_speaks_for_the_pointer_unless_it_is_in_a_gap_or_too_old() {
    let spark = chunk(&[point(10, 5, 0.0), point(15, 6, 0.0), point(80, 7, 0.0)]);
    let events = chunk(&[event(60, EventKind::Gap, 40)]);
    let out = bins(&spark, &events, SPAN, 100);
    assert_eq!(out.point_at(T0 + 12_000).map(|p| p.cpu), Some(5));
    assert!(
        out.point_at(T0 + 70_000).is_none(),
        "a frame from 55 s ago no longer speaks"
    );
    assert_eq!(out.point_at(T0 + 15_000).map(|p| p.cpu), Some(6));
    assert!(
        out.point_at(T0 + 40_000).is_none(),
        "the gap hides a stale frame"
    );
    assert!(
        out.point_at(T0 + 5_000).is_none(),
        "nothing before the first frame"
    );
    assert_eq!(out.point_at(T0 + 85_000).map(|p| p.cpu), Some(7));
}

#[test]
fn events_near_a_column_and_the_nearest_marker() {
    let events = chunk(&[
        event(10, EventKind::ListenOpen, 1),
        event(12, EventKind::SessionStart, 1),
        event(50, EventKind::Alert(Level::High), 1),
    ]);
    let out = bins(&[], &events, SPAN, 100);
    assert_eq!(out.events_near(11, 3).len(), 2);
    assert_eq!(out.events_near(11, 0).len(), 0);
    assert_eq!(out.events_near(50, 3).len(), 1);
    assert_eq!(out.marker_near(11, 3).map(|e| e.at_ms), Some(T0 + 12_000));
    assert!(out.marker_near(30, 3).is_none());
    assert_eq!(out.ms_at(0.5), T0 + 50_000);
    assert!((out.frac(T0 + 25_000) - 0.25).abs() < 1e-6);
}

#[test]
fn the_scrubber_pins_left_with_a_hollow_handle_when_out_of_window() {
    let normal = pin(T0 + 25_000, SPAN, false);
    assert!((normal.frac - 0.25).abs() < 1e-6 && !normal.hollow);
    let before = pin(T0 - 5_000, SPAN, false);
    assert_eq!((before.frac, before.hollow), (0.0, true));
    let older = pin(T0 + 25_000, SPAN, true);
    assert!(older.hollow, "the shown moment is older than anything kept");
    assert_eq!(pin(T0 + 500_000, SPAN, false).frac, 1.0);
}

#[test]
fn the_cache_key_changes_only_with_generation_width_or_window() {
    let (mut app, _) = fake_app();
    let ctx = eframe::egui::Context::default();
    let first = data(&ctx, &app, 500).expect("data");
    let again = data(&ctx, &app, 500).expect("data");
    assert!(
        Arc::ptr_eq(&first, &again),
        "nothing changed: the same bins"
    );
    let wider = data(&ctx, &app, 640).expect("data");
    assert!(!Arc::ptr_eq(&first, &wider), "another width");
    assert_eq!(wider.bins.cols.len(), 640);
    let back = data(&ctx, &app, 640).expect("data");
    assert!(Arc::ptr_eq(&wider, &back));
    crate::rewind::clear(&mut app, sweeploom_rewind::ClearReason::User);
    crate::rewind::seam_tests::frame_of(&mut app);
    let cleared = data(&ctx, &app, 640).expect("data");
    assert!(!Arc::ptr_eq(&wider, &cleared), "a new generation");
    app.prefs.rewind.window = crate::prefs_rewind::RewindWindow::Min5;
    let shorter = data(&ctx, &app, 640).expect("data");
    assert!(!Arc::ptr_eq(&cleared, &shorter), "another window");
    assert_eq!(shorter.bins.t1 - shorter.bins.t0, 300_000);
}

#[test]
fn recent_timestamps_keep_millisecond_precision_on_the_axis() {
    let start = 1_797_172_323_981;
    let end = start + 12_000;
    let chart = bins(&[], &[], (start, end), 400);
    assert_eq!(chart.frac(start), 0.0);
    assert_eq!(chart.frac(start + 6000), 0.5);
    assert_eq!(chart.frac(end), 1.0);
    assert!(chart.frac(start - 2000) < 0.0);
    assert_eq!(chart.ms_at(0.5), start + 6000);
}
