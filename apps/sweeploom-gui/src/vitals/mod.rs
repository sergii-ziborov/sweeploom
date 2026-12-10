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
//! P0 stub: the frame draws the title and the tab bar over fake data; nothing samples.
#![allow(dead_code)]

use eframe::egui;
use sweeploom_hostperf::{HostStatic, IfDetail, ProcMem, Reading};
use sweeploom_process::ProcessSnapshotSet;

use crate::app::SweepLoomApp;
use crate::nav::Nav;

#[allow(unused_imports)] // Range is first used by the modal bodies (package O).
pub(crate) use kinds::{Focus, Range, Tab, Vital};

mod fake;
mod frame;
mod kinds;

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

/// State of the metric modals. Nothing starts until the first `tick` of an open modal.
pub(crate) struct Vitals {
    open: Option<Open>,
    latest: Option<HostNow>,
    gpu_present: bool,
}

impl Vitals {
    /// Nothing started; the sampler starts on the first tick (package O).
    pub(crate) fn new() -> Self {
        Self {
            open: None,
            latest: None,
            gpu_present: false,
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
            .filter(|tab| vital.tabs().contains(tab))
            .unwrap_or(vital.first_tab());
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
    pub(crate) fn on_sample(&mut self, _snapshot: &ProcessSnapshotSet) {}

    /// The latest host reading, for tiles.
    pub(crate) fn latest(&self) -> Option<&HostNow> {
        self.latest.as_ref()
    }

    /// The machine has GPU counters.
    pub(crate) fn gpu_present(&self) -> bool {
        self.gpu_present
    }

    /// Which modal and tab are open.
    pub(crate) fn current(&self) -> Option<(Vital, Tab)> {
        self.open.as_ref().map(|open| (open.vital, open.tab))
    }

    /// Switch tab inside the open modal.
    pub(crate) fn set_tab(&mut self, tab: Tab) {
        if let Some(open) = &mut self.open
            && open.vital.tabs().contains(&tab)
        {
            open.tab = tab;
        }
    }

    /// What the modal was opened to highlight.
    pub(crate) fn focus(&self) -> Option<&Focus> {
        self.open.as_ref().map(|open| &open.focus)
    }

    /// Save history to disk. Nothing to save in P0.
    pub(crate) fn flush(&mut self) {}

    /// True while a sampler thread exists. P0 never starts one.
    pub(crate) fn is_sampling(&self) -> bool {
        false
    }
}

/// Once a frame: drain the sampler, set gate levels, close the modal when the screen moved.
pub(crate) fn tick(app: &mut SweepLoomApp, _ctx: &egui::Context) {
    if app
        .vitals
        .open
        .as_ref()
        .is_some_and(|open| open.on != app.nav)
    {
        app.vitals.close();
    }
}

/// The modal; a no-op when closed.
pub(crate) fn show(ctx: &egui::Context, app: &mut SweepLoomApp) {
    frame::show(ctx, app);
}

/// A modal is open, so keyboard shortcuts yield to it.
pub(crate) fn is_open(app: &SweepLoomApp) -> bool {
    app.vitals.is_open()
}

#[cfg(test)]
mod tests;
