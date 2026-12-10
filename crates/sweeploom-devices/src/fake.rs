//! A scripted source of device events and volume identities, for tests of the callers
//! (the guard thread, the drive worker, the UI). Nothing here touches a device or locks anything.

use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::{DeviceEvent, Ident};

type Sink = Box<dyn Fn(DeviceEvent) + Send + Sync>;
type Shared = Arc<dyn Fn(DeviceEvent) + Send + Sync>;

#[derive(Default)]
struct State {
    volumes: BTreeMap<String, Ident>,
    sinks: Vec<(u64, Shared)>,
    next_sink: u64,
    script: Vec<DeviceEvent>,
    cursor: usize,
    watched: Vec<String>,
    emitted: Vec<DeviceEvent>,
}

/// Shared scripted source. Clones share the same state.
#[derive(Clone, Default)]
pub struct FakeSource {
    state: Arc<Mutex<State>>,
}

fn lock(state: &Arc<Mutex<State>>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

impl FakeSource {
    /// An empty source: no volumes, no script.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A volume that is present now. No event is sent.
    pub fn add_volume(&self, ident: Ident) {
        lock(&self.state)
            .volumes
            .insert(ident.guid_path.clone(), ident);
    }

    /// Remove a volume silently.
    pub fn remove_volume(&self, guid: &str) {
        lock(&self.state).volumes.remove(guid);
    }

    /// Like `crate::identify`, over the scripted volumes.
    pub fn identify(&self, guid: &str) -> io::Result<Ident> {
        lock(&self.state)
            .volumes
            .get(guid)
            .cloned()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no such volume"))
    }

    /// Like `crate::present_volumes`.
    #[must_use]
    pub fn present_volumes(&self) -> Vec<String> {
        lock(&self.state).volumes.keys().cloned().collect()
    }

    /// Register a sink, like `Watcher::start`. Events stop when the watcher drops.
    #[must_use]
    pub fn start(&self, sink: Sink) -> FakeWatcher {
        let mut state = lock(&self.state);
        let id = state.next_sink;
        state.next_sink += 1;
        state.sinks.push((id, Arc::from(sink)));
        FakeWatcher {
            source: self.clone(),
            id,
        }
    }

    /// Send `event` to every registered sink now.
    pub fn emit(&self, event: DeviceEvent) {
        // Sinks run without the lock held, so a sink may call back into the source.
        let sinks: Vec<Shared> = {
            let mut state = lock(&self.state);
            state.emitted.push(event.clone());
            state
                .sinks
                .iter()
                .map(|(_, sink)| Arc::clone(sink))
                .collect()
        };
        for sink in sinks {
            sink(event.clone());
        }
    }

    /// Add the volume, then send `Arrived`.
    pub fn plug(&self, ident: Ident) {
        let guid = ident.guid_path.clone();
        self.add_volume(ident);
        self.emit(DeviceEvent::Arrived(guid));
    }

    /// Send `QueryRemove`, remove the volume, then send `Removed`.
    pub fn unplug(&self, guid: &str) {
        self.emit(DeviceEvent::QueryRemove(guid.to_owned()));
        self.remove_volume(guid);
        self.emit(DeviceEvent::Removed(guid.to_owned()));
    }

    /// Queue events for [`step`](Self::step) and [`run_script`](Self::run_script).
    pub fn script(&self, events: Vec<DeviceEvent>) {
        let mut state = lock(&self.state);
        state.script = events;
        state.cursor = 0;
    }

    /// Send the next scripted event. False when the script is finished.
    pub fn step(&self) -> bool {
        let next = {
            let mut state = lock(&self.state);
            let event = state.script.get(state.cursor).cloned();
            state.cursor += usize::from(event.is_some());
            event
        };
        next.map(|event| self.emit(event)).is_some()
    }

    /// Send every remaining scripted event.
    pub fn run_script(&self) {
        while self.step() {}
    }

    /// The guids of the last `FakeWatcher::watch_handles` call.
    #[must_use]
    pub fn watched(&self) -> Vec<String> {
        lock(&self.state).watched.clone()
    }

    /// Every event sent so far, in order.
    #[must_use]
    pub fn emitted(&self) -> Vec<DeviceEvent> {
        lock(&self.state).emitted.clone()
    }
}

/// A registration made by [`FakeSource::start`].
pub struct FakeWatcher {
    source: FakeSource,
    id: u64,
}

impl FakeWatcher {
    /// Like `Watcher::watch_handles`.
    pub fn watch_handles(&self, guids: Vec<String>) {
        lock(&self.source.state).watched = guids;
    }
}

impl Drop for FakeWatcher {
    fn drop(&mut self) {
        lock(&self.source.state)
            .sinks
            .retain(|(id, _)| *id != self.id);
    }
}

/// A removable exFAT stick with a serial, for tests.
#[must_use]
pub fn stick(guid: &str, serial: u32, label: &str) -> Ident {
    Ident {
        guid_path: guid.to_owned(),
        serial: Some(serial),
        fs: "exFAT".to_owned(),
        label: label.to_owned(),
        size: 64_021_856_256,
        mounts: vec!["E:\\".into()],
        removable_media: true,
        locked: false,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    const KEY: &str = "\\\\?\\Volume{11111111-2222-3333-4444-555555555555}\\";

    fn collector() -> (Arc<Mutex<Vec<DeviceEvent>>>, Sink) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let write = Arc::clone(&seen);
        let sink: Sink = Box::new(move |event| write.lock().unwrap().push(event));
        (seen, sink)
    }

    #[test]
    fn plugging_and_unplugging_sends_the_windows_sequence() {
        let source = FakeSource::new();
        let (seen, sink) = collector();
        let _watcher = source.start(sink);
        source.plug(stick(KEY, 7, "KEY"));
        assert_eq!(source.identify(KEY).unwrap().label, "KEY");
        assert_eq!(source.present_volumes(), vec![KEY.to_owned()]);
        source.unplug(KEY);
        assert_eq!(
            source.identify(KEY).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                DeviceEvent::Arrived(KEY.into()),
                DeviceEvent::QueryRemove(KEY.into()),
                DeviceEvent::Removed(KEY.into()),
            ]
        );
    }

    #[test]
    fn a_script_plays_step_by_step_and_a_dropped_watcher_hears_nothing() {
        let source = FakeSource::new();
        let count = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&count);
        let watcher = source.start(Box::new(move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
        }));
        source.script(vec![
            DeviceEvent::SessionLocked,
            DeviceEvent::Suspend,
            DeviceEvent::Resume,
        ]);
        assert!(source.step());
        assert_eq!(count.load(Ordering::SeqCst), 1);
        drop(watcher);
        source.run_script();
        assert_eq!(count.load(Ordering::SeqCst), 1, "no sink is left");
        assert!(!source.step(), "the script is finished");
        assert_eq!(source.emitted().len(), 3, "events are still recorded");
    }

    #[test]
    fn watched_handles_are_remembered_and_clones_share_state() {
        let source = FakeSource::new();
        let watcher = source.start(Box::new(|_| {}));
        watcher.watch_handles(vec![KEY.to_owned()]);
        let twin = source.clone();
        assert_eq!(twin.watched(), vec![KEY.to_owned()]);
        twin.add_volume(stick(KEY, 1, "A"));
        assert_eq!(source.present_volumes().len(), 1);
    }
}
