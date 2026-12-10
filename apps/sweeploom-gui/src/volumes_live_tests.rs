use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use super::*;

fn volume(free: u64) -> Volumes {
    vec![(PathBuf::from("/data"), 1_000, free)]
}

/// Free space shrinks by 10 on every read.
fn shrinking() -> (Reader, Arc<AtomicUsize>) {
    let reads = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&reads);
    let free = AtomicU64::new(500);
    let reader: Reader = Arc::new(move || {
        seen.fetch_add(1, Ordering::SeqCst);
        volume(free.fetch_sub(10, Ordering::SeqCst))
    });
    (reader, reads)
}

/// Polls until a read finishes. `now` stays fixed, so the abandon rule cannot fire.
fn finish(live: &mut VolumesLive, ctx: &egui::Context, now: Instant) -> Volumes {
    for _ in 0..400 {
        if let Some(done) = live.poll(ctx, Some(VISIBLE_EVERY), now) {
            return done;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the read never finished");
}

fn secs(base: Instant, seconds: u64) -> Instant {
    base + Duration::from_secs(seconds)
}

#[test]
fn free_space_changes_between_reads() {
    let ctx = egui::Context::default();
    let (reader, reads) = shrinking();
    let mut live = VolumesLive::with_reader(reader);
    let t0 = Instant::now();
    assert_eq!(
        live.poll(&ctx, Some(VISIBLE_EVERY), t0),
        None,
        "starts, does not wait"
    );
    assert_eq!(finish(&mut live, &ctx, t0), volume(500));
    assert!(live.updated_at().is_some());
    // Not due again before the interval.
    assert_eq!(live.poll(&ctx, Some(VISIBLE_EVERY), secs(t0, 2)), None);
    assert_eq!(reads.load(Ordering::SeqCst), 1);
    // Due after it, and the value moved.
    assert_eq!(live.poll(&ctx, Some(VISIBLE_EVERY), secs(t0, 5)), None);
    assert_eq!(finish(&mut live, &ctx, secs(t0, 5)), volume(490));
    assert_eq!(reads.load(Ordering::SeqCst), 2);
}

#[test]
fn nothing_starts_without_an_interval() {
    let ctx = egui::Context::default();
    let (reader, reads) = shrinking();
    let mut live = VolumesLive::with_reader(reader);
    live.force();
    for step in 0..3 {
        assert_eq!(live.poll(&ctx, None, secs(Instant::now(), step)), None);
    }
    assert_eq!(reads.load(Ordering::SeqCst), 0);
    // The forced read waits for the next visible poll.
    let t0 = Instant::now();
    live.poll(&ctx, Some(VISIBLE_EVERY), t0);
    assert_eq!(finish(&mut live, &ctx, t0), volume(500));
}

#[test]
fn force_reads_ahead_of_the_interval() {
    let ctx = egui::Context::default();
    let (reader, _) = shrinking();
    let mut live = VolumesLive::with_reader(reader);
    let t0 = Instant::now();
    live.poll(&ctx, Some(VISIBLE_EVERY), t0);
    finish(&mut live, &ctx, t0);
    live.force();
    assert_eq!(live.poll(&ctx, Some(VISIBLE_EVERY), secs(t0, 1)), None);
    assert_eq!(finish(&mut live, &ctx, secs(t0, 1)), volume(490));
}

#[test]
fn inert_never_spawns() {
    let ctx = egui::Context::default();
    let mut live = VolumesLive::inert();
    live.force();
    let t0 = Instant::now();
    for step in 0..4 {
        assert_eq!(
            live.poll(&ctx, Some(VISIBLE_EVERY), secs(t0, step * 10)),
            None
        );
    }
    assert!(live.inflight.is_none() && live.last_start.is_none());
}

#[test]
fn a_slow_read_is_abandoned_and_the_next_one_waits() {
    let ctx = egui::Context::default();
    let calls = Arc::new(AtomicUsize::new(0));
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let (seen, hold) = (Arc::clone(&calls), Arc::clone(&release));
    let reader: Reader = Arc::new(move || {
        seen.fetch_add(1, Ordering::SeqCst);
        let (lock, wake) = &*hold;
        let mut open = lock.lock().unwrap();
        while !*open {
            open = wake.wait(open).unwrap();
        }
        volume(1)
    });
    let mut live = VolumesLive::with_reader(reader);
    let t0 = Instant::now();
    live.poll(&ctx, Some(VISIBLE_EVERY), t0);
    // Still waiting inside the limit: nothing new starts.
    assert_eq!(live.poll(&ctx, Some(VISIBLE_EVERY), secs(t0, 4)), None);
    assert!(live.inflight.is_some());
    // Past the limit: abandoned. The cooldown keeps the next read away.
    assert_eq!(live.poll(&ctx, Some(VISIBLE_EVERY), secs(t0, 6)), None);
    assert!(live.inflight.is_none());
    assert_eq!(live.poll(&ctx, Some(VISIBLE_EVERY), secs(t0, 40)), None);
    assert!(live.inflight.is_none(), "still cooling down");
    // The hung read finishes late; its result is dropped.
    *release.0.lock().unwrap() = true;
    release.1.notify_all();
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(live.poll(&ctx, None, secs(t0, 41)), None);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    // After the cooldown a new read starts and now completes.
    assert_eq!(live.poll(&ctx, Some(VISIBLE_EVERY), secs(t0, 70)), None);
    assert_eq!(finish(&mut live, &ctx, secs(t0, 70)), volume(1));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn a_panicking_reader_cools_down_instead_of_retrying_every_frame() {
    let ctx = egui::Context::default();
    let reader: Reader = Arc::new(|| panic!("drive vanished"));
    let mut live = VolumesLive::with_reader(reader);
    let t0 = Instant::now();
    live.poll(&ctx, Some(VISIBLE_EVERY), t0);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(live.poll(&ctx, Some(VISIBLE_EVERY), secs(t0, 1)), None);
    assert!(live.inflight.is_none());
    assert_eq!(live.poll(&ctx, Some(VISIBLE_EVERY), secs(t0, 10)), None);
    assert!(live.inflight.is_none(), "cooldown holds for a minute");
}

#[test]
fn the_app_takes_new_volumes_only_while_visible() {
    let ctx = egui::Context::default();
    let mut app = crate::app::for_tests();
    app.volumes = volume(900);
    let (reader, reads) = shrinking();
    app.volumes_live = VolumesLive::with_reader(reader);
    app.hidden = true;
    app.poll_volumes(&ctx);
    assert_eq!(
        reads.load(Ordering::SeqCst),
        0,
        "tray deep idle reads nothing"
    );
    app.hidden = false;
    app.poll_volumes(&ctx);
    for _ in 0..400 {
        app.poll_volumes(&ctx);
        if app.volumes == volume(500) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("app.volumes never refreshed: {:?}", app.volumes);
}
