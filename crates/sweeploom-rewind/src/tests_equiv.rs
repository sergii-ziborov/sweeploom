//! The tiered store gives back what the naive store does: exactly, after the
//! documented quantization, on the fast tier; and the merge rules applied to
//! the naive frames of a bucket on the slow tier. The reference quantizer and
//! merge here are written from the spec, not shared with the store.

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use sweeploom_core::{ProcessKey, SessionRecommendation};
use sweeploom_process::ProcessSnapshotSet;
use sweeploom_session::AttributionRoots;

use crate::fake_story::{noise, story};
use crate::fake_world::snapshot_at;
use crate::frame::{FrameIn, LastScores};
use crate::naive::NaiveStore;
use crate::store::Store;
use crate::tiered::TieredStore;
use crate::{Config, FakeShape, HostAt, RecordKind, Sample, StoreKind};

/// One-second frames of the fake machine, `secs` of them ending at `now`.
pub(crate) fn frames(now: SystemTime, secs: i64, shape: &FakeShape) -> Vec<FrameIn> {
    frames_edited(now, secs, shape, &|_, _| {})
}

/// [`frames`], with `edit` applied to each snapshot (offset, snapshot).
pub(crate) fn frames_edited(
    now: SystemTime,
    secs: i64,
    shape: &FakeShape,
    edit: &dyn Fn(i64, &mut ProcessSnapshotSet),
) -> Vec<FrameIn> {
    let story = story();
    let (roots, last) = (AttributionRoots::default(), LastScores::new());
    (1 - secs..=0)
        .map(|off| {
            let mut snapshot = snapshot_at(now, off, shape, &story);
            edit(off, &mut snapshot);
            let sample = Sample {
                snapshot,
                kind: if off % 7 == 0 {
                    RecordKind::Light
                } else {
                    RecordKind::Full
                },
                hidden: off % 11 == 0,
                born: 0,
            };
            let mut frame = FrameIn::from_sample(sample, &roots, &last);
            let t = off.unsigned_abs();
            let rate = 150_000.0 * (0.6 + noise(t, 3));
            frame.host = HostAt {
                rx_bps: Some(rate),
                tx_bps: (off % 5 != 0).then_some(rate * 0.12),
                gpu_pct: Some(3.0 + noise(t, 4) * 6.0),
            };
            for (n, score) in frame.scores.iter_mut().enumerate() {
                score.recommendation = SessionRecommendation {
                    estimated_reclaimable_rss: t * 4096 + n as u64,
                    ..score.recommendation
                };
                score.last_activity = (t % 3 == 0).then(|| now - Duration::from_secs(t));
            }
            frame
        })
        .collect()
}

fn x100(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        ((f64::from(value) * 100.0).round() as u64) as f32 / 100.0
    } else {
        0.0
    }
}

/// `frame` with the encoding's rounding applied (spec 3.3).
pub(crate) fn quantize(frame: &FrameIn) -> FrameIn {
    let mut out = frame.clone();
    let kib = |bytes: &mut u64| *bytes = *bytes / 1024 * 1024;
    let snap = &mut out.snapshot;
    for p in &mut snap.processes {
        p.cpu_percent = x100(p.cpu_percent);
        kib(&mut p.rss_bytes);
        kib(&mut p.virtual_bytes);
        p.runtime = (p.started_at)
            .and_then(|started| frame.at.duration_since(started).ok())
            .unwrap_or_default();
    }
    let memory = &mut snap.memory;
    for bytes in [
        &mut memory.total_bytes,
        &mut memory.used_bytes,
        &mut memory.available_bytes,
        &mut memory.swap_total_bytes,
        &mut memory.swap_used_bytes,
        &mut snap.total_rss_bytes,
    ] {
        kib(bytes);
    }
    snap.cpu.usage_percent = x100(snap.cpu.usage_percent);
    for core in &mut snap.cpu.cores {
        *core = core.clamp(0.0, 255.0).round();
    }
    out.host.gpu_pct = out.host.gpu_pct.map(x100);
    out
}

fn mean(sum: u64, n: u64) -> u64 {
    (sum + n / 2) / n.max(1)
}

fn mean_of(values: impl Iterator<Item = Option<f32>>) -> Option<f32> {
    let seen: Vec<f64> = values.flatten().map(f64::from).collect();
    (!seen.is_empty()).then(|| (seen.iter().sum::<f64>() / seen.len() as f64) as f32)
}

