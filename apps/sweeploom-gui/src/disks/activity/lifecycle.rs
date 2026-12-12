//! Starting, feeding and stopping the recorder, once a frame and at exit.

use std::collections::HashSet;
use std::time::{Duration, Instant, SystemTime};

use eframe::egui;
use sweeploom_disks::Platform;
use sweeploom_disks::activity::counter_source;

use super::recorder::{Core, State};
use super::store::Store;
use super::thread::Handle;
use super::{Activity, volumes};
use crate::app::SweepLoomApp;
use crate::metrics_gate::{Level, Who};

/// Volume points are written at most this often (and at exit).
const SAVE_VOLUMES_EVERY: Duration = Duration::from_secs(600);

/// Start the recorder thread. The metrics folder is pruned and its lock taken first; a folder that
/// another SweepLoom holds, or cannot be made, means history in memory only.
pub(super) fn start(app: &mut SweepLoomApp, ctx: &egui::Context) {
    let platform = crate::disks::platform();
    let pids: HashSet<u32> = app
        .snapshot
        .iter()
        .flat_map(|set| set.processes.iter().map(|p| p.pid))
        .collect();
    // Without a process list nothing can be said about the holder of a lock: assume it lives.
    let alive = |pid: u32| pids.is_empty() || pids.contains(&pid);
    let store = Store::open(
        app.locations.app_data.join("metrics"),
        std::process::id(),
        &alive,
    );
    store.prune(SystemTime::now());
    let core = Core::new(
        counter_source(platform),
        Some(sweeploom_disks::backend(platform)),
        store.clone(),
        platform == Platform::Windows,
    );
    let act = &mut app.disks.activity;
    act.handle = Some(Handle::spawn(core, app.gate.clone(), ctx.clone()));
    act.store = Some(store);
    act.started = true;
}

/// Once a frame: start the recorder on the first call, copy what it has, keep the gate at Live for a
/// caller that asked for fast reads, and write volume points now and then.
pub(super) fn tick(app: &mut SweepLoomApp, ctx: &egui::Context) {
    if !app.disks.activity.inert && !app.disks.activity.started {
        start(app, ctx);
    }
    let act = &mut app.disks.activity;
    sync(act);
    if act.fast_wanted() {
        app.gate.want(Who::Disks, Level::Live);
    }
    let act = &mut app.disks.activity;
    if let Some(store) = &act.store
        && act
            .volumes_saved
            .is_none_or(|at| at.elapsed() >= SAVE_VOLUMES_EVERY)
    {
        act.volumes_saved = Some(Instant::now());
        volumes::save(&mut act.volumes, store);
    }
}

/// Copy the recorder's rings when they changed, and notice a thread that died.
pub(super) fn sync(act: &mut Activity) {
    let Some(handle) = &act.handle else { return };
    if let Some(shared) = handle.newer(act.seen) {
        act.seen = shared.version;
        act.series = shared.series;
        act.status = shared.state;
        act.memory_only = shared.memory_only;
    } else if handle.finished() && !matches!(act.status, State::Failed(_)) {
        act.status = State::Failed("The disk counter reader stopped.".into());
    }
}

/// Stop the thread (it saves first) and write the volumes; release the lock.
pub(super) fn stop(act: &mut Activity) {
    if let Some(mut handle) = act.handle.take() {
        handle.stop();
    }
    if let Some(store) = &act.store {
        volumes::save(&mut act.volumes, store);
        store.release();
    }
    act.store = None;
    act.started = false;
}

/// Run the recorder again after a failure: the next `tick` starts a fresh thread.
pub(super) fn retry(act: &mut Activity) {
    stop(act);
    act.status = State::Running;
    act.seen = 0;
}
