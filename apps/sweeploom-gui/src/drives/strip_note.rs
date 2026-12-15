//! The strip of older vault files on a drive: queued once per arrival of a sure drive, then what
//! the page does with the worker's report: log it, warn about a file that could not be
//! rewritten, and remember that one was, so the vault screen can offer the key rotation once.

use sweeploom_drivesync::StripReport;

use super::Drives;
use super::config_rules;
use super::flow::toast;
use super::worker::{Cmd, Target};
use crate::theme::Tone;

/// Damaged copies stay as they are on every arrival; they are logged but never toasted.
const DAMAGED_END: &str = ".damaged.json";

/// Queue the strip of a drive the guard just found sure, jobs or not. A drive whose settings
/// have a problem still gets its Vault job copies and archive checked, but no job folder.
pub(super) fn request_strip(drives: &mut Drives, id: &str) {
    let (Some(drive), Some(guid)) = (drives.drive(id).cloned(), drives.guids.get(id).cloned())
    else {
        return;
    };
    let jobs = if config_rules::problem(&drive).is_none() {
        drive.jobs.clone()
    } else {
        Vec::new()
    };
    let target = Target {
        guid,
        root_dir: drive.root_dir.clone(),
        fs: drive.key.fs.clone(),
        vault: None,
    };
    let drive = id.to_owned();
    drives.worker.submit(
        Cmd::Strip {
            drive,
            target,
            jobs,
        },
        false,
    );
}

pub(super) fn on_stripped(drives: &mut Drives, drive: &str, result: Result<StripReport, String>) {
    let name = drives
        .drive(drive)
        .map_or_else(|| drive.to_owned(), |d| d.name.clone());
    let report = match result {
        Ok(report) => report,
        Err(text) => {
            drives.log.line(&format!(
                "warn vault copies not checked drive={name}: {text}"
            ));
            return;
        }
    };
    if report.rewritten == 0 && report.parts_removed == 0 && report.failed.is_empty() {
        return;
    }
    drives.log.line(&format!(
        "vault copies without Windows Hello data drive={name} rewritten={} parts-removed={} failed={}",
        report.rewritten,
        report.parts_removed,
        report.failed.len()
    ));
    for (file, text) in &report.failed {
        drives.log.line(&format!(
            "warn vault copy not rewritten drive={name} file={file}: {text}"
        ));
    }
    // A removed part file held the same Hello data as a rewritten copy.
    drives.stripped += report.rewritten + report.parts_removed;
    if report
        .failed
        .iter()
        .any(|(file, _)| !file.ends_with(DAMAGED_END))
    {
        toast(
            drives,
            format!(
                "Some older vault copies on {name} still hold Windows Hello data and could not be rewritten."
            ),
            Tone::Caution,
        );
    }
}
