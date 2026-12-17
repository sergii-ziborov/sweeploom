//! The page state of Vault › Drive Sync: dialogs, the copy a frame draws and the actions it yields.

use std::collections::HashMap;

use eframe::egui;
use sweeploom_drivesync::{DriveConfig, Job, Plan};

use super::config_io::LastRun;
use super::flow::Toast;
use super::worker::{Cmd, Running, VolumeChoice};
use super::{DriveId, DriveRow, Drives, Note};
use super::{ui_editor, ui_preview, ui_report};
use crate::app::SweepLoomApp;
use crate::prefs::Prefs;

/// What the Add menu knows about the connected volumes.
#[derive(Default)]
pub(super) enum VolumeList {
    /// Not read yet.
    #[default]
    Unknown,
    /// The worker is reading them.
    Loading,
    /// Ready to pick from.
    Ready(Vec<VolumeChoice>),
    /// Could not be read.
    Failed(String),
}

/// The open dialog, if any.
pub(super) enum Dialog {
    /// Add or edit a job.
    Editor(Box<ui_editor::Editor>),
    /// Confirm adding a drive.
    Add(Box<ui_editor::AddDrive>),
    /// A dry run.
    Preview(Box<ui_preview::Preview>),
    /// What a run did.
    Report(Box<ui_report::Report>),
    /// A yes or no question.
    Confirm(ui_report::Confirm),
}

/// Page state that is not settings.
#[derive(Default)]
pub(super) struct UiState {
    /// The drive shown on the right.
    pub selected: Option<DriveId>,
    /// The open dialog.
    pub dialog: Option<Dialog>,
    /// The message over the page.
    pub toast: Option<Toast>,
    /// Last runs by drive id.
    pub last: HashMap<String, Vec<LastRun>>,
    /// Volumes for the Add menu.
    pub volumes: VolumeList,
    /// Free bytes by drive id, for the info line.
    pub free: HashMap<String, u64>,
    /// The name being typed in the title row.
    pub rename: Option<String>,
    /// The answer of the last "Simulate removal" in Settings.
    pub simulation: Option<String>,
}

impl UiState {
    /// The worker's list of volumes arrived.
    pub(super) fn set_volumes(&mut self, result: Result<Vec<VolumeChoice>, String>) {
        self.volumes = match result {
            Ok(list) => VolumeList::Ready(list),
            Err(text) => VolumeList::Failed(text),
        };
    }
}

/// Everything a frame draws, copied once so drawing borrows nothing.
pub(super) struct View {
    pub rows: Vec<DriveRow>,
    pub sel: Option<usize>,
    pub drive: Option<DriveConfig>,
    pub last: Vec<LastRun>,
    pub note: Note,
    pub free: Option<u64>,
    pub running: Option<Running>,
    pub rate: String,
    pub windows_locked: bool,
    pub autostart_off: bool,
    pub master: bool,
    pub damaged: bool,
    pub busy: bool,
    pub volumes: Option<Vec<VolumeChoice>>,
    pub loading: Option<String>,
}

/// Something the user asked for; applied after the frame is drawn.
pub(super) enum Act {
    Select(DriveId),
    OpenAdd,
    PickVolume(VolumeChoice),
    AddDrive(VolumeChoice, bool),
    SyncAll,
    Sync(DriveId),
    Stop(DriveId),
    /// "Use this drive for 'X'?" answered yes.
    Confirm(DriveId),
    /// "Not this drive": it is not this drive until it is plugged in again.
    Decline(DriveId),
    AddFolder(DriveId),
    EditJob(DriveId, String),
    PreviewJob(DriveId, String),
    RunPlan(DriveId, Job, Box<Plan>),
    JobOn(DriveId, String, bool),
    AskRemoveJob(DriveId, String),
    RemoveJob(DriveId, String),
    SaveJob(DriveId, Box<Job>),
    Report(DriveId, Option<String>),
    SetAuto(DriveId, bool),
    SetLock(DriveId, bool),
    SetLockVault(DriveId, bool),
    Rename(DriveId, String),
    OpenOnDrive(DriveId),
    AskClean(DriveId),
    Clean(DriveId),
    AskForget(DriveId),
    Forget(DriveId),
    Settings,
    UnlockVault,
    TurnOnAutostart,
    ShowFile,
}

