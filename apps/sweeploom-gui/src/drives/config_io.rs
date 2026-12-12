//! File I/O of Drive Sync (B.3, B.6): `drive-sync.json` (atomic; a damaged file is renamed to
//! `.bad`), the per-PC GUID cache, the last-run reports and the rotating log.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sweeploom_drivesync::{DriveSyncConfig, Outcome, RunReport, VERSION};

/// The log rotates at this size and keeps one older file.
const LOG_MAX: u64 = 2 * 1024 * 1024;

/// Where the files live.
#[derive(Clone, Debug)]
pub(super) struct Paths {
    /// `app_data/drive-sync.json`.
    pub config: PathBuf,
    /// `local_dir/drive-sync.local.json` (never roams).
    pub local: PathBuf,
    /// `app_data/drive-sync/last`.
    pub last: PathBuf,
    /// `app_data/logs/drive-sync.log`.
    pub log: PathBuf,
}

impl Paths {
    /// The paths under an app-data folder and the per-PC folder.
    pub(super) fn new(app_data: &Path, local_dir: &Path) -> Self {
        Self {
            config: app_data.join("drive-sync.json"),
            local: local_dir.join("drive-sync.local.json"),
            last: app_data.join("drive-sync").join("last"),
            log: app_data.join("logs").join("drive-sync.log"),
        }
    }
}

/// What reading `drive-sync.json` gave.
pub(super) struct Loaded {
    /// The settings; empty when the file is missing or was damaged.
    pub config: DriveSyncConfig,
    /// The file was damaged or of an unknown version and was renamed to `.bad`.
    pub damaged: bool,
}

/// Read the settings. A missing file is an empty start; a parse error or an unknown version
/// renames the file to `drive-sync.json.bad` and starts empty (B.3).
pub(super) fn load(path: &Path) -> Loaded {
    let empty = |damaged| Loaded {
        config: DriveSyncConfig::default(),
        damaged,
    };
    let Ok(bytes) = fs::read(path) else {
        return empty(false);
    };
    match serde_json::from_slice::<DriveSyncConfig>(&bytes) {
        Ok(config) if config.version == VERSION => Loaded {
            config,
            damaged: false,
        },
        _ => {
            let bad = path.with_extension("json.bad");
            let _ = fs::remove_file(&bad);
            let _ = fs::rename(path, &bad);
            empty(true)
        }
    }
}

/// Write the settings atomically.
pub(super) fn save(path: &Path, config: &DriveSyncConfig) -> io::Result<()> {
    let text = serde_json::to_vec_pretty(config).map_err(io::Error::other)?;
    write_atomic(path, &text)
}

/// Temp file, `sync_all`, rename: a crash leaves the old file or the new one, never half of one.
pub(super) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut name = path.as_os_str().to_owned();
    name.push(".tmp");
    let tmp = PathBuf::from(name);
    let mut file = File::create(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

#[derive(Default, Serialize, Deserialize)]
struct Local {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    guid_paths: BTreeMap<String, String>,
}

/// The per-PC cache of volume GUID paths by drive id. Losing it costs a re-identification.
pub(super) fn load_guids(path: &Path) -> BTreeMap<String, String> {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Local>(&bytes).ok())
        .map(|local| local.guid_paths)
        .unwrap_or_default()
}

/// Write the per-PC cache.
pub(super) fn save_guids(path: &Path, guids: &BTreeMap<String, String>) -> io::Result<()> {
    let local = Local {
        version: 1,
        guid_paths: guids.clone(),
    };
    write_atomic(
        path,
        &serde_json::to_vec_pretty(&local).map_err(io::Error::other)?,
    )
}

/// How a run ended, stored with the report.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Status {
    /// Everything done.
    Done,
    /// Done, some files failed.
    Errors,
    /// Stopped by the user.
    Cancelled,
    /// The drive went away.
    Removed,
    /// No room.
    NoSpace,
    /// A person has to review the plan.
    Review,
    /// Failed.
    Failed,
}

