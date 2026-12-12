//! The recorder with files and a thread: identity moves a ring, a stored ring wins, rings are written
//! only when they changed, a second instance writes nothing, a panic is caught, and no file holds a
//! process name or a path.

use std::fs;
use std::time::Duration;

use eframe::egui;
use sweeploom_disks::activity::fake::{FakeCounters, fake_history};
use sweeploom_disks::fake::FakeBackend;

use super::super::tests::scratch;
use super::super::thread::Handle;
use super::tests::{NOW, Panics, core, run};
use super::*;
use crate::metrics_gate::Gate;

#[test]
fn identity_moves_the_ring_to_the_disks_unique_id_and_removes_the_old_files() {
    let dir = scratch("rec-rekey");
    let store = Store::open(dir.clone(), 1, &|_| false);
    let mut core = core(Box::new(FakeCounters::new()), false, store.clone());
    run(&mut core, 5);
    core.save();
    let before = core.series()[0].minute.len();
    let old = sweeploom_history::ringfile::series_file(&dir, "disk", "local:disk0", 1);
    assert!(old.exists());
    core.backend = Some(Box::new(FakeBackend::new()));
    core.forget_identity();
    core.step(NOW + 5);
    core.save();
    let series = core.series();
    let unique = &fake_history()[0].0;
    assert_eq!(&series[0].key, unique);
    assert_eq!(
        series[0].minute.len(),
        before,
        "the points moved with the ring"
    );
    assert!(!old.exists(), "the old file is gone");
    assert!(sweeploom_history::ringfile::series_file(&dir, "disk", unique, 1).exists());
    assert_eq!(series[0].info.number, Some(0));
    store.release();
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_ring_already_stored_under_the_new_key_wins() {
    let dir = scratch("rec-stored");
    let store = Store::open(dir.clone(), 1, &|_| false);
    let (key, history) = fake_history().remove(0);
    store.save_disk(&key, &history).unwrap();
    let mut core = core(Box::new(FakeCounters::new()), true, store.clone());
    run(&mut core, 3);
    let hours = core.series()[0].hour.len();
    assert!(
        hours > 600,
        "28 days of hours from the file, not one: {hours}"
    );
    store.release();
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn unchanged_rings_are_not_rewritten() {
    let dir = scratch("rec-save");
    let store = Store::open(dir.clone(), 1, &|_| false);
    let mut core = core(Box::new(FakeCounters::new()), false, store.clone());
    run(&mut core, 4);
    core.save();
    let written = core.writes;
    assert_eq!(written, 4, "two disks, two rings each");
    core.save();
    assert_eq!(core.writes, written, "nothing changed");
    core.step(NOW + 4);
    core.save();
    assert!(core.writes > written);
    store.release();
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_memory_only_recorder_writes_no_file() {
    let dir = scratch("rec-memory");
    let first = Store::open(dir.clone(), 1, &|_| true);
    let second = Store::open(dir.clone(), 2, &|pid| pid == 1);
    assert!(second.is_memory_only());
    let mut core = core(Box::new(FakeCounters::new()), true, second);
    run(&mut core, 4);
    core.save();
    assert_eq!(core.writes, 0);
    assert!(core.memory_only());
    assert!(
        fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .all(|e| e.file_name() == ".lock")
    );
    first.release();
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_panic_on_the_thread_becomes_a_failed_state_and_stop_ends_it() {
    let gate = Gate::new();
    let core = core(Box::new(Panics), false, Store::memory(scratch("rec-panic")));
    let mut handle = Handle::spawn(core, gate.clone(), egui::Context::default());
    let mut failed = false;
    for _ in 0..200 {
        if let Some(shared) = handle.newer(0)
            && matches!(shared.state, State::Failed(_))
        {
            failed = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    handle.stop();
    assert!(failed && handle.finished());
    // A live one: it publishes, then stops on request and saves.
    let live = Core::new(
        Box::new(FakeCounters::new()),
        None,
        Store::memory(scratch("rec-run")),
        false,
    );
    let mut handle = Handle::spawn(live, gate.clone(), egui::Context::default());
    for _ in 0..200 {
        if handle.newer(0).is_some_and(|s| !s.series.is_empty()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(handle.newer(0).is_some_and(|s| s.series.len() == 2));
    gate.stop();
    handle.stop();
    assert!(handle.finished());
}

#[test]
fn no_process_name_and_no_path_reaches_any_file() {
    let dir = scratch("rec-privacy");
    let store = Store::open(dir.clone(), 1, &|_| false);
    let mut core = core(Box::new(FakeCounters::new()), true, store.clone());
    run(&mut core, 8);
    core.save();
    let mut seen = 0;
    for entry in fs::read_dir(&dir).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        assert!(
            name == ".lock" || (name.starts_with("disk-") && name.ends_with(".ring")),
            "{name}"
        );
        let bytes = fs::read(entry.path()).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        for word in [
            ".exe", "cargo", "MsMpEng", "svchost", "chrome", "Users", "AppData",
        ] {
            assert!(!text.contains(word), "{name} contains {word}");
        }
        seen += 1;
    }
    assert!(seen >= 5, "the lock and four rings: {seen}");
    store.release();
    fs::remove_dir_all(dir).unwrap();
}
