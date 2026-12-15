//! Guard tests: a fake device source, a fake clock, no egui, no real lock, no real vault.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sweeploom_devices::fake::{FakeSource, FakeWatcher, stick};
use sweeploom_devices::{DeviceEvent, Ident};

use super::backend::Sink;
use super::guard::{Backend, Config, Guard, Out};
use super::locker::{Locker, NoticeLocker};
use super::state::{KeyDrive, Settings};
use super::{DriveId, RowState, VaultSignal};

pub(super) const KEY: &str = "\\\\?\\Volume{11111111-2222-3333-4444-555555555555}\\";
pub(super) const OTHER: &str = "\\\\?\\Volume{aaaaaaaa-2222-3333-4444-555555555555}\\";
pub(super) const MARKER: &str = "5f2c41d0-7a6b-4e81-9a3d-0123456789ab";

struct FakeBackend {
    source: FakeSource,
    watcher: FakeWatcher,
    markers: Arc<Mutex<HashMap<String, String>>>,
    folders: Arc<Mutex<HashMap<PathBuf, String>>>,
}

impl Backend for FakeBackend {
    fn identify(&self, guid: &str) -> io::Result<Ident> {
        self.source.identify(guid)
    }
    fn marker(&self, guid: &str) -> Option<String> {
        self.markers.lock().unwrap().get(guid).cloned()
    }
    fn present(&self) -> Vec<String> {
        self.source.present_volumes()
    }
    fn guid_of(&self, path: &Path) -> Option<String> {
        self.folders.lock().unwrap().get(path).cloned()
    }
    fn watch_handles(&self, guids: Vec<String>) {
        self.watcher.watch_handles(guids);
    }
}

pub(super) struct Counting(pub(super) Arc<NoticeLocker>);

impl Locker for Counting {
    fn lock(&self) -> io::Result<()> {
        self.0.lock()
    }
}

/// A USB stick: removed together with its device, so it reports no removable medium.
pub(super) fn usb(guid: &str, serial: u32, label: &str) -> Ident {
    Ident {
        removable_media: false,
        ..stick(guid, serial, label)
    }
}

pub(super) fn drive(id: &str, serial: u32) -> KeyDrive {
    KeyDrive {
        id: DriveId(id.into()),
        name: format!("Drive {id}"),
        serial,
        serial_history: Vec::new(),
        marker: MARKER.into(),
        fs: "exFAT".into(),
        size: 64_021_856_256,
        serial_only: false,
        auto_start: true,
        lock_on_removal: true,
        lock_vault: true,
        has_jobs: true,
    }
}

pub(super) fn settings() -> Settings {
    Settings {
        master: true,
        test_mode: false,
        skip_safe_remove: false,
        auto_start: true,
        vault_on_os_lock: true,
    }
}

pub(super) struct Rig {
    pub guard: Guard,
    pub source: FakeSource,
    pub locker: Arc<NoticeLocker>,
    pub cleared: Arc<AtomicUsize>,
    pub markers: Arc<Mutex<HashMap<String, String>>>,
    pub folders: Arc<Mutex<HashMap<PathBuf, String>>>,
    pub t0: Instant,
}

impl Rig {
    pub(super) fn at(&self, secs: u64) -> Instant {
        self.t0 + Duration::from_secs(secs)
    }

    pub(super) fn feed(&mut self, event: DeviceEvent, secs: u64) {
        let at = self.at(secs);
        self.guard.event(event, at);
    }

    pub(super) fn tick(&mut self, secs: u64) {
        let at = self.at(secs);
        self.guard.timer(at);
    }

    /// A volume appears: put it in the source and send `Arrived` at `secs`.
    pub(super) fn plug(&mut self, ident: Ident, secs: u64) {
        let guid = ident.guid_path.clone();
        self.source.add_volume(ident);
        self.feed(DeviceEvent::Arrived(guid), secs);
    }

    pub(super) fn armed(&self, index: usize) -> bool {
        self.guard.snapshot().0[index].armed
    }

    pub(super) fn state(&self, index: usize) -> RowState {
        self.guard.snapshot().0[index].state.clone()
    }

    pub(super) fn runs(outs: &[Out]) -> usize {
        outs.iter().filter(|o| matches!(o, Out::Run(_))).count()
    }
}

