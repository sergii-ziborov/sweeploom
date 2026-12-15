//! Fake drives for the shot tour and the tests (I.3): Backup-64 running at 42%, KEY armed and
//! connected, Archive-2TB absent with a failed file. Nothing here touches a device or a file.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sweeploom_drivesync::{
    Action, DriveSyncConfig, Job, Plan, Progress, RelPath, ReviewReason, SkipReason, Totals,
};

use super::config_io::{LastRun, Status};
use super::ui_editor::{AddDrive, Editor};
use super::ui_preview::Preview;
use super::ui_report::Report;
use super::ui_tab::Dialog;
use super::worker::{Running, VolumeChoice};
use super::{DriveId, DriveRow, Drives, Note, RowState};

const CONFIG: &str = r#"{ "version": 1, "drives": [
  { "id": "d-backup", "name": "Backup-64",
    "key": { "serial": 2050824688, "marker": "5f2c41d0-7a6b-4e81-9a3d-0123456789ab",
             "label": "BACKUP-64", "fs": "exFAT", "size": 64021856256, "serial_only": false },
    "root_dir": "SweepLoom Sync", "auto_start": true, "lock_on_removal": false, "lock_vault_on_removal": true,
    "jobs": [
      { "id": "j-work", "name": "Work", "source": { "folder": "C:\\Users\\demo\\Documents\\Work" }, "target": "Work",
        "mode": "copy", "excludes": ["Thumbs.db", "~$*"], "conflict": "keep_both", "keep_versions": true, "verify": false, "enabled": true },
      { "id": "j-pics", "name": "Pictures", "source": { "folder": "C:\\Users\\demo\\Pictures" }, "target": "Pictures",
        "mode": "mirror", "excludes": [], "conflict": "source_wins", "keep_versions": true, "verify": false, "enabled": true },
      { "id": "j-vault", "name": "Vault", "source": "vault", "target": "", "mode": "copy",
        "excludes": [], "conflict": "source_wins", "keep_versions": true, "verify": true, "enabled": true } ] },
  { "id": "d-key", "name": "KEY",
    "key": { "serial": 305419896, "marker": "00000000-0000-0000-0000-000000000000",
             "label": "KEY", "fs": "FAT32", "size": 8004304896, "serial_only": true },
    "root_dir": "SweepLoom Sync", "auto_start": false, "lock_on_removal": true, "lock_vault_on_removal": true, "jobs": [] },
  { "id": "d-archive", "name": "Archive-2TB",
    "key": { "serial": 99887766, "marker": "9c1b7a02-3d4e-4f50-8a61-abcdef012345",
             "label": "ARCHIVE-2TB", "fs": "exFAT", "size": 2000398934016, "serial_only": false },
    "root_dir": "SweepLoom Sync", "auto_start": true, "lock_on_removal": false, "lock_vault_on_removal": true,
    "jobs": [ { "id": "j-arch", "name": "Archive", "source": { "folder": "D:\\Archive" }, "target": "Archive",
        "mode": "copy", "excludes": [], "conflict": "keep_both", "keep_versions": true, "verify": false, "enabled": true } ] }
] }"#;

/// Which fake set a shot wants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scene {
    /// Backup-64 running at 42%.
    Running,
    /// Windows is locked: KEY waits, Backup-64 needs a review.
    Review,
}

/// A dialog a shot wants open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ShotDialog {
    /// The job editor on a new folder, with the first-job warning.
    Editor,
    /// A Mirror preview that needs a review.
    Preview,
    /// The report with two errors.
    Report,
    /// Confirm adding a drive.
    Add,
}

/// The settings of the fake drives.
pub(super) fn config() -> DriveSyncConfig {
    serde_json::from_str(CONFIG).expect("the fake settings parse")
}

fn row(id: &str, name: &str, letter: Option<char>, state: RowState, armed: bool) -> DriveRow {
    DriveRow {
        id: DriveId(id.to_owned()),
        name: name.to_owned(),
        letter,
        present: letter.is_some(),
        sure: letter.is_some(),
        state,
        armed,
        attention: false,
        ask: None,
    }
}

fn ago(secs: u64) -> u64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    now - secs * 1000
}

pub(super) fn last(
    job: &str,
    name: &str,
    status: Status,
    files: usize,
    errors: Vec<(String, String)>,
) -> LastRun {
    LastRun {
        job: job.to_owned(),
        name: name.to_owned(),
        finished_ms: ago(2 * 3600),
        status,
        detail: String::new(),
        files,
        bytes: 2_470_000_000,
        archived: 3,
        conflicts: 0,
        skipped: 0,
        errors,
        archive_dir: Some("E:\\.sweeploom-sync\\archive\\2026-12-10_140212".to_owned()),
    }
}

/// Two files that could not be copied.
pub(super) fn two_errors() -> Vec<(String, String)> {
    vec![
        (
            "Archive\\2019\\scan-0412.tif".to_owned(),
            "The file is in use by another process.".to_owned(),
        ),
        (
            "Archive\\2020\\notes.docx".to_owned(),
            "Access is denied.".to_owned(),
        ),
    ]
}

