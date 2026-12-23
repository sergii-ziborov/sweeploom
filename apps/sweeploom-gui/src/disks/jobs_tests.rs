//! Tests of the Disks jobs: threads, supersede and stop, debounce, refresh rules, no inline threads.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

use eframe::egui;
use sweeploom_disks::fake::FakeBackend;
use sweeploom_disks::{
    BitLocker, ClusterMap, DiskBackend, DiskError, DiskHealth, DiskId, DiskSnapshot, Platform,
    SampleInput, VolumeId,
};

use super::super::data::Data;

/// A fake machine that counts what is asked of it and can be told to fail or to hold.
#[derive(Clone, Default)]
struct Counters {
    snapshots: Arc<AtomicUsize>,
    places: Arc<AtomicUsize>,
    saw_stop: Arc<AtomicBool>,
    fail: Arc<AtomicBool>,
    threads: Arc<Mutex<Vec<ThreadId>>>,
}

impl Counters {
    fn reads(&self) -> usize {
        self.snapshots.load(Ordering::SeqCst)
    }
}

struct Probe {
    inner: FakeBackend,
    seen: Counters,
    hold_place: bool,
    unknown_bitlocker: bool,
}

impl Probe {
    fn new(hold_place: bool, unknown_bitlocker: bool) -> (Box<Self>, Counters) {
        let seen = Counters::default();
        let probe = Self {
            inner: FakeBackend::new(),
            seen: seen.clone(),
            hold_place,
            unknown_bitlocker,
        };
        (Box::new(probe), seen)
    }
}

impl DiskBackend for Probe {
    fn snapshot(&self) -> Result<DiskSnapshot, DiskError> {
        self.seen.snapshots.fetch_add(1, Ordering::SeqCst);
        let id = thread::current().id();
        self.seen.threads.lock().unwrap().push(id);
        if self.seen.fail.load(Ordering::SeqCst) {
            return Err(DiskError::Timeout);
        }
        let mut snapshot = self.inner.snapshot()?;
        if self.unknown_bitlocker {
            let parts = snapshot.disks.iter_mut().flat_map(|d| &mut d.partitions);
            parts
                .filter_map(|p| p.volume.as_mut())
                .for_each(|v| v.bitlocker = BitLocker::Unknown);
        }
        Ok(snapshot)
    }

    fn health(&self, disk: &DiskId) -> Result<DiskHealth, DiskError> {
        self.inner.health(disk)
    }

    fn place(
        &self,
        input: &SampleInput,
        stop: &AtomicBool,
        progress: &mut dyn FnMut(u32, u32),
    ) -> Result<ClusterMap, DiskError> {
        self.seen.places.fetch_add(1, Ordering::SeqCst);
        if self.hold_place {
            sleep_until(|| stop.load(Ordering::Relaxed));
            let stopped = stop.load(Ordering::Relaxed);
            self.seen.saw_stop.store(stopped, Ordering::SeqCst);
            return Err(DiskError::Cancelled);
        }
        progress(1, 1);
        self.inner.place(input, stop, progress)
    }

    fn bitmap(&self, volume: &VolumeId) -> Result<ClusterMap, DiskError> {
        self.inner.bitmap(volume)
    }
}

/// One egui frame with the window focused or not, running `body` inside it.
fn frame(ctx: &egui::Context, focused: bool, body: impl FnMut(&egui::Context)) {
    let input = egui::RawInput {
        focused,
        ..egui::RawInput::default()
    };
    let _ = ctx.run(input, body);
}

/// Poll once a frame until `done` is true, for at most five seconds.
fn wait_for(data: &mut Data, ctx: &egui::Context, done: impl Fn(&Data) -> bool) -> bool {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(5) {
        frame(ctx, true, |ctx| data.poll(ctx, true));
        if done(data) {
            return true;
        }
        thread::sleep(Duration::from_millis(5));
    }
    false
}

