//! Overview metric modals: CPU, memory, disk, network, GPU and idle sessions. Frozen API
//! (Add-on M0). Package O fills in the bodies; the shapes below do not change.
//!
//! Every Overview tile opens its own modal with internal tabs, never a jump to Sessions:
//!
//! | Modal | Tabs |
//! |---|---|
//! | CPU | Overview, Cores, Details (load split, clock and throttling, topology and caches), Apps |
//! | Memory | Overview, Composition (modified, standby, free, zeroed, compressed, reserved, commit, pools, page files, faults), Apps, Hardware (slots, speed) |
//! | Disk | Volumes, Activity, Locations, Reclaim |
//! | Network | Overview, Adapters (type, speed, addresses, gateway, DNS, Wi-Fi), Apps |
//! | GPU | Overview, Engines (per engine type and adapter), Apps (engines and memory per process) |
//! | Idle sessions | none |
//!
//! The sampler thread starts on the first `tick` of a real app (never in tests or shots); every row
//! opens the Inspector over the modal; only the trailing table of a tab scrolls.

use eframe::egui;
use sweeploom_hostperf::{HostStatic, IfDetail, ProcMem, Reading};
use sweeploom_process::ProcessSnapshotSet;

use crate::app::SweepLoomApp;
use crate::nav::Nav;

#[cfg(debug_assertions)]
pub(crate) use fake::{inject_fake, inject_fake_gpu_problems};
pub(crate) use kinds::{Focus, Range, Tab, Vital};

mod bodies;
mod cpu;
mod cpu_apps;
mod cpu_cores;
mod cpu_details;
pub(crate) mod disk;
mod disk_activity;
#[cfg(any(test, debug_assertions))]
mod fake;
mod frame;
mod gpu;
mod gpu_apps;
mod gpu_devices;
mod gpu_facts;
mod gpu_head;
mod gpu_issues;
pub(crate) mod gpu_pick;
pub(crate) mod gpu_tone;
mod history;
pub(crate) mod idle;
mod legend;
// Frozen (M0): Vital::ALL and Focus::Process serve tests and callers outside package O.
#[allow(dead_code)]
mod kinds;
mod kit;
mod kit_facts;
mod memory;
mod memory_apps;
mod memory_hw;
mod memory_parts;
mod names;
pub(crate) mod network;
mod network_adapters;
mod network_apps;
mod npu;
pub(crate) mod places;
mod reclaim;
mod rows;
mod sampler;
mod sampler_gpu;
mod state;
mod store;
pub(crate) mod workload;

/// The open modal.
#[derive(Clone, Debug)]
struct Open {
    vital: Vital,
    tab: Tab,
    focus: Focus,
    from: Option<egui::Id>,
    on: Nav,
}

/// The latest reading and what is derived from it, for tiles and modals.
#[derive(Clone, Debug, Default)]
pub(crate) struct HostNow {
    /// The raw reading.
    pub reading: Reading,
    /// Bytes per second received over all interfaces.
    pub rx_bps: f64,
    /// Bytes per second sent over all interfaces.
    pub tx_bps: f64,
    /// Last 60 points of rx + tx, for the Network tile.
    pub net_spark: Vec<f32>,
    /// Last 60 points of GPU load, for the GPU tile.
    pub gpu_spark: Vec<f32>,
    /// Last 60 points of CPU load.
    pub cpu_spark: Vec<f32>,
    /// Last 60 points of memory in use, percent.
    pub mem_spark: Vec<f32>,
    /// Model, topology, caches and RAM hardware.
    pub info: HostStatic,
    /// Adapter details (refreshed about every 5 seconds).
    pub adapters: Vec<IfDetail>,
    /// Memory of the processes the modal lists.
    pub proc_mem: Vec<ProcMem>,
}

/// State of the metric modals. Nothing starts until the first `tick` of a real app.
pub(crate) struct Vitals {
    open: Option<Open>,
    latest: Option<HostNow>,
    gpu_present: bool,
    /// An NPU was in a reading (sticky, so its tab does not come and go).
    npu_seen: bool,
    /// Tests and shots: never start a thread.
    inert: bool,
    sampler: Option<sampler::Handle>,
    seen: u64,
    rings: history::Rings,
    extra: sampler::Extra,
    view: state::View,
    pids: Vec<u32>,
    /// Where the round-robin read of the other processes goes on (see `take_sample`).
    sweep: usize,
    compressed: Option<u64>,
    /// Disk › Activity asked the disk recorder for fast samples.
    fast: bool,
}

