//! Disks: drives, partitions, space, physical layout and health.
//!
//! Frozen contract (Disks P0). The screen state, the view and selection types and the
//! entry points below do not change after P0 except in an integration pass. D1 owns
//! `data` and `jobs`, D2 owns `ops`, D3 owns every view file.
//!
//! The P0 stubs have no callers yet, so dead-code warnings are off for the whole tree
//! until the packages land.
#![allow(dead_code)]

use eframe::egui;
use sweeploom_disks::{DiskId, Extent, Platform, VolumeId};

use crate::app::SweepLoomApp;
use crate::nav::Nav;

pub(crate) mod activity;
mod bar;
mod colors;
mod data;
mod devices;
mod drives;
mod health_view;
mod jobs;
mod layout_view;
mod ops;
mod space;
mod tabs;
#[cfg(test)]
mod tests;
mod view_state;

pub(crate) use tabs::{pick_tab, top_tabs};

/// The Activity tab: counters exist on this platform.
fn activity_visible(app: &SweepLoomApp) -> bool {
    activity::available(app)
}

/// Header tabs of the Disks screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub(crate) enum DisksView {
    /// Disks and partition bars, selection, actions.
    #[default]
    Drives,
    /// Throughput, busy time, response time and temperature over time.
    Activity,
    /// Treemap of a volume colored Easy, Review and Keep.
    SpaceMap,
    /// Physical cluster map.
    Layout,
    /// Temperature, wear, counters, TRIM and optimize state.
    Health,
}

impl DisksView {
    /// Tabs this edition shows. The Mac App Store edition has no Layout or Health.
    pub(crate) const fn visible(self) -> bool {
        !crate::edition::STORE || matches!(self, Self::Drives | Self::Activity | Self::SpaceMap)
    }
}

/// What is selected on the Drives tab. Holds ids and extents, never indexes: views resolve
/// it against the current snapshot every frame and drop a selection that no longer exists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Selection {
    /// A whole disk.
    Disk(DiskId),
    /// A partition.
    Partition {
        /// The disk it is on.
        disk: DiskId,
        /// Where it sits.
        extent: Extent,
    },
    /// Unallocated space.
    Free {
        /// The disk it is on.
        disk: DiskId,
        /// Where it sits.
        extent: Extent,
    },
}

impl Selection {
    /// The disk the selection is on.
    pub(crate) fn disk(&self) -> &DiskId {
        match self {
            Self::Disk(disk) | Self::Partition { disk, .. } | Self::Free { disk, .. } => disk,
        }
    }
}

/// Everything the Disks screen keeps between frames.
pub(crate) struct DisksScreen {
    /// Tab showing.
    pub(crate) view: DisksView,
    /// Selected disk, partition or free extent.
    pub(crate) selection: Option<Selection>,
    /// Volume picked on Space map and Layout.
    pub(crate) volume: Option<VolumeId>,
    /// Reads and jobs (D1).
    pub(crate) data: data::Data,
    /// Operations (D2).
    pub(crate) ops: ops::Ops,
    /// Zoom path, overlays and hover (D3).
    pub(crate) ui: view_state::ViewState,
    /// Throughput and temperature history (D4).
    pub(crate) activity: activity::Activity,
    /// Volume arrivals and removals from the one device watcher.
    pub(crate) devices: devices::Devices,
}

impl DisksScreen {
    fn with(data: data::Data, ops: ops::Ops, activity: activity::Activity) -> Self {
        Self {
            view: DisksView::default(),
            selection: None,
            volume: None,
            data,
            ops,
            ui: view_state::ViewState::default(),
            activity,
            devices: devices::Devices::default(),
        }
    }

    /// The real backend. No thread starts and nothing is read until the screen opens.
    pub(crate) fn new() -> Self {
        Self::with(
            data::Data::new(platform()),
            ops::Ops::new(),
            activity::Activity::new(),
        )
    }

    /// Fake disks and a fake runner over one shared layout, ready at once. For shots.
    pub(crate) fn fake() -> Self {
        let (backend, runner) = sweeploom_disks::fake::pair();
        Self::with(
            data::Data::with_backend(Box::new(backend)),
            ops::Ops::with_runner(Box::new(runner)),
            activity::Activity::fake(),
        )
    }

    /// Fake data, fake runner, no threads: for tests that draw screens.
    pub(crate) fn for_tests() -> Self {
        Self::fake()
    }
}
/// The platform and edition this build runs on.
fn platform() -> Platform {
    if cfg!(windows) {
        Platform::Windows
    } else if cfg!(target_os = "macos") {
        if crate::edition::STORE {
            Platform::MacStore
        } else {
            Platform::MacFull
        }
    } else {
        Platform::Linux
    }
}

/// The tab to draw: the Mac App Store edition falls back to Drives.
fn shown(view: DisksView) -> DisksView {
    if view.visible() {
        view
    } else {
        DisksView::Drives
    }
}

/// Draw the page for the current tab.
pub(crate) fn ui(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    if app.disks.data.snapshot().is_none() {
        // The first time the screen opens. Debounced inside `Data`.
        app.disks.data.want_snapshot();
    }
    match shown(app.disks.view) {
        DisksView::Drives => drives::ui(app, ui),
        DisksView::Activity => activity::ui(app, ui),
        DisksView::SpaceMap => space::ui(app, ui),
        DisksView::Layout => layout_view::ui(app, ui),
        DisksView::Health => health_view::ui(app, ui),
    }
}

/// Once a frame, before the page is drawn: drain job channels and operation events.
pub(crate) fn tick(app: &mut SweepLoomApp, ctx: &egui::Context) {
    let visible = app.nav == Nav::Disks && !app.hidden;
    watch_devices(app, visible);
    app.disks.data.poll(ctx, visible);
    ops::poll(app, ctx);
    activity::tick(app, ctx);
}

/// Take the device subscription when the page is first shown (real reads only), and refresh the
/// snapshot when a volume comes or goes.
fn watch_devices(app: &mut SweepLoomApp, visible: bool) {
    if visible && !app.disks.data.inline && !app.disks.devices.watching() {
        let events = app.drives.subscribe();
        app.disks.devices.watch(events);
    }
    if app.disks.devices.volumes_changed() {
        app.disks.data.want_snapshot();
    }
}

/// The operation dialog, drawn over the page.
pub(crate) fn show_dialog(ctx: &egui::Context, app: &mut SweepLoomApp) {
    ops::show(ctx, app);
}

/// True while the operation dialog is up, so keyboard shortcuts yield to it.
pub(crate) fn dialog_open(app: &SweepLoomApp) -> bool {
    ops::is_open(app)
}

/// Window closing: stop jobs and note an unfinished operation.
pub(crate) fn on_exit(app: &mut SweepLoomApp) {
    ops::on_exit(app);
    activity::on_exit(app);
}
