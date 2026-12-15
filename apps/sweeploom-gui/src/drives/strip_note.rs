//! The strip of older vault files on a drive: queued once per arrival of a sure drive, then what
//! the page does with the worker's report: log it, warn about a file that could not be
//! rewritten, and remember that one was, so the vault screen can offer the key rotation once.

use sweeploom_drivesync::StripReport;

use super::Drives;
use super::flow::toast;
use super::worker::{Cmd, Target};
use crate::theme::Tone;

/// Damaged copies stay as they are on every arrival; they are logged but never toasted.
const DAMAGED_END: &str = ".damaged.json";

/// Queue the strip of a drive the guard just found sure, jobs or not, settings problem or not:
/// the whole sync folder is walked, so no job needs to name a folder. The live vault file goes
/// along so its folder is never touched when it is on this drive.
pub(super) fn request_strip(drives: &mut Drives, id: &str) {
    let (Some(drive), Some(guid)) = (drives.drive(id).cloned(), drives.guids.get(id).cloned())
    else {
        return;
    };
    let target = Target {
        guid,
        root_dir: drive.root_dir.clone(),
        fs: drive.key.fs.clone(),
        vault: (drives.vault_file)(),
    };
    let drive = id.to_owned();
    drives.worker.submit(Cmd::Strip { drive, target }, false);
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
    for folder in &report.skipped {
        drives.log.line(&format!(
            "vault copies: live vault folder left alone drive={name} folder={folder}"
        ));
    }
    for (folder, text) in &report.unlisted {
        drives.log.line(&format!(
            "warn vault copies: folder not checked, tried again next time drive={name} folder={folder}: {text}"
        ));
    }
    if report.stopped {
        drives
            .log
            .line(&format!("vault copies: check stopped drive={name}"));
    }
    let settled = report.parts_removed + report.parts_restored;
    if report.rewritten == 0 && settled == 0 && report.failed.is_empty() {
        return;
    }
    drives.log.line(&format!(
        "vault copies without Windows Hello data drive={name} rewritten={} parts-removed={} parts-with-hello={} parts-restored={} failed={}",
        report.rewritten,
        report.parts_removed,
        report.parts_hello,
        report.parts_restored,
        report.failed.len()
    ));
    for (file, text) in &report.failed {
        drives.log.line(&format!(
            "warn vault copy not rewritten drive={name} file={file}: {text}"
        ));
    }
    // Only Hello data that was on the drive counts: a part file of a rewrite held none.
    drives.stripped += report.rewritten + report.parts_hello;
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