impl Vitals {
    /// Nothing started; the sampler starts on the first tick (package O).
    pub(crate) fn new() -> Self {
        Self {
            open: None,
            latest: None,
            gpu_present: false,
            npu_seen: false,
            inert: false,
            sampler: None,
            seen: 0,
            rings: history::Rings::default(),
            extra: sampler::Extra::default(),
            view: state::View::default(),
            pids: Vec::new(),
            sweep: 0,
            compressed: None,
            fast: false,
        }
    }

    /// Open a modal. `tab` defaults to the first tab of the vital. `on` is the screen it was opened
    /// from: the modal closes when `app.nav` moves away from it.
    pub(crate) fn open(
        &mut self,
        vital: Vital,
        tab: Option<Tab>,
        focus: Focus,
        from: Option<egui::Id>,
        on: Nav,
    ) {
        let tab = tab
            .filter(|tab| vital.tabs_on(self.npu_present()).contains(tab))
            .unwrap_or(vital.first_tab());
        self.view = state::View::opened(&focus, self.view.range);
        self.open = Some(Open {
            vital,
            tab,
            focus,
            from,
            on,
        });
    }

    /// Close the modal.
    pub(crate) fn close(&mut self) {
        self.open = None;
    }

    /// A modal is open.
    pub(crate) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Process samples must keep running while a modal is open.
    pub(crate) fn wants_live(&self) -> bool {
        self.is_open()
    }

    /// Feed one process sample (the Apps tabs and the per-session loads read it).
    pub(crate) fn on_sample(&mut self, snapshot: &ProcessSnapshotSet) {
        self.take_sample(snapshot);
    }

    /// The latest host reading, for tiles.
    pub(crate) fn latest(&self) -> Option<&HostNow> {
        self.latest.as_ref()
    }

    /// The machine has GPU counters.
    pub(crate) fn gpu_present(&self) -> bool {
        self.gpu_present
    }

    /// The machine has an NPU (it has been in a reading).
    pub(crate) fn npu_present(&self) -> bool {
        self.npu_seen
    }

    /// Remember an NPU in the latest reading.
    fn note_npu(&mut self) {
        self.npu_seen |= self
            .latest
            .as_ref()
            .is_some_and(|n| n.reading.gpu.as_ref().is_some_and(|g| g.npu.is_some()));
    }

    /// Last 60 loads of one graphics adapter.
    pub(crate) fn gpu_line(&self, luid: &str) -> Option<&std::collections::VecDeque<f32>> {
        self.extra.adapters.get(luid)
    }

    /// Last 60 loads of the NPU.
    pub(crate) fn npu_line(&self) -> Option<&std::collections::VecDeque<f32>> {
        Some(&self.extra.npu).filter(|line| !line.is_empty())
    }

    /// Which modal and tab are open.
    pub(crate) fn current(&self) -> Option<(Vital, Tab)> {
        self.open.as_ref().map(|open| (open.vital, open.tab))
    }

    /// Switch tab inside the open modal.
    pub(crate) fn set_tab(&mut self, tab: Tab) {
        let npu = self.npu_present();
        if let Some(open) = &mut self.open
            && open.vital.tabs_on(npu).contains(&tab)
            && open.tab != tab
        {
            open.tab = tab;
            state::tab_changed(&mut self.view, tab);
        }
    }

    /// What the modal was opened to highlight.
    pub(crate) fn focus(&self) -> Option<&Focus> {
        self.open.as_ref().map(|open| &open.focus)
    }

    /// Save history to disk and end the sampler (exit).
    pub(crate) fn flush(&mut self) {
        if let Some(handle) = &mut self.sampler {
            handle.flush();
        }
    }

    /// True while a sampler thread exists (the layout tests assert none started).
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn is_sampling(&self) -> bool {
        self.sampler.as_ref().is_some_and(sampler::Handle::alive)
    }
}

/// Once a frame: drain the sampler, set gate levels, close the modal when the screen moved.
pub(crate) fn tick(app: &mut SweepLoomApp, ctx: &egui::Context) {
    if app
        .vitals
        .open
        .as_ref()
        .is_some_and(|open| open.on != app.nav)
    {
        app.vitals.close();
    }
    state::exchange(app, ctx);
    if app.vitals.is_open() {
        state::keys(app, ctx);
    }
}

/// The modal; a no-op when closed.
pub(crate) fn show(ctx: &egui::Context, app: &mut SweepLoomApp) {
    if app.vitals.is_open() {
        app.with_live(|app| frame::show(ctx, app));
    }
}

/// A modal is open, so keyboard shortcuts yield to it.
pub(crate) fn is_open(app: &SweepLoomApp) -> bool {
    app.vitals.is_open()
}

#[cfg(test)]
mod calc_tests;
#[cfg(test)]
mod click_tests;
#[cfg(test)]
mod fit_tests;
#[cfg(test)]
mod tests;