/// The last run of one job, as `drive-sync/last/<drive-id>.json` keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LastRun {
    /// Job id.
    pub job: String,
    /// Job name.
    pub name: String,
    /// When it ended, unix milliseconds.
    pub finished_ms: u64,
    /// How it ended.
    pub status: Status,
    /// A sentence for statuses that need one.
    pub detail: String,
    /// New and updated files.
    pub files: usize,
    /// Bytes of those files.
    pub bytes: u64,
    /// Files moved to the archive.
    pub archived: usize,
    /// Conflicts.
    pub conflicts: usize,
    /// Skipped files.
    pub skipped: usize,
    /// Failed files and the OS text, at most 200.
    pub errors: Vec<(String, String)>,
    /// The dated archive folder.
    pub archive_dir: Option<String>,
}

fn millis(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |span| span.as_millis() as u64)
}

/// Summarize a report for the file and the UI.
pub(crate) fn summarize(name: &str, report: &RunReport) -> LastRun {
    let (status, detail) = match &report.outcome {
        Outcome::Done => (Status::Done, String::new()),
        Outcome::DoneWithErrors => (Status::Errors, String::new()),
        Outcome::Cancelled => (Status::Cancelled, String::new()),
        Outcome::DriveRemoved => (Status::Removed, String::new()),
        Outcome::NoSpace { needed, free } => (
            Status::NoSpace,
            format!("{needed} bytes are needed and {free} are free"),
        ),
        Outcome::NeedsReview(reason) => (Status::Review, super::ui_drive::review_text(reason)),
        Outcome::Failed(text) => (Status::Failed, text.clone()),
    };
    let totals = &report.totals;
    LastRun {
        job: report.job.clone(),
        name: name.to_owned(),
        finished_ms: millis(report.finished),
        status,
        detail,
        files: totals.copy_files + totals.update_files,
        bytes: totals.copy_bytes + totals.update_bytes,
        archived: report.archived,
        conflicts: totals.conflicts,
        skipped: totals.skipped,
        errors: report
            .errors
            .iter()
            .take(200)
            .map(|(rel, text)| (rel.0.clone(), text.clone()))
            .collect(),
        archive_dir: report
            .archive_dir
            .as_ref()
            .map(|dir| dir.display().to_string()),
    }
}

/// Keep the newest report per job.
pub(crate) fn merge_last(all: &mut Vec<LastRun>, run: LastRun) {
    all.retain(|old| old.job != run.job);
    all.push(run);
}

/// Read the reports of a drive.
pub(super) fn load_last(dir: &Path, drive: &str) -> Vec<LastRun> {
    fs::read(dir.join(format!("{drive}.json")))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Write the reports of a drive.
pub(super) fn save_last(dir: &Path, drive: &str, runs: &[LastRun]) -> io::Result<()> {
    let text = serde_json::to_vec_pretty(runs).map_err(io::Error::other)?;
    write_atomic(&dir.join(format!("{drive}.json")), &text)
}

/// `app_data/logs/drive-sync.log`, rotating at 2 MiB, keeping one older file.
#[derive(Clone, Debug, Default)]
pub(super) struct Log {
    path: Option<PathBuf>,
}

impl Log {
    /// A log at `path`; `None` writes nothing (tests, fake mode).
    pub(super) fn new(path: Option<PathBuf>) -> Self {
        Self { path }
    }

    /// Append one event with a UTC timestamp. Paths in `text` are relative to the job root.
    pub(super) fn line(&self, text: &str) {
        let Some(path) = &self.path else {
            return;
        };
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if fs::metadata(path).is_ok_and(|meta| meta.len() >= LOG_MAX) {
            let mut old = path.as_os_str().to_owned();
            old.push(".1");
            let _ = fs::remove_file(PathBuf::from(&old));
            let _ = fs::rename(path, PathBuf::from(old));
        }
        let clean = text.replace(['\r', '\n'], " ");
        let line = format!("{} {clean}\n", stamp(millis(SystemTime::now())));
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = file.write_all(line.as_bytes());
        }
    }
}

/// `2026-12-10 14:02:12Z` from unix milliseconds.
pub(super) fn stamp(ms: u64) -> String {
    let secs = (ms / 1000) as i64;
    let (year, month, day) = civil(secs.div_euclid(86_400));
    let rest = secs.rem_euclid(86_400);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// Civil date of a day count since 1970-01-01 (proleptic Gregorian).
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}
