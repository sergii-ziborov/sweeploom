//! Hub tests: the real thread over a fake device source, with a real clock but no egui, no
//! lock and no real vault. One test waits for the 3-second settle in real time.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use sweeploom_devices::DeviceEvent;
use sweeploom_devices::fake::FakeSource;

use super::guard::Config;
use super::guard_tests::{Counting, KEY, backend_with_sink, drive, settings, usb};
use super::hub::{Hub, ListenNeeds};
use super::locker::NoticeLocker;
use super::{DriveId, VaultSignal};

struct Fixture {
    hub: Hub,
    source: FakeSource,
    locker: Arc<NoticeLocker>,
    cleared: Arc<AtomicUsize>,
    repaints: Arc<AtomicUsize>,
}

fn fixture() -> Fixture {
    let source = FakeSource::new();
    let locker = Arc::new(NoticeLocker::default());
    let cleared = Arc::new(AtomicUsize::new(0));
    let repaints = Arc::new(AtomicUsize::new(0));
    let (count, paint) = (Arc::clone(&cleared), Arc::clone(&repaints));
    let cfg = Config {
        settings: settings(),
        drives: vec![drive("d-1", 7)],
        vault_folder: None,
    };
    let for_backend = source.clone();
    let hub = Hub::start_with(
        move |sink| Ok(backend_with_sink(&for_backend, sink)),
        Box::new(Counting(Arc::clone(&locker))),
        Box::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }),
        cfg,
        Arc::new(move || {
            paint.fetch_add(1, Ordering::SeqCst);
        }),
    )
    .unwrap();
    Fixture {
        hub,
        source,
        locker,
        cleared,
        repaints,
    }
}

fn wait_for(what: &str, secs: u64, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    while !done() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_thread_arms_a_plugged_key_and_locks_when_it_is_pulled_with_no_ui_at_all() {
    let f = fixture();
    // The thread has published its first (empty) state: the key now counts as an arrival.
    wait_for("the thread to start", 3, || !f.hub.rows().is_empty());
    let events = f.hub.subscribe();
    f.source.plug(usb(KEY, 7, "KEY"));
    wait_for("the key to be armed", 6, || {
        f.hub.rows().first().is_some_and(|row| row.armed)
    });
    assert!(f.repaints.load(Ordering::SeqCst) > 0, "the GUI was woken");
    let id = DriveId("d-1".into());
    assert_eq!(
        f.hub.simulate_removal(&id).as_deref(),
        Some("Simulation: this PC would lock (signal: drive removal).")
    );
    assert_eq!(f.hub.take_runs().len(), 1, "the auto run was handed out");
    assert_eq!(f.locker.calls(), 0, "a simulation never reaches the locker");

    f.source.unplug(KEY);
    wait_for("the lock", 3, || f.locker.calls() == 1);
    wait_for("the vault clear", 3, || {
        f.cleared.load(Ordering::SeqCst) == 1
    });
    wait_for("the signal", 3, || {
        f.hub.take_vault_events().contains(&VaultSignal::KeyRemoved)
    });
    assert!(
        f.hub
            .take_notices()
            .iter()
            .any(|n| n.contains("would have locked"))
    );
    wait_for("the log", 3, || {
        f.hub.take_log().iter().any(|l| l.contains("would-lock"))
    });
    let seen: Vec<DeviceEvent> = events.try_iter().collect();
    assert!(seen.contains(&DeviceEvent::Arrived(KEY.into())));
    assert!(seen.contains(&DeviceEvent::Removed(KEY.into())));
}

#[test]
fn locking_windows_clears_the_vault_through_the_hub_without_waiting_for_any_frame() {
    let f = fixture();
    f.source.emit(DeviceEvent::SessionLocked);
    wait_for("the vault clear", 3, || {
        f.cleared.load(Ordering::SeqCst) == 1
    });
    wait_for("the signal", 3, || {
        f.hub.take_vault_events().contains(&VaultSignal::OsLocked)
    });
}

#[test]
fn config_changes_and_stop_messages_are_handled_and_dropping_the_hub_joins_the_thread() {
    let f = fixture();
    let mut cfg = Config {
        settings: settings(),
        drives: vec![drive("d-1", 7), drive("d-2", 8)],
        vault_folder: None,
    };
    f.hub.set_config(cfg.clone());
    wait_for("two rows", 3, || f.hub.rows().len() == 2);
    cfg.drives.truncate(1);
    f.hub.set_config(cfg);
    wait_for("one row", 3, || f.hub.rows().len() == 1);
    assert!(f.hub.detail(&DriveId("d-1".into())).is_some());
    assert!(f.hub.detail(&DriveId("d-2".into())).is_none());
    let started = Instant::now();
    drop(f.hub);
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "the thread stops at once"
    );
}

#[test]
fn listening_starts_for_any_of_the_four_reasons_and_for_none_it_stays_off() {
    assert!(!ListenNeeds::default().any());
    let one = |n: ListenNeeds| n.any();
    assert!(one(ListenNeeds {
        drives_configured: true,
        ..Default::default()
    }));
    assert!(one(ListenNeeds {
        vault_lock_on_os_lock: true,
        ..Default::default()
    }));
    assert!(one(ListenNeeds {
        vault_on_removable_volume: true,
        ..Default::default()
    }));
    assert!(one(ListenNeeds {
        subscriber: true,
        ..Default::default()
    }));
}