/// One frame for the quantized frames of one bucket (spec 3.4).
pub(crate) fn merged(bucket: &[FrameIn]) -> FrameIn {
    let mut out = bucket.last().expect("a frame").clone();
    let cents = |v: f32| (f64::from(v) * 100.0).round() as u64;
    let mut per: HashMap<ProcessKey, (u64, u64, u64, u64)> = HashMap::new();
    for frame in bucket {
        for p in &frame.snapshot.processes {
            let entry = per.entry(p.key).or_default();
            *entry = (
                entry.0 + cents(p.cpu_percent),
                entry.1 + 1,
                entry.2 + p.disk_read_delta,
                entry.3 + p.disk_write_delta,
            );
        }
    }
    for p in &mut out.snapshot.processes {
        let (sum, n, read, write) = per[&p.key];
        p.cpu_percent = mean(sum, n) as f32 / 100.0;
        (p.disk_read_delta, p.disk_write_delta) = (read, write);
    }
    let n = bucket.len() as u64;
    let host_cpu = bucket
        .iter()
        .map(|f| cents(f.snapshot.cpu.usage_percent))
        .sum();
    out.snapshot.cpu.usage_percent = mean(host_cpu, n) as f32 / 100.0;
    for (index, core) in out.snapshot.cpu.cores.iter_mut().enumerate() {
        let seen: Vec<u64> = (bucket.iter())
            .filter_map(|f| f.snapshot.cpu.cores.get(index).map(|c| *c as u64))
            .collect();
        *core = mean(seen.iter().sum(), seen.len() as u64) as f32;
    }
    out.host.rx_bps = mean_of(bucket.iter().map(|f| f.host.rx_bps));
    out.host.tx_bps = mean_of(bucket.iter().map(|f| f.host.tx_bps));
    let gpu = mean_of(
        bucket
            .iter()
            .map(|f| f.host.gpu_pct.map(|g| cents(g) as f32)),
    );
    out.host.gpu_pct = gpu.map(|g| g.round() / 100.0);
    out
}

/// Field-by-field equality (the frame types do not all derive it).
pub(crate) fn same(a: &FrameIn, b: &FrameIn) -> bool {
    let shape = |f: &FrameIn| -> Vec<_> {
        (f.shapes.iter())
            .map(|s| (s.id, s.kind, s.members.clone()))
            .collect()
    };
    let (x, y) = (&a.snapshot, &b.snapshot);
    a.at == b.at
        && a.kind == b.kind
        && a.hidden == b.hidden
        && a.host == b.host
        && a.scores == b.scores
        && shape(a) == shape(b)
        && x.captured_at == y.captured_at
        && x.processes == y.processes
        && x.memory == y.memory
        && x.cpu == y.cpu
        && x.total_rss_bytes == y.total_rss_bytes
}

fn small() -> FakeShape {
    FakeShape {
        procs: 40,
        flows: 24,
        ..FakeShape::default()
    }
}

fn bucket_of(at: SystemTime) -> u64 {
    crate::convert::ns_of(at) / 5_000_000_000
}

#[test]
fn the_fast_tier_gives_back_every_frame_after_quantization() {
    let frames = frames(SystemTime::now(), 300, &small());
    let mut tiered = TieredStore::new();
    let mut reference = NaiveStore::new();
    for frame in &frames {
        tiered.record(frame.clone());
        reference.record(quantize(frame));
    }
    assert!(tiered.times() == reference.times());
    for frame in &frames {
        let (got, tail) = tiered.materialize(frame.at, None).expect("frame");
        let (want, want_tail) = reference.materialize(frame.at, None).expect("frame");
        assert!(same(&got, &want), "frame at {:?}", frame.at);
        assert!(tail == want_tail);
    }
    let mut seen = Vec::new();
    tiered.for_each_between(frames[40].at, frames[90].at, &mut |f| seen.push(f.at));
    assert_eq!(
        seen,
        frames[40..=90].iter().map(|f| f.at).collect::<Vec<_>>()
    );
}

#[test]
fn the_open_frame_takes_part_as_the_newest() {
    let frames = frames(SystemTime::now(), 80, &small());
    let (open, sealed) = frames.split_last().expect("frames");
    let mut tiered = TieredStore::new();
    let mut reference = NaiveStore::new();
    for frame in sealed {
        tiered.record(frame.clone());
        reference.record(quantize(frame));
    }
    let late = open.at + Duration::from_secs(9);
    let (got, tail) = tiered.materialize(late, Some(open)).expect("open");
    let (want, want_tail) = reference.materialize(late, Some(open)).expect("open");
    assert!(same(&got, open) && same(&want, open));
    assert!(tail == want_tail);
}

#[test]
fn the_slow_tier_is_the_merge_of_each_naive_bucket() {
    let frames = frames(SystemTime::now(), 600, &small());
    let config = Config {
        store: StoreKind::Tiered,
        ..Config::new(600, 64)
    };
    let mut tiered = TieredStore::new();
    for frame in &frames {
        tiered.record(frame.clone());
        tiered.evict(frame.at, &config);
    }
    let newest = frames.last().expect("frames").at;
    let cut = newest - config.fast_span;
    // The reference: whole buckets older than the cut merged, the rest as is.
    let mut reference = NaiveStore::new();
    let mut at = 0;
    while at < frames.len() {
        let b = bucket_of(frames[at].at);
        let end = at
            + frames[at..]
                .iter()
                .take_while(|f| bucket_of(f.at) == b)
                .count();
        let bucket: Vec<FrameIn> = frames[at..end].iter().map(quantize).collect();
        if frames[end - 1].at < cut && end < frames.len() {
            reference.record(merged(&bucket));
        } else {
            bucket.into_iter().for_each(|f| reference.record(f));
        }
        at = end;
    }
    let times = tiered.times();
    assert!(times == reference.times());
    // About 96 merged frames (480 s / 5 s) and 120 as sampled.
    assert!(
        (210..=222).contains(&times.len()),
        "frames: {}",
        times.len()
    );
    for at in times {
        let (got, tail) = tiered.materialize(at, None).expect("frame");
        let (want, want_tail) = reference.materialize(at, None).expect("frame");
        assert!(same(&got, &want), "frame at {at:?}");
        assert!(tail == want_tail);
    }
}