/// A guard over a fake source. `present` volumes exist when it starts.
pub(super) fn rig(drives: Vec<KeyDrive>, settings: Settings, present: Vec<Ident>) -> Rig {
    let source = FakeSource::new();
    for ident in present {
        source.add_volume(ident);
    }
    let markers = Arc::new(Mutex::new(HashMap::new()));
    markers
        .lock()
        .unwrap()
        .insert(KEY.to_owned(), MARKER.to_owned());
    let folders = Arc::new(Mutex::new(HashMap::new()));
    let backend = FakeBackend {
        source: source.clone(),
        watcher: source.start(Box::new(|_| {})),
        markers: Arc::clone(&markers),
        folders: Arc::clone(&folders),
    };
    let locker = Arc::new(NoticeLocker::default());
    let cleared = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&cleared);
    let clear = Box::new(move || {
        count.fetch_add(1, Ordering::SeqCst);
        Ok(())
    });
    let cfg = Config {
        settings,
        drives,
        vault_folder: None,
    };
    let t0 = Instant::now();
    let guard = Guard::new(
        Box::new(backend),
        Box::new(Counting(Arc::clone(&locker))),
        clear,
        cfg,
        t0,
    );
    Rig {
        guard,
        source,
        locker,
        cleared,
        markers,
        folders,
        t0,
    }
}

/// A rig with one armed key drive that arrived at 0 s and settled at 3 s.
pub(super) fn armed_rig() -> Rig {
    let mut rig = rig(vec![drive("d-1", 7)], settings(), Vec::new());
    rig.plug(usb(KEY, 7, "KEY"), 0);
    rig.tick(3);
    rig
}

#[test]
fn an_arrival_while_hidden_is_identified_and_armed_within_4_seconds_with_no_repaint() {
    let mut rig = rig(vec![drive("d-1", 7)], settings(), Vec::new());
    rig.plug(usb(KEY, 7, "KEY"), 0);
    assert!(!rig.armed(0), "still settling");
    assert_eq!(rig.guard.next_deadline(rig.at(0)), Some(rig.at(3)));
    rig.tick(1);
    assert!(!rig.armed(0));
    rig.tick(3);
    assert!(rig.armed(0) && rig.source.watched() == vec![KEY.to_owned()]);
    assert_eq!(
        rig.guard.next_deadline(rig.at(3)),
        None,
        "nothing is polled afterwards"
    );
}

#[test]
fn a_removal_reported_by_all_three_paths_locks_once_and_clears_the_vault_once() {
    let mut rig = armed_rig();
    rig.guard.drain();
    rig.feed(DeviceEvent::Removed(KEY.into()), 10);
    rig.feed(DeviceEvent::MediaRemoved(KEY.into()), 10);
    rig.feed(DeviceEvent::Removed(KEY.into()), 11);
    assert_eq!(rig.locker.calls(), 1);
    assert_eq!(rig.cleared.load(Ordering::SeqCst), 1);
    let outs = rig.guard.drain();
    let keys = outs
        .iter()
        .filter(|o| **o == Out::Vault(VaultSignal::KeyRemoved))
        .count();
    assert_eq!(keys, 1);
    assert_eq!(rig.state(0), RowState::Absent);
    assert!(!rig.armed(0) && rig.source.watched().is_empty());
}

#[test]
fn the_session_files_are_gone_before_the_gui_hears_about_the_removal() {
    let dir = std::env::temp_dir().join(format!("sl-guard-session-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let session = dir.join("vault-session.json");
    std::fs::write(&session, "{}").unwrap();
    let layout = sweeploom_vault::Layout { root: dir.clone() };
    let mut rig = armed_rig();
    rig.guard = {
        let backend = second_backend(&rig);
        let cfg = rig.guard.cfg.clone();
        let clear = Box::new(move || layout.clear_session().map_err(io::Error::other));
        Guard::new(
            backend,
            Box::new(Counting(Arc::clone(&rig.locker))),
            clear,
            cfg,
            rig.t0,
        )
    };
    rig.tick(3);
    rig.guard.drain();
    rig.feed(DeviceEvent::Removed(KEY.into()), 10);
    let outs = rig.guard.drain();
    assert!(outs.contains(&Out::Vault(VaultSignal::KeyRemoved)));
    assert!(
        !session.exists(),
        "the file is deleted by the time the signal is out"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A backend over the fake source whose events go to sink (what the hub wires up).
pub(super) fn backend_with_sink(rig_source: &FakeSource, sink: Sink) -> Box<dyn Backend> {
    Box::new(FakeBackend {
        source: rig_source.clone(),
        watcher: rig_source.start(sink),
        markers: Arc::new(Mutex::new(HashMap::from([(
            KEY.to_owned(),
            MARKER.to_owned(),
        )]))),
        folders: Arc::default(),
    })
}

/// A second backend over the same fake source (for a rebuilt guard).
pub(super) fn second_backend(rig: &Rig) -> Box<dyn Backend> {
    Box::new(FakeBackend {
        source: rig.source.clone(),
        watcher: rig.source.start(Box::new(|_| {})),
        markers: Arc::clone(&rig.markers),
        folders: Arc::clone(&rig.folders),
    })
}

pub(super) fn rig_with(settings: Settings) -> Rig {
    rig(vec![drive("d-1", 7)], settings, Vec::new())
}
