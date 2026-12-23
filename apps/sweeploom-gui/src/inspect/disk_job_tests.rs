use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use sweeploom_core::ProcessKey;
use sweeploom_procio::{Limits, Listing, OpenFile, OpenKind};

use super::disk_job::{DiskJob, DiskMsg, STORE_NOTE};

fn key(pid: u32) -> ProcessKey {
    ProcessKey {
        pid,
        started_at_unix_ms: 1,
    }
}

fn files() -> Listing {
    Listing::Files {
        items: vec![OpenFile {
            path: "x".into(),
            kind: OpenKind::File,
            read: true,
            write: false,
        }],
        truncated: false,
        timed_out: false,
        skipped: 0,
    }
}

/// A worker that answers each member after one token from `gate`.
fn gated(gate: Receiver<()>, runs: Arc<AtomicU32>) -> super::disk_job::DiskJob {
    let run = move |keys: Vec<ProcessKey>, _: Limits, tx: Sender<DiskMsg>| {
        runs.fetch_add(1, Ordering::SeqCst);
        for key in keys {
            if gate.recv().is_err() {
                return;
            }
            let _ = tx.send(DiskMsg::Member(key, files()));
        }
        let _ = tx.send(DiskMsg::Done);
    };
    DiskJob::with_runner(Arc::new(run), false)
}

fn settle(job: &mut DiskJob, now: Instant) {
    let end = Instant::now() + Duration::from_secs(5);
    while job.in_flight() && Instant::now() < end {
        job.poll(now);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!job.in_flight(), "worker did not finish");
}

#[test]
fn nothing_starts_while_hidden_or_without_members() {
    let (_tx, gate) = crossbeam_channel::unbounded();
    let mut job = gated(gate, Arc::new(AtomicU32::new(0)));
    let now = Instant::now();
    job.drive(now, &[key(1)], false, None);
    job.drive(now, &[], true, None);
    assert_eq!(job.spawns, 0);
    assert!(!job.in_flight());
}