/// A plan with `n` copy actions, a few updates, deletes, a conflict and skips.
pub(super) fn plan(n: usize, review: Option<ReviewReason>) -> Plan {
    let rel = |text: String| RelPath(text);
    let at = SystemTime::now();
    let mut actions = vec![Action::MkDir {
        rel: rel("Trips".to_owned()),
    }];
    for i in 0..n {
        let size = 3_000_000 + i as u64 * 1_234;
        actions.push(Action::Copy {
            rel: rel(format!("Trips/IMG_{:04}.JPG", 2200 + i)),
            size,
            mtime: at,
        });
    }
    actions.push(Action::Update {
        rel: rel("Trips/list.txt".to_owned()),
        size: 4_096,
        mtime: at,
        archive: true,
    });
    for i in 0..3 {
        actions.push(Action::Delete {
            rel: rel(format!("Old/draft-{i}.psd")),
        });
    }
    actions.push(Action::Conflict {
        rel: rel("Trips/plan.docx".to_owned()),
        resolution: sweeploom_drivesync::ConflictRule::KeepBoth,
    });
    actions.push(Action::Skip {
        rel: rel("Thumbs.db".to_owned()),
        reason: SkipReason::Excluded,
    });
    let totals = Totals {
        copy_files: 1204,
        copy_bytes: 2_470_000_000,
        update_files: 31,
        update_bytes: 90_000_000,
        delete_files: 412,
        conflicts: 2,
        skipped: 5,
    };
    Plan {
        job: "j-pics".to_owned(),
        actions,
        totals,
        warnings: Vec::new(),
        review,
    }
}

impl Drives {
    /// The fake set of the shot tour; rows, settings, reports and progress. No file is read or
    /// written, and no worker thread is started.
    pub(crate) fn inject_shot_fake(&mut self, scene: Scene) {
        self.cfg = config();
        self.fake = Some(Vec::new());
        self.autostart = Some(false);
        let key_state = if scene == Scene::Review {
            RowState::Queued
        } else {
            RowState::Idle { last: None }
        };
        let backup = match scene {
            Scene::Running => RowState::Running { pct: 42 },
            Scene::Review => RowState::NeedsReview,
        };
        let mut archive = row("d-archive", "Archive-2TB", None, RowState::Absent, false);
        archive.attention = true;
        self.fake = Some(vec![
            row("d-backup", "Backup-64", Some('E'), backup, false),
            row("d-key", "KEY", Some('F'), key_state, true),
            archive,
        ]);
        self.windows_locked = scene == Scene::Review;
        self.ui.selected = Some(DriveId("d-backup".to_owned()));
        self.ui.free.insert("d-backup".to_owned(), 31_200_000_000);
        self.ui.free.insert("d-key".to_owned(), 5_100_000_000);
        self.ui.last.insert(
            "d-backup".to_owned(),
            vec![last("j-work", "Work", Status::Done, 1204, Vec::new())],
        );
        self.ui.last.insert(
            "d-archive".to_owned(),
            vec![last("j-arch", "Archive", Status::Errors, 311, two_errors())],
        );
        self.notes.clear();
        self.worker.running = None;
        if scene == Scene::Review {
            let note = Note {
                review: Some(ReviewReason::ManyDeletes {
                    files: 412,
                    pct: 38,
                }),
                ..Note::default()
            };
            self.notes.insert("d-backup".to_owned(), note);
        } else {
            self.worker.running = Some(Running {
                drive: "d-backup".to_owned(),
                job: "j-work".to_owned(),
                progress: Progress {
                    files_done: 500,
                    files_total: 1204,
                    bytes_done: 1_100_000_000,
                    bytes_total: 2_600_000_000,
                    current: Some(RelPath("Work/raw/IMG_2231.CR3".to_owned())),
                },
            });
            self.worker.rate = super::worker::Rate::fake(12_582_912.0);
        }
    }

    /// Show `selected` of the fake drives (0 is Backup-64, 1 is KEY).
    pub(crate) fn select_fake(&mut self, at: usize) {
        let id = self.rows().get(at).map(|row| row.id.clone());
        self.ui.selected = id;
    }

    /// Open a dialog over the fake drives.
    pub(crate) fn show_shot_dialog(&mut self, which: ShotDialog) {
        let Some(drive) = self.drive("d-backup").cloned() else {
            return;
        };
        let pictures: Option<Job> = drive.jobs.iter().find(|j| j.id == "j-pics").cloned();
        self.ui.dialog = Some(match which {
            ShotDialog::Editor => {
                let mut editor = Editor::new(&drive, None, true);
                editor.fill_for_shot("C:\\Users\\demo\\Documents\\Projects");
                Dialog::Editor(Box::new(editor))
            }
            ShotDialog::Preview => {
                let mut preview = Preview::new(
                    &drive.name,
                    &drive.id,
                    &pictures.unwrap_or_else(|| drive.jobs[0].clone()),
                );
                preview.set(Ok(plan(
                    60,
                    Some(ReviewReason::ManyDeletes {
                        files: 412,
                        pct: 38,
                    }),
                )));
                Dialog::Preview(Box::new(preview))
            }
            ShotDialog::Report => {
                let runs = self.ui.last.get("d-archive").cloned().unwrap_or_default();
                Dialog::Report(Box::new(Report::new("Archive-2TB", runs)))
            }
            ShotDialog::Add => Dialog::Add(Box::new(AddDrive::new(VolumeChoice {
                guid: "\\\\?\\Volume{00000000-0000-0000-0000-000000000001}\\".to_owned(),
                label: "BACKUP-64".to_owned(),
                letter: Some('E'),
                fs: "exFAT".to_owned(),
                total: 64_021_856_256,
                free: 31_200_000_000,
                bitlocker: sweeploom_disks::BitLocker::Off,
                removable: true,
            }))),
        });
    }

    /// Close every Drive Sync dialog (the shot tour does this between shots).
    pub(crate) fn close_dialogs(&mut self) {
        self.ui.dialog = None;
    }
}

/// The time a fake report says it finished, for tests that compare text.
pub(super) fn fake_age() -> Duration {
    Duration::from_secs(2 * 3600)
}
