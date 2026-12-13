//! What the tiered store keeps: frames per window, bytes under the cap,
//! dictionary collection and the design-point size (spec 3.9).

use std::collections::HashSet;
use std::time::{Duration, SystemTime};

use sweeploom_core::ProcessKey;
use sweeploom_process::ProcessSnapshotSet;

use crate::frame::FrameIn;
use crate::store::Store;
use crate::tests_equiv::{frames, frames_edited};
use crate::tiered::TieredStore;
use crate::{Config, FakeShape, StoreKind};

fn config(window_secs: u64, cap_mib: usize) -> Config {
    Config {
        store: StoreKind::Tiered,
        ..Config::new(window_secs, cap_mib)
    }
}

fn shape(procs: usize, flows: usize) -> FakeShape {
    FakeShape {
        procs,
        flows,
        ..FakeShape::default()
    }
}

/// Background processes get ~480-character command lines and restart about
/// 0.8 times a second in all (spec 3.9 design point).
pub(crate) fn design_edit(
    now: SystemTime,
    secs: i64,
    procs: usize,
) -> impl Fn(i64, &mut ProcessSnapshotSet) {
    move |off, snap| {
        let at = snap.captured_at;
        let s = off + secs;
        for p in &mut snap.processes {
            let Some(i) = (p.pid.checked_sub(2000))
                .filter(|n| n % 4 == 0 && (*n / 4) < procs as u32)
                .map(|n| i64::from(n / 4))
            else {
                continue;
            };
            let filler = format!(" --option-{i}=C:\\Users\\dev\\AppData\\Local\\Programs\\tool");
            let mut arg = String::with_capacity(500);
            while arg.len() < 480 {
                arg.push_str(&filler);
            }
            p.command = vec![p.name.clone(), arg];
            let lived = s + i * 5 / 4;
            let generation = lived / 500;
            if generation > 0 {
                let started = now - Duration::from_secs((lived % 500 - off).unsigned_abs());
                p.pid += 100_000 * generation as u32;
                p.key = ProcessKey::new(p.pid, Some(started));
                p.started_at = Some(started);
                p.runtime = at.duration_since(started).unwrap_or_default();
            }
        }
    }
}

/// Frames of the design point: `procs` processes, `flows` flows, long
/// command lines and churn.
pub(crate) fn design(now: SystemTime, secs: i64, procs: usize, flows: usize) -> Vec<FrameIn> {
    let edit = design_edit(now, secs, procs);
    frames_edited(now, secs, &shape(procs, flows), &edit)
}

fn kept(window_secs: u64) -> usize {
    let frames = frames(SystemTime::now(), window_secs as i64 * 3 / 2, &shape(20, 0));
    let config = config(window_secs, 64);
    let mut store = TieredStore::new();
    for frame in frames {
        let at = frame.at;
        store.record(frame);
        store.evict(at, &config);
    }
    store.times().len()
}

#[test]
fn frames_kept_per_window_are_the_fast_two_minutes_and_5_s_merges() {
    for (window, want) in [
        (60, 60),
        (300, 120 + 36),
        (600, 120 + 96),
        (1800, 120 + 336),
    ] {
        let got = kept(window);
        assert!(
            got.abs_diff(want) <= 5,
            "{window} s window: {got} frames, want about {want}"
        );
    }
}

#[test]
fn a_small_cap_is_enforced_even_when_one_snapshot_is_oversized() {
    let config = Config {
        cap_bytes: 1 << 20,
        ..config(600, 1)
    };
    let mut store = TieredStore::new();
    let mut cut = 0;
    for frame in frames(SystemTime::now(), 90, &shape(3000, 300)) {
        let at = frame.at;
        store.record(frame);
        let evicted = store.evict(at, &config);
        cut += usize::from(evicted.cut_by_cap.is_some());
        assert!(store.bytes() <= config.cap_bytes, "{} bytes", store.bytes());
    }
    assert!(cut > 0, "the cap never cut");
    let now = SystemTime::now();
    let mut tiny = TieredStore::new();
    tiny.record(frames(now, 1, &shape(20, 4)).pop().expect("one frame"));
    let evicted = tiny.evict(
        now,
        &Config {
            cap_bytes: 1,
            ..config
        },
    );
    assert!(evicted.cut_by_cap.is_some());
    assert!(tiny.times().is_empty());
    assert_eq!(tiny.bytes(), 0);

    // Record again after a cut, with room for one snapshot.
    tiny.record(frames(now, 1, &shape(20, 4)).pop().expect("one frame"));
    tiny.evict(now, &config);
    assert_eq!(tiny.times(), [now]);
}

/// The first physical frame serial of every chunk: what decoding still needs.
fn floor(store: &TieredStore) -> Option<u32> {
    (store.slow.iter().chain(&store.fast))
        .filter_map(|chunk| chunk.serial.first().copied())
        .min()
}

#[test]
fn the_dictionary_forgets_what_no_kept_frame_uses() {
    let now = SystemTime::now();
    let frames = design(now, 900, 60, 40);
    let config = config(180, 64);
    let mut store = TieredStore::new();
    for frame in &frames {
        store.record(frame.clone());
        store.evict(frame.at, &config);
        let floor = floor(&store).expect("frames");
        assert!(store.dict.oldest_use().is_none_or(|used| used >= floor));
    }
    // Only processes of the kept chunks (the window plus at most one partly
    // hidden chunk) are still known.
    let newest = frames.last().expect("frames").at;
    let since = newest - config.window - Duration::from_secs(60);
    let recent: HashSet<ProcessKey> = (frames.iter().filter(|f| f.at >= since))
        .flat_map(|f| f.snapshot.processes.iter().map(|p| p.key))
        .collect();
    let all: HashSet<ProcessKey> = (frames.iter())
        .flat_map(|f| f.snapshot.processes.iter().map(|p| p.key))
        .collect();
    let [procs, ..] = store.dict.counts();
    assert!(all.len() > recent.len(), "the run has churn");
    assert!(
        procs <= recent.len(),
        "{procs} processes known, {} recent",
        recent.len()
    );
}

#[test]
fn clear_gives_the_memory_back() {
    let mut store = TieredStore::new();
    for frame in frames(SystemTime::now(), 120, &shape(200, 60)) {
        store.record(frame);
    }
    assert!(store.bytes() > 50_000);
    store.clear();
    assert!(store.bytes() < 4096, "{} bytes", store.bytes());
    assert!(store.times().is_empty() && store.oldest().is_none());
}

#[test]
fn ten_minutes_with_400_processes_fit_in_a_few_megabytes() {
    let now = SystemTime::now();
    let config = config(600, 32);
    let mut store = TieredStore::new();
    for frame in design(now, 600, 400, 300) {
        let at = frame.at;
        store.record(frame);
        store.evict(at, &config);
    }
    let bytes = store.bytes();
    // The fixture includes distinct 480-byte arguments and process churn.
    assert!(bytes <= 3_500_000, "{bytes} bytes");
}
