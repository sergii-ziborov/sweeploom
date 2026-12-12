//! `activity_bench` (A.10 of the spec, `#[ignore]`): 400 processes, per-sample work and the point
//! close stay inside their budgets. Run with `cargo test --release -- --ignored activity_bench`.

use std::time::{Duration, Instant};

use sweeploom_core::ProcessSnapshot;

use super::super::book::Book;
use super::super::connlog::ConnectLog;
use super::super::fixtures::{Build, at, proc};
use super::super::memory::Memory;
use super::super::places::Places;
use super::super::procs::Procs;
use super::*;

fn fleet(n: u32, tick: u64) -> Vec<ProcessSnapshot> {
    (0..n)
        .map(|pid| {
            let exe = format!(r"%L%\App{}\app{}.exe", pid % 120, pid % 120);
            let mut p = proc(pid + 1, &format!("app{}.exe", pid % 120), Some(&exe))
                .cpu(((pid as u64 * 7 + tick) % 40) as f32)
                .writes((pid as u64 % 9 + tick % 3) * 100_000);
            p.disk_read_delta = (pid as u64 % 5) * 200_000;
            p
        })
        .collect()
}

#[test]
#[ignore = "timing budget; run explicitly"]
fn activity_bench() {
    let places = Places::demo();
    let mut mem = Memory::default();
    let (log, book, off) = (ConnectLog::default(), Book::default(), HashSet::new());
    let mut activity = Activity::new(None);
    let (mut per_sample, mut closes) = (Vec::new(), Vec::new());
    for tick in 0..2000_u64 {
        let processes = fleet(400, tick);
        let now = at(tick * 5);
        let procs = Procs::build(&processes, &places, &mut mem, 0, now);
        let snapshot = ProcessSnapshotSet {
            captured_at: now,
            processes,
            memory: Default::default(),
            cpu: Default::default(),
            total_rss_bytes: 0,
        };
        let info = SampleInfo {
            bytes: false,
            cadence: Duration::from_secs(5),
            kind: SampleKind::Full,
        };
        let view = SampleView {
            now,
            info,
            gap: 5.0,
            snapshot: &snapshot,
            procs: &procs,
            log: &log,
            changed: &[],
            places: &places,
            mem: &mem,
            book: &book,
            off: &off,
        };
        let points = activity.brain.hist.len();
        let started = Instant::now();
        let _ = activity.on_sample(&view);
        let spent = started.elapsed();
        if tick % 5 == 4 || points != activity.brain.hist.len() {
            closes.push(spent);
        } else {
            per_sample.push(spent);
        }
    }
    let p95 = |list: &mut Vec<Duration>| {
        list.sort();
        list[list.len() * 95 / 100]
    };
    let (sample, close) = (p95(&mut per_sample), p95(&mut closes));
    eprintln!("per sample p95 {sample:?}, point close p95 {close:?}");
    let scale = if cfg!(debug_assertions) { 20 } else { 1 };
    assert!(
        sample <= Duration::from_micros(150) * scale,
        "per sample {sample:?}"
    );
    assert!(
        close <= Duration::from_millis(2) * scale,
        "point close {close:?}"
    );
}