/// Poll until the backend has been asked for `n` snapshots.
fn wait_reads(data: &mut Data, ctx: &egui::Context, seen: &Counters, n: usize) -> bool {
    wait_for(data, ctx, |_| seen.reads() == n)
}

/// Sleep until done, for at most five seconds.
fn sleep_until(done: impl Fn() -> bool) {
    let started = Instant::now();
    while !done() && started.elapsed() < Duration::from_secs(5) {
        thread::sleep(Duration::from_millis(5));
    }
}

fn first_volume(data: &Data) -> VolumeId {
    let part = &data.snapshot().unwrap().disks[1].partitions[1];
    part.volume.as_ref().unwrap().id.clone()
}

#[test]
fn a_fake_snapshot_arrives_with_health_on_a_job_thread() {
    let (backend, seen) = Probe::new(false, false);
    let mut data = Data::threaded(backend);
    let ctx = egui::Context::default();
    assert!(
        data.snapshot().is_none() && data.job().is_none(),
        "nothing starts on its own"
    );
    data.want_snapshot();
    assert!(wait_for_snapshot(&mut data, &ctx), "two requests, one read");
    let snapshot = data.snapshot().unwrap();
    assert_eq!(snapshot.disks.len(), 2);
    assert!(data.health(&snapshot.disks[0].id).is_some());
    assert!(data.health(&snapshot.disks[1].id).is_some());
    assert_eq!(seen.reads(), 1, "two requests became one read");
    assert_ne!(seen.threads.lock().unwrap()[0], thread::current().id());
    assert!(data.error().is_none());
}

#[test]
fn a_new_map_request_stops_the_old_one() {
    let (backend, seen) = Probe::new(true, false);
    let mut data = Data::threaded(backend);
    let ctx = egui::Context::default();
    let volume = VolumeId("v".to_owned());
    let input = |name: &str| SampleInput {
        volume: VolumeId(name.to_owned()),
        roots: Vec::new(),
    };
    data.want_map(input("first"));
    assert_eq!(
        data.job().map(|j| (j.label, j.cancellable)),
        Some(("Placing files".to_owned(), true))
    );
    sleep_until(|| seen.places.load(Ordering::SeqCst) >= 1);
    data.want_map(input("second"));
    sleep_until(|| seen.saw_stop.load(Ordering::SeqCst));
    assert!(
        seen.saw_stop.load(Ordering::SeqCst),
        "the first job saw its stop flag"
    );
    data.cancel_map();
    assert!(data.job().is_none());
    frame(&ctx, true, |ctx| data.poll(ctx, true));
    assert!(
        data.map(&volume).is_none() && data.map_error().is_none(),
        "a cancelled map is no result"
    );
}

#[test]
fn a_finished_map_job_stores_its_map_and_clears_the_job() {
    let (backend, _) = Probe::new(false, false);
    let mut data = Data::threaded(backend);
    let ctx = egui::Context::default();
    assert!(wait_for_snapshot(&mut data, &ctx));
    let volume = first_volume(&data);
    data.want_map(SampleInput {
        volume: volume.clone(),
        roots: Vec::new(),
    });
    assert!(wait_for(&mut data, &ctx, |d| d.job().is_none()
        && d.map(&volume).is_some()));
    assert_eq!(data.map(&volume).unwrap().files.len(), 60);
}

fn wait_for_snapshot(data: &mut Data, ctx: &egui::Context) -> bool {
    data.want_snapshot();
    wait_for(data, ctx, |d| d.snapshot().is_some() && d.job().is_none())
}

#[test]
fn fake_and_test_data_run_on_the_calling_thread_and_never_spawn() {
    let (backend, seen) = Probe::new(false, false);
    let mut data = Data::with_backend(backend);
    assert_eq!(seen.reads(), 1);
    assert!(data.snapshot().is_some());
    data.want_snapshot();
    data.want_map(SampleInput {
        volume: first_volume(&data),
        roots: Vec::new(),
    });
    let threads = seen.threads.lock().unwrap().clone();
    assert_eq!(threads.len(), 2);
    assert!(threads.iter().all(|id| *id == thread::current().id()));
    assert!(data.job().is_none());
    let ctx = egui::Context::default();
    data.backdate(Duration::from_secs(60));
    frame(&ctx, true, |ctx| data.poll(ctx, true));
    assert_eq!(seen.reads(), 2, "poll does nothing for inline data");
    assert!(Data::for_tests().job().is_none());
}

