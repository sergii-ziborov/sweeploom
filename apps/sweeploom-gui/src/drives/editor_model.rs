//! The job editor's data: what is typed, what is wrong with it, and the job it builds.

use std::io;
use std::path::{Path, PathBuf};

use crossbeam_channel::Receiver;
use eframe::egui;
use sweeploom_drivesync::{ConflictRule, DriveConfig, Job, Mode, Source};

use super::DriveId;
use super::config_rules::{self, JobExt};

/// The excludes a new job starts with.
const DEFAULT_EXCLUDES: [&str; 5] = ["Thumbs.db", "desktop.ini", "~$*", "*.tmp", ".DS_Store"];

/// Where a job editor stands.
pub(crate) struct Editor {
    pub(super) drive: DriveId,
    pub(super) original: Option<Job>,
    pub(super) id: String,
    pub(super) name: String,
    pub(super) vault: bool,
    pub(super) folder: String,
    pub(super) target: String,
    pub(super) mode: Mode,
    pub(super) conflict: ConflictRule,
    pub(super) keep: bool,
    pub(super) verify: bool,
    pub(super) cloud: bool,
    pub(super) excludes: String,
    pub(super) enabled: bool,
    pub(super) picking: Option<Receiver<io::Result<Option<PathBuf>>>>,
    pub(super) warn: bool,
    pub(super) understood: bool,
    pub(super) taken: Vec<(String, String)>,
    pub(super) other_vault: bool,
    pub(super) picker_note: Option<String>,
    pub(super) check_dirs: bool,
}

/// What is wrong with the fields, one sentence each.
#[derive(Default, Debug, PartialEq, Eq)]
pub(super) struct Problems {
    pub source: Option<String>,
    pub target: Option<String>,
    pub excludes: Option<String>,
}

impl Problems {
    /// Nothing is wrong.
    pub(super) fn none(&self) -> bool {
        self.source.is_none() && self.target.is_none() && self.excludes.is_none()
    }
}

impl Editor {
    /// An editor for a new job (`job` is `None`) or for `job` of `drive`. `warn` shows the
    /// first-job warning card.
    pub(super) fn new(drive: &DriveConfig, job: Option<Job>, warn: bool) -> Self {
        let vault = job.as_ref().is_some_and(JobExt::is_vault);
        let id = job
            .as_ref()
            .map_or_else(|| config_rules::new_id('j'), |j| j.id.clone());
        let taken = drive
            .jobs
            .iter()
            .filter(|j| !j.is_vault())
            .map(|j| (j.id.clone(), j.target.clone()))
            .collect();
        let other_vault = drive.jobs.iter().any(|j| j.is_vault() && j.id != id);
        let base = job.clone().unwrap_or_else(|| Job {
            id: id.clone(),
            name: String::new(),
            source: Source::Folder(PathBuf::new()),
            target: String::new(),
            mode: Mode::Copy,
            excludes: DEFAULT_EXCLUDES.iter().map(|s| (*s).to_owned()).collect(),
            conflict: ConflictRule::KeepBoth,
            keep_versions: true,
            verify: false,
            enabled: true,
            cloud_files: false,
        });
        let folder = match &base.source {
            Source::Folder(path) => path.display().to_string(),
            Source::Vault => String::new(),
        };
        Self {
            drive: DriveId(drive.id.clone()),
            id,
            name: base.name.clone(),
            vault,
            folder,
            target: base.target.clone(),
            mode: base.mode,
            conflict: base.conflict,
            keep: base.keep_versions,
            verify: base.verify,
            cloud: base.cloud_files,
            excludes: base.excludes.join("\n"),
            enabled: base.enabled,
            original: job,
            picking: None,
            warn,
            understood: false,
            taken,
            other_vault,
            picker_note: None,
            check_dirs: true,
        }
    }

    /// A folder for shots and tests: it need not exist.
    #[cfg(any(test, debug_assertions))]
    pub(super) fn fill_for_shot(&mut self, folder: &str) {
        self.check_dirs = false;
        self.picked(Path::new(folder));
    }

    /// The job as edited.
    pub(super) fn to_job(&self) -> Job {
        let lines = self
            .excludes
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty());
        Job {
            id: if self.vault {
                "j-vault".to_owned()
            } else {
                self.id.clone()
            },
            name: self.name.trim().to_owned(),
            source: if self.vault {
                Source::Vault
            } else {
                Source::Folder(PathBuf::from(self.folder.trim()))
            },
            target: if self.vault {
                String::new()
            } else {
                self.target.trim().to_owned()
            },
            mode: if self.vault { Mode::Copy } else { self.mode },
            excludes: if self.vault {
                Vec::new()
            } else {
                lines.map(str::to_owned).collect()
            },
            conflict: if self.vault {
                ConflictRule::SourceWins
            } else {
                self.conflict
            },
            keep_versions: self.keep || self.mode == Mode::Mirror || self.vault,
            verify: self.verify || self.vault,
            enabled: self.enabled,
            cloud_files: self.cloud && !self.vault,
        }
    }

    /// What is wrong with the fields now.
    pub(super) fn problems(&self) -> Problems {
        let mut out = Problems::default();
        if self.vault {
            out.source = self
                .other_vault
                .then(|| "This drive already has a vault job.".to_owned());
            return out;
        }
        let folder = self.folder.trim();
        if folder.is_empty() {
            out.source = Some("Choose a folder.".to_owned());
        } else if self.check_dirs && !Path::new(folder).is_dir() {
            out.source = Some("This folder does not exist.".to_owned());
        }
        let target = self.target.trim();
        out.target = config_rules::rel_problem(target)
            .map(str::to_owned)
            .or_else(|| {
                let other = self
                    .taken
                    .iter()
                    .find(|(id, t)| *id != self.id && config_rules::overlaps(t, target))?;
                Some(format!(
                    "Another folder already uses {} on this drive.",
                    other.1
                ))
            });
        let count = self
            .excludes
            .lines()
            .filter(|l| !l.trim().is_empty())
            .count();
        if count > sweeploom_drivesync::LIMITS.excludes {
            out.excludes = Some(format!(
                "At most {} patterns.",
                sweeploom_drivesync::LIMITS.excludes
            ));
        }
        out
    }

    /// Save is allowed.
    pub(super) fn can_save(&self) -> bool {
        let named = self.vault || !self.name.trim().is_empty();
        self.problems().none() && named && (!self.warn || self.understood)
    }

    pub(super) fn picked(&mut self, path: &Path) {
        let before = self.default_name();
        self.folder = path.display().to_string();
        if self.name.is_empty() || self.name == before {
            self.name = self.default_name();
        }
        let taken: Vec<&str> = self
            .taken
            .iter()
            .filter(|(id, _)| *id != self.id)
            .map(|(_, t)| t.as_str())
            .collect();
        if self.target.is_empty() {
            self.target = config_rules::default_target(path, &taken);
        }
    }

    pub(super) fn default_name(&self) -> String {
        Path::new(&self.folder)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    pub(super) fn poll_picker(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.picking else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(Some(path))) => {
                self.picking = None;
                self.picked(&path);
            }
            Ok(Ok(None)) => self.picking = None,
            Ok(Err(error)) => {
                self.picking = None;
                self.picker_note = Some(format!("The folder dialog could not open: {error}"));
            }
            Err(crossbeam_channel::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(100))
            }
            Err(crossbeam_channel::TryRecvError::Disconnected) => self.picking = None,
        }
    }
}
