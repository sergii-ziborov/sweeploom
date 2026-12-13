//! More worker tests: tails, snapping, silence and clearing.

use std::time::Duration;

use crate::tests_worker::{ask, events_of, fed, handle, small, stats_of};
use crate::{ClearReason, Config, Control, EventKind, RecordKind, Snap};

#[test]
fn a_process_tail_is_the_mean_peak_and_last_points_of_what_was_recorded() {
    let fake = small();
    let mut h = fed(&fake);
    let moment = ask(&mut h, fake.now, Snap::AtOrBefore);
    let last = fake.samples.last().expect("sample");
    let key = last
        .snapshot
        .processes
        .iter()
        .find(|p| p.pid == 2000)
        .expect("proc")
        .key;
    let from = fake.now - Duration::from_secs(300);
    let values: Vec<(f32, u64)> = fake
        .samples
        .iter()
        .filter(|s| s.snapshot.captured_at >= from)
        .filter_map(|s| s.snapshot.processes.iter().find(|p| p.key == key))
        .map(|p| (p.cpu_percent, p.rss_bytes))
        .collect();
    let tail = moment.procs.get(&key).expect("tail");
    // The encoded store keeps CPU at 0.01 % and memory in KiB (spec 3.3).
    let near = |a: f32, b: f32| (a - b).abs() <= 0.005 + 1e-4;
    let mean = values.iter().map(|v| f64::from(v.0)).sum::<f64>() / values.len() as f64;
    assert!((f64::from(tail.avg_5m) - mean).abs() < 0.006);
    assert_eq!(
        tail.peak_rss,
        values.iter().map(|v| v.1).max().expect("peak") / 1024 * 1024
    );
    assert_eq!(tail.samples as usize, values.len());
    let points: Vec<f32> = values.iter().map(|v| v.0).collect();
    let want = &points[points.len() - crate::TAIL_SPARK..];
    assert_eq!(tail.spark.len(), want.len());
    assert!(tail.spark.iter().zip(want).all(|(a, b)| near(*a, *b)));
    assert!(near(tail.cpu_now, *points.last().expect("point")));
    assert_eq!(moment.procs.len(), moment.snapshot.processes.len());
}

#[test]
fn seeking_snaps_to_recorded_samples() {
    let fake = small();
    let mut h = fed(&fake);
    let mid = fake.ago(30);
    let exact = ask(&mut h, mid + Duration::from_millis(400), Snap::AtOrBefore);
    assert_eq!(exact.at, mid);
    assert_eq!(ask(&mut h, mid, Snap::Before).at, fake.ago(31));
    assert_eq!(ask(&mut h, mid, Snap::After).at, fake.ago(29));
    assert_eq!(ask(&mut h, fake.now, Snap::After).at, fake.now);
    assert_eq!(
        ask(&mut h, fake.ago(5000), Snap::Before).at,
        fake.samples[0].snapshot.captured_at
    );
    assert_eq!(
        ask(&mut h, fake.now + Duration::from_secs(9), Snap::AtOrBefore).at,
        fake.now
    );
    // The replay saw the 300 s before the moment, once each.
    let replayed = ask(&mut h, fake.now, Snap::AtOrBefore).net;
    assert_eq!(replayed.1, Some(fake.now));
    assert!(replayed.0 > 100);
}

#[test]
fn tray_samples_every_30_seconds_are_not_gaps_and_are_recorded_as_light() {
    let fake = small();
    let mut h = handle();
    let tap = h.tap();
    let base = fake.samples[0].snapshot.clone();
    for n in 0..6_u64 {
        let mut sample = base.clone();
        sample.captured_at += Duration::from_secs(30 * n);
        tap.offer_with(&sample, RecordKind::Light, true);
        h.pump();
    }
    let kinds: Vec<EventKind> = events_of(&h).iter().map(|e| e.kind).collect();
    assert!(!kinds.contains(&EventKind::Gap) && !kinds.contains(&EventKind::Cleared));
    assert_eq!(stats_of(&h).frames, 6);
    let last = ask(
        &mut h,
        base.captured_at + Duration::from_secs(150),
        Snap::AtOrBefore,
    );
    assert_eq!(last.kind, RecordKind::Light);
}

#[test]
fn a_long_silence_is_marked_and_a_hidden_stall_clears() {
    let fake = small();
    let gaps: Vec<u16> = events_of(&fed(&fake))
        .iter()
        .filter(|e| e.kind == EventKind::Gap)
        .map(|e| e.count)
        .collect();
    assert_eq!(gaps, [40]);

    let base = fake.samples[0].snapshot.clone();
    let mut later = base.clone();
    later.captured_at += Duration::from_secs(200);
    let mut visible = handle();
    let tap = visible.tap();
    tap.offer(&base, RecordKind::Full);
    visible.pump();
    tap.offer(&later, RecordKind::Full);
    visible.pump();
    assert_eq!(
        stats_of(&visible).frames,
        2,
        "a visible gap is a gap, not a clear"
    );

    let mut hidden = handle();
    let tap = hidden.tap();
    tap.offer_with(&base, RecordKind::Light, true);
    hidden.pump();
    tap.offer_with(&later, RecordKind::Light, true);
    hidden.pump();
    assert_eq!(stats_of(&hidden).frames, 1);
    assert!(
        events_of(&hidden)
            .iter()
            .any(|e| e.kind == EventKind::Cleared)
    );
}

#[test]
fn a_sample_taken_before_a_clear_but_delivered_after_it_is_not_kept() {
    let fake = small();
    let base = fake.samples[0].snapshot.clone();
    let mut h = handle();
    // The sample thread starts (and takes its tap), then the window hides.
    let early = h.tap();
    h.send(Control::Clear(ClearReason::Hidden));
    h.pump();
    early.offer(&base, RecordKind::Full);
    h.pump();
    assert_eq!(stats_of(&h).frames, 0, "the pre-hide frame was not kept");
    // A sample that starts after the clear is recorded as usual.
    h.tap().offer(&base, RecordKind::Full);
    h.pump();
    assert_eq!(stats_of(&h).frames, 1);
    // Delivered in the same pass as the clear, still before it was handled.
    let queued = h.tap();
    queued.offer(&base, RecordKind::Full);
    h.send(Control::Clear(ClearReason::Hidden));
    h.pump();
    assert_eq!(stats_of(&h).frames, 0);
}

#[test]
fn clear_and_configure_apply_at_once() {
    let fake = small();
    let mut h = fed(&fake);
    h.send(Control::Configure(Config::new(60, 64)));
    h.pump();
    {
        let shared = h.shared();
        let shared = shared.lock().expect("shared");
        let (oldest, newest) = (
            shared.oldest.expect("oldest"),
            shared.newest.expect("newest"),
        );
        assert!(newest.duration_since(oldest).expect("order") <= Duration::from_secs(60));
        assert!(!shared.spark.is_empty());
    }
    h.send(Control::Clear(ClearReason::User));
    h.pump();
    let shared = h.shared();
    let shared = shared.lock().expect("shared");
    assert_eq!(
        (shared.stats.frames, shared.oldest, shared.newest),
        (0, None, None)
    );
    assert!(shared.spark.is_empty());
    let kinds: Vec<EventKind> = shared
        .events
        .iter()
        .flat_map(|c| c.iter())
        .map(|e| e.kind)
        .collect();
    assert_eq!(kinds, [EventKind::Cleared]);
}