#[test]
fn one_job_runs_at_a_time_and_streams_progress() {
    let (open, gate) = crossbeam_channel::unbounded();
    let mut job = gated(gate, Arc::new(AtomicU32::new(0)));
    let now = Instant::now();
    let keys = [key(1), key(2)];
    job.drive(now, &keys, true, None);
    job.drive(now, &keys, true, None);
    assert_eq!(job.spawns, 1, "a second job must not start");
    assert_eq!(job.progress, Some((0, 2)));
    open.send(()).unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    while job.progress != Some((1, 2)) && Instant::now() < end {
        job.poll(now);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(job.progress, Some((1, 2)));
    assert!(job.cache.contains_key(&key(1)) && !job.cache.contains_key(&key(2)));
    open.send(()).unwrap();
    settle(&mut job, now);
    assert_eq!(job.progress, None);
    assert_eq!(job.cache.len(), 2);
}

#[test]
fn the_next_read_waits_five_seconds() {
    let (open, gate) = crossbeam_channel::unbounded();
    let mut job = gated(gate, Arc::new(AtomicU32::new(0)));
    let t0 = Instant::now();
    open.send(()).unwrap();
    job.drive(t0, &[key(1)], true, None);
    settle(&mut job, t0);
    job.drive(t0 + Duration::from_secs(1), &[key(1)], true, None);
    assert_eq!(job.spawns, 1);
    open.send(()).unwrap();
    job.drive(t0 + Duration::from_secs(6), &[key(1)], true, None);
    assert_eq!(job.spawns, 2);
    settle(&mut job, t0 + Duration::from_secs(6));
    job.refresh();
    open.send(()).unwrap();
    job.drive(t0 + Duration::from_secs(7), &[key(1)], true, None);
    assert_eq!(job.spawns, 3, "refresh makes the read due at once");
}

#[test]
fn a_new_member_starts_a_read_before_the_cadence() {
    let (open, gate) = crossbeam_channel::unbounded();
    let mut job = gated(gate, Arc::new(AtomicU32::new(0)));
    let t0 = Instant::now();
    open.send(()).unwrap();
    job.drive(t0, &[key(1)], true, None);
    settle(&mut job, t0);
    open.send(()).unwrap();
    job.drive(t0 + Duration::from_secs(1), &[key(1), key(2)], true, None);
    assert_eq!(job.spawns, 2);
}

#[test]
fn the_store_edition_answers_without_a_worker() {
    let run = |_: Vec<ProcessKey>, _: Limits, _: Sender<DiskMsg>| panic!("must not run");
    let mut job = DiskJob::with_runner(Arc::new(run), true);
    job.drive(Instant::now(), &[key(1)], true, None);
    assert_eq!(job.spawns, 0);
    assert_eq!(job.cache[&key(1)].listing, Listing::Unsupported(STORE_NOTE));
}

#[test]
fn a_dead_worker_leaves_a_readable_placeholder() {
    let run = |_: Vec<ProcessKey>, _: Limits, _: Sender<DiskMsg>| panic!("worker died");
    let mut job = DiskJob::with_runner(Arc::new(run), false);
    let now = Instant::now();
    job.drive(now, &[key(1)], true, None);
    settle(&mut job, now);
    assert!(matches!(
        job.cache[&key(1)].listing,
        Listing::Unsupported(_)
    ));
}

#[test]
fn observations_count_completed_refreshes_and_deduplicate_shared_paths() {
    let runs = Arc::new(AtomicU32::new(0));
    let worker_runs = Arc::clone(&runs);
    let run = move |keys: Vec<ProcessKey>, _: Limits, tx: Sender<DiskMsg>| {
        let run = worker_runs.fetch_add(1, Ordering::SeqCst);
        for key in keys {
            let names: &[&str] = match (run, key.pid) {
                (0, 3) => &["a.bin", "b.bin"],
                (_, 3) => &[],
                _ => &["a.bin"],
            };
            let items = names
                .iter()
                .map(|name| OpenFile {
                    path: (*name).into(),
                    kind: OpenKind::File,
                    read: true,
                    write: false,
                })
                .collect();
            let _ = tx.send(DiskMsg::Member(
                key,
                Listing::Files {
                    items,
                    truncated: false,
                    timed_out: false,
                    skipped: 0,
                },
            ));
        }
        let _ = tx.send(DiskMsg::Done);
    };
    let mut job = DiskJob::with_runner(Arc::new(run), false);
    let now = Instant::now();
    let members = [key(1), key(2), key(3)];
    job.drive(now, &members, true, None);
    settle(&mut job, now);
    assert_eq!(job.observation(Path::new("a.bin")), (1, 1));
    assert_eq!(job.observation(Path::new("b.bin")), (1, 1));
    job.refresh();
    job.drive(now + Duration::from_secs(5), &members, true, None);
    settle(&mut job, now + Duration::from_secs(5));
    assert_eq!(job.observation(Path::new("a.bin")), (2, 2));
    assert_eq!(job.observation(Path::new("b.bin")), (1, 2));
}

#[test]
fn a_gone_answer_keeps_the_last_list() {
    let run = |keys: Vec<ProcessKey>, _: Limits, tx: Sender<DiskMsg>| {
        for key in keys {
            let _ = tx.send(DiskMsg::Member(key, Listing::Gone));
        }
        let _ = tx.send(DiskMsg::Done);
    };
    let mut job = DiskJob::with_runner(Arc::new(run), false);
    let now = Instant::now();
    job.inject(
        key(1),
        super::DiskEntry {
            listing: files(),
            at: now,
        },
    );
    job.refresh();
    job.drive(now, &[key(1)], true, None);
    settle(&mut job, now);
    assert!(matches!(job.cache[&key(1)].listing, Listing::Files { .. }));
}