pub(super) fn view(drives: &Drives, prefs: &Prefs) -> View {
    let rows = drives.rows();
    let sel = drives
        .ui
        .selected
        .as_ref()
        .and_then(|id| rows.iter().position(|row| &row.id == id))
        .or_else(|| (!rows.is_empty()).then_some(0));
    let id = sel.map(|at| rows[at].id.0.clone());
    let running = drives
        .worker
        .running
        .clone()
        .filter(|run| Some(&run.drive) == id.as_ref());
    let rate = running
        .as_ref()
        .map(|run| {
            drives.worker.rate.text(
                run.progress
                    .bytes_total
                    .saturating_sub(run.progress.bytes_done),
            )
        })
        .unwrap_or_default();
    let loading = matches!(drives.ui.volumes, VolumeList::Loading)
        .then(|| "Reading drives\u{2026}".to_owned());
    let autostart = drives
        .autostart
        .unwrap_or_else(|| crate::autostart::is_supported() && !crate::autostart::is_enabled());
    View {
        sel,
        drive: id.as_deref().and_then(|id| drives.drive(id)).cloned(),
        last: id
            .as_ref()
            .and_then(|id| drives.ui.last.get(id))
            .cloned()
            .unwrap_or_default(),
        note: id
            .as_ref()
            .and_then(|id| drives.notes.get(id))
            .cloned()
            .unwrap_or_default(),
        free: id.as_ref().and_then(|id| drives.ui.free.get(id)).copied(),
        running,
        rate,
        windows_locked: drives.windows_locked,
        autostart_off: autostart,
        master: prefs.vault.lock_master,
        damaged: drives.damaged,
        busy: drives.worker.is_busy(),
        volumes: match &drives.ui.volumes {
            VolumeList::Ready(list) => Some(list.clone()),
            _ => None,
        },
        loading: loading.or_else(|| match &drives.ui.volumes {
            VolumeList::Failed(text) => Some(text.clone()),
            _ => None,
        }),
        rows,
    }
}

/// Draw the open dialog; its answer closes it or goes on as an action.
pub(super) fn dialogs(app: &mut SweepLoomApp, ctx: &egui::Context) -> Vec<Act> {
    let Some(mut dialog) = app.drives.ui.dialog.take() else {
        return Vec::new();
    };
    let flow = match &mut dialog {
        Dialog::Editor(editor) => ui_editor::editor(ctx, editor, &app.drives.cfg),
        Dialog::Add(add) => ui_editor::add(ctx, add),
        Dialog::Preview(preview) => ui_preview::show(ctx, preview),
        Dialog::Report(report) => ui_report::report(ctx, report),
        Dialog::Confirm(confirm) => ui_report::confirm(ctx, confirm),
    };
    match flow {
        Flow::Open => {
            app.drives.ui.dialog = Some(dialog);
            Vec::new()
        }
        Flow::Close => Vec::new(),
        Flow::Do(act) => vec![act],
    }
}

/// What a dialog wants after a frame.
pub(super) enum Flow {
    /// Keep it open.
    Open,
    /// Close it.
    Close,
    /// Close it and do this.
    Do(Act),
}

/// Volume guids the Add menu must not offer: those of drives that are still configured. The
/// guid cache is never pruned on load, so a leftover entry of a forgotten or reset drive must
/// not hide a connected volume.
pub(super) fn taken_guids(drives: &Drives) -> Vec<String> {
    drives
        .guids
        .iter()
        .filter(|(id, _)| drives.cfg.drives.iter().any(|d| &d.id == *id))
        .map(|(_, guid)| guid.clone())
        .collect()
}

/// A cheap check for the modals: send a worker command when the Add menu opens.
pub(super) fn open_add(drives: &mut Drives) {
    if matches!(drives.ui.volumes, VolumeList::Loading) || drives.inert {
        return;
    }
    let taken = taken_guids(drives);
    drives.ui.volumes = VolumeList::Loading;
    drives.worker.submit(Cmd::Volumes { taken }, true);
}
