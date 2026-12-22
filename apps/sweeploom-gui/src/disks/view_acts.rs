//! What a click on a Disks page asks for. Owner: D3.
//!
//! Pages draw from an immutable `&SweepLoomApp` (the snapshot is borrowed all frame) and return
//! these requests; the page applies them after the last widget, so no frame holds a snapshot
//! borrow while the app changes.

use std::path::PathBuf;

use eframe::egui;
use sweeploom_disks::{DiskId, OpClass, VolumeId};

use crate::app::SweepLoomApp;
use crate::disks::{DisksView, Selection, activity, ops};
use crate::nav::Dest;

/// One request from a page.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::disks) enum Act {
    /// Select (or clear) a disk, partition or free extent.
    Select(Option<Selection>),
    /// Open the dialog of an operation.
    Open(OpClass, Selection),
    /// The one-UAC read of the details Windows hides from a normal user.
    Analyze(DiskId),
    /// Read the disks again.
    Refresh,
    /// Switch the tab.
    Tab(DisksView),
    /// Open the Space map on a volume.
    SpaceFor(VolumeId),
    /// Pick the volume Space map and Layout work on.
    PickVolume(VolumeId),
    /// Scan a folder with the Explorer scan.
    Scan(PathBuf),
    /// Zoom the treemap into a folder; `None` is the volume root.
    Zoom(Option<PathBuf>),
    /// Show a path in the file manager.
    Reveal(PathBuf),
    /// Copy a path.
    CopyPath(PathBuf),
    /// Go to Cleanup.
    OpenCleanup,
    /// Permanently remove generated output after the usual cleanup confirmation.
    Clean(PathBuf),
    /// Move a real file or folder to the platform recycle bin.
    Trash(PathBuf),
    /// Open the irreversible-deletion confirmation for a real file or folder.
    Delete(PathBuf),
    /// Place the files of the picked volume on the Layout map.
    MapFiles,
    /// Stop placing files.
    StopMap,
    /// Open Activity on a disk.
    ActivityFor(DiskId),
    /// Open Activity on a disk's temperature history.
    TemperatureHistory(DiskId),
    /// Select a cell of the Layout map.
    Cell(Option<usize>),
}

/// Carry out `acts` in order.
pub(in crate::disks) fn apply(app: &mut SweepLoomApp, ctx: &egui::Context, acts: Vec<Act>) {
    for act in acts {
        match act {
            Act::Select(selection) => app.disks.selection = selection,
            Act::Open(class, selection) => ops::request(app, class, &selection),
            Act::Analyze(disk) => ops::analyze(app, &disk),
            Act::Refresh => app.disks.data.want_snapshot(),
            Act::Tab(view) => app.disks.view = view,
            Act::SpaceFor(volume) => {
                app.disks.volume = Some(volume);
                app.disks.ui.zoom = None;
                app.disks.view = DisksView::SpaceMap;
            }
            Act::PickVolume(volume) => {
                app.disks.volume = Some(volume);
                app.disks.ui.zoom = None;
                app.disks.ui.cell = None;
            }
            Act::Scan(root) => {
                app.scan_root = root.display().to_string();
                app.run_scan();
            }
            Act::Zoom(path) => app.disks.ui.zoom = path,
            Act::Reveal(path) => app.reveal_paths(&[path]),
            Act::CopyPath(path) => ctx.copy_text(path.display().to_string()),
            Act::OpenCleanup => app.go(Dest::ProjectOutput),
            Act::Clean(path) => app.path_action(crate::disk_actions::PathAction::Clean(path)),
            Act::Trash(path) => app.request_trash(&[path]),
            Act::Delete(path) => app.request_delete(&[path]),
            Act::MapFiles => start_map(app),
            Act::StopMap => app.disks.data.cancel_map(),
            Act::ActivityFor(disk) => {
                activity::focus(app, Some(&disk), None);
                app.disks.view = DisksView::Activity;
            }
            Act::TemperatureHistory(disk) => {
                activity::focus(app, Some(&disk), Some(activity::Pane::Temperature));
                app.disks.view = DisksView::Activity;
            }
            Act::Cell(cell) => app.disks.ui.cell = cell,
        }
    }
}

/// Start the map job for the picked volume.
fn start_map(app: &mut SweepLoomApp) {
    let Some(snapshot) = app.disks.data.snapshot() else {
        return;
    };
    let Some(volume) = crate::disks::view_state::pick(snapshot, app.disks.volume.as_ref())
        .map(|found| found.volume.id.clone())
    else {
        return;
    };
    let input = crate::disks::view_state::hints::sample_input(app, &volume).unwrap_or_else(|| {
        sweeploom_disks::SampleInput {
            volume: volume.clone(),
            roots: Vec::new(),
        }
    });
    app.disks.ui.mapped = Some(volume);
    app.disks.data.want_map(input);
}
