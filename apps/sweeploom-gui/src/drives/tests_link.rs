//! The guard thread wired into the page, over a fake device source: no real device, no real lock,
//! no real vault. One test waits for the 3-second settle of a plugged drive in real time.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use sweeploom_devices::DeviceEvent;
use sweeploom_devices::fake::FakeSource;

use super::guard_tests::{Counting, KEY, backend_with_sink, usb};
use super::hub::Hub;
use super::link::{self, Link};
use super::locker::NoticeLocker;
use super::tests_sync::live_drives;
use super::{DriveId, Drives, RowState, VaultSignal};
use crate::prefs::Prefs;

const SERIAL: u32 = 2_050_824_688;

struct Rig {
    drives: Drives,
    source: FakeSource,
    ctx: eframe::egui::Context,
    prefs: Prefs,
    cleared: Arc<AtomicUsize>,
}

fn rig() -> Rig {
    let mut drives = live_drives();
    drives.hub.clear();
    drives.guids.clear();
    let prefs = Prefs::default();
    let source = FakeSource::new();
    let cleared = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&cleared);
    let for_backend = source.clone();
    let hub = Hub::start_with(
        move |sink| Ok(backend_with_sink(&for_backend, sink)),
        Box::new(Counting(Arc::new(NoticeLocker::default()))),
        Box::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }),
        link::config_of(&drives, &prefs),
        Arc::new(|| {}),
    )
    .unwrap();
    drives.link = Link::with_hub(hub);
    Rig {
        drives,
        source,
        ctx: eframe::egui::Context::default(),
        prefs,
        cleared,
    }
}

impl Rig {
    fn until(&mut self, what: &str, secs: u64, mut done: impl FnMut(&mut Drives) -> bool) {
        let end = Instant::now() + Duration::from_secs(secs);
        loop {
            self.drives.frame(&self.ctx, &self.prefs);
            if done(&mut self.drives) {
                return;
            }
            assert!(Instant::now() < end, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[test]
fn locking_windows_reaches_the_page_as_a_vault_signal_and_the_locked_flag() {
    let mut rig = rig();
    rig.until("the first rows", 3, |d| !d.hub.is_empty());
    rig.source.emit(DeviceEvent::SessionLocked);
    let mut seen = Vec::new();
    rig.until("the signal", 3, |d| {
        seen.extend(d.take_vault_events());
        seen.contains(&VaultSignal::OsLocked)
    });
    assert!(rig.drives.windows_locked);
    assert_eq!(rig.cleared.load(Ordering::SeqCst), 1);
    rig.source.emit(DeviceEvent::SessionUnlocked);
    rig.until("the unlock", 3, |d| !d.windows_locked);
}

#[test]
fn a_plugged_drive_shows_up_and_sync_now_goes_through_the_guard_to_the_worker_and_back() {
    let mut rig = rig();
    rig.until("the first rows", 3, |d| !d.hub.is_empty());
    rig.source.plug(usb(KEY, SERIAL, "BACKUP-64"));
    rig.until("the drive to settle", 8, |d| {
        d.rows().first().is_some_and(|row| row.present) && d.guids.contains_key("d-backup")
    });
    assert_eq!(
        rig.drives.guids.get("d-backup").map(String::as_str),
        Some(KEY),
        "the guard's GUID path is remembered for the worker"
    );
    rig.drives.sync_now(Some(&DriveId("d-backup".into())));
    // The fake volume has no folders: the run fails in words and the guard hears about it.
    rig.until("the run to fail", 20, |d| {
        d.notes.get("d-backup").is_some_and(|n| n.failed.is_some())
            && !d.worker.is_busy()
            && d.hub
                .first()
                .is_some_and(|row| row.state == RowState::Failed)
    });
    assert!(!rig.drives.worker.is_busy());
}

#[test]
fn a_subscriber_gets_the_device_events_of_the_one_watcher() {
    let mut rig = rig();
    let events = rig.drives.subscribe();
    rig.until("the first rows", 3, |d| !d.hub.is_empty());
    rig.source.emit(DeviceEvent::Suspend);
    let end = Instant::now() + Duration::from_secs(3);
    let mut got = Vec::new();
    while !got.contains(&DeviceEvent::Suspend) {
        assert!(Instant::now() < end, "no event arrived: {got:?}");
        rig.until("a frame", 1, |_| true);
        got.extend(events.try_iter());
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn an_inert_page_never_starts_a_hub_and_its_subscriber_never_hears_anything() {
    let mut drives = Drives::inert();
    let events = drives.subscribe();
    drives.frame(&eframe::egui::Context::default(), &Prefs::default());
    assert!(!drives.link.active());
    assert!(events.try_recv().is_err());
}