#[test]
fn auto_refresh_needs_a_visible_screen_and_a_focused_window() {
    let (backend, seen) = Probe::new(false, false);
    let mut data = Data::threaded(backend);
    let ctx = egui::Context::default();
    assert!(wait_for_snapshot(&mut data, &ctx));
    assert_eq!(seen.reads(), 1);
    data.backdate(Duration::from_secs(20));
    frame(&ctx, true, |ctx| data.poll(ctx, false));
    frame(&ctx, false, |ctx| data.poll(ctx, true));
    thread::sleep(Duration::from_millis(100));
    frame(&ctx, true, |ctx| data.poll(ctx, false));
    assert_eq!(seen.reads(), 1, "hidden or unfocused: no refresh");
    assert!(wait_reads(&mut data, &ctx, &seen, 2), "visible: refresh");
}

#[test]
fn refresh_requests_wait_out_the_debounce() {
    let (backend, seen) = Probe::new(false, false);
    let mut data = Data::threaded(backend);
    let ctx = egui::Context::default();
    assert!(wait_for_snapshot(&mut data, &ctx));
    thread::sleep(Duration::from_millis(1100));
    data.want_snapshot();
    frame(&ctx, true, |ctx| data.poll(ctx, false));
    assert!(wait_reads(&mut data, &ctx, &seen, 2));
    assert!(wait_for(&mut data, &ctx, |data| data.job().is_none()));
    data.want_snapshot();
    frame(&ctx, true, |ctx| data.poll(ctx, false));
    thread::sleep(Duration::from_millis(100));
    frame(&ctx, true, |ctx| data.poll(ctx, false));
    assert_eq!(seen.reads(), 2, "a request inside the second is held back");
    data.backdate(Duration::from_secs(2));
    assert!(wait_reads(&mut data, &ctx, &seen, 3));
}

#[test]
fn a_failed_read_keeps_the_last_good_snapshot_and_says_why() {
    let (backend, seen) = Probe::new(false, false);
    let mut data = Data::threaded(backend);
    let ctx = egui::Context::default();
    assert!(wait_for_snapshot(&mut data, &ctx));
    seen.fail.store(true, Ordering::SeqCst);
    data.backdate(Duration::from_secs(2));
    data.want_snapshot();
    assert!(wait_for(&mut data, &ctx, |d| d.error().is_some()));
    assert!(data.error().unwrap().starts_with("Could not read disks:"));
    assert!(data.snapshot().is_some(), "the last good snapshot stays");
    seen.fail.store(false, Ordering::SeqCst);
    data.backdate(Duration::from_secs(2));
    data.want_snapshot();
    assert!(wait_for(&mut data, &ctx, |d| d.error().is_none()));
}

#[test]
fn a_missing_bitlocker_answer_gets_one_follow_up_read_only() {
    let (backend, seen) = Probe::new(false, true);
    let mut data = Data::threaded(backend);
    let ctx = egui::Context::default();
    assert!(wait_for_snapshot(&mut data, &ctx));
    assert_eq!(seen.reads(), 1);
    assert_eq!(data.snapshot().unwrap().host.platform, Platform::Windows);
    data.backdate(Duration::from_secs(7));
    assert!(wait_reads(&mut data, &ctx, &seen, 2));
    thread::sleep(Duration::from_millis(100));
    data.backdate(Duration::from_secs(7));
    frame(&ctx, true, |ctx| data.poll(ctx, false));
    thread::sleep(Duration::from_millis(100));
    assert_eq!(seen.reads(), 2, "no endless follow-ups");
}
