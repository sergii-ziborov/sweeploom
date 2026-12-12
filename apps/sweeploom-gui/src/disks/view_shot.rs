//! Dialog states the shot tour asks for. Debug builds only. Owner: D3.
//!
//! The shot module sits outside `disks` and cannot name `ops`, `data` or the view state, so it
//! queues states through public methods here; the Drives page hands them to `ops::inject` on
//! its next frame.

use std::time::Duration;

use sweeploom_disks::{DiskBackend, OpClass, OpEvent, OpKind, OpRequest, OpRunner, Phase, Target};

use super::ViewState;
use crate::app::SweepLoomApp;
use crate::disks::{DisksScreen, Selection, activity, data, ops};

/// A dialog state to inject.
pub(in crate::disks) enum ShotOp {
    /// An open dialog with a token typed.
    Dialog {
        class: OpClass,
        selection: Selection,
        token: String,
    },
    /// The running state in a phase.
    Running(Phase),
    /// The finished state.
    Done,
}

impl ShotOp {
    /// Put the dialog into this state.
    pub(in crate::disks) fn apply(self, app: &mut SweepLoomApp) {
        let what = match self {
            Self::Dialog {
                class,
                selection,
                token,
            } => ops::Inject::Dialog {
                class,
                selection,
                token,
            },
            Self::Running(phase) => ops::Inject::Running(phase),
            Self::Done => ops::Inject::Done,
        };
        ops::inject(app, what);
    }
}

impl ViewState {
    /// Open the dialog of `class` on `selection` with `token` typed, on the next Drives frame.
    pub(crate) fn queue_dialog(&mut self, class: OpClass, selection: Selection, token: &str) {
        self.shot.push(ShotOp::Dialog {
            class,
            selection,
            token: token.to_owned(),
        });
    }

    /// Show the running state in `phase`, on the next Drives frame.
    pub(crate) fn queue_running(&mut self, phase: Phase) {
        self.shot.push(ShotOp::Running(phase));
    }

    /// Show the finished state, on the next Drives frame.
    pub(crate) fn queue_done(&mut self) {
        self.shot.push(ShotOp::Done);
    }

    /// Zoom the Space map into the folder path.
    pub(crate) fn zoom_to(&mut self, path: std::path::PathBuf) {
        self.zoom = Some(path);
    }

    /// Pulse the cells of placed file number `file` on the Layout map, as a hovered row does.
    pub(crate) fn pulse_file(&mut self, file: usize) {
        self.pulse = Some(file);
    }
}

impl DisksScreen {
    /// The fake machine after its fake runner deleted the volume `letter`: a screen whose Drives
    /// tab shows the partition gone and its space merged into free space.
    pub(crate) fn shot_after_delete(letter: char) -> Self {
        let (backend, runner) = sweeploom_disks::fake::pair();
        let runner = runner.with_step(Duration::ZERO);
        if let Some(request) = delete_request(&backend, letter)
            && let Ok(handle) = runner.start(request)
        {
            while let Ok(event) = handle.events.recv_timeout(Duration::from_secs(5)) {
                if matches!(event, OpEvent::Done { .. }) {
                    break;
                }
            }
        }
        Self::with(
            data::Data::with_backend(Box::new(backend)),
            ops::Ops::with_runner(Box::new(runner)),
            activity::Activity::fake(),
        )
    }
}

fn delete_request(backend: &impl DiskBackend, letter: char) -> Option<OpRequest> {
    let snapshot = backend.snapshot().ok()?;
    for disk in &snapshot.disks {
        for part in &disk.partitions {
            let Some(volume) = part.volume.as_ref() else {
                continue;
            };
            if volume.letters.contains(&letter) {
                return Some(OpRequest {
                    v: 1,
                    id: "0".repeat(32),
                    op: OpKind::Delete,
                    target: Target {
                        disk: disk.id.clone(),
                        extent: part.extent,
                        volume: Some(volume.id.clone()),
                    },
                    fingerprint: String::new(),
                    token: String::new(),
                    issued_ms: 0,
                    pipe: String::new(),
                    client_sid: String::new(),
                    client_pid: 0,
                });
            }
        }
    }
    None
}
