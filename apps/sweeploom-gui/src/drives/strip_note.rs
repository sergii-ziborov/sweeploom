//! What the page does with the worker's report on older vault copies of a drive: log it, warn about
//! a copy that could not be rewritten, and remember that a copy was, so the vault screen can offer
//! the key rotation once.

use sweeploom_drivesync::StripReport;

use super::Drives;
use super::flow::toast;
use crate::theme::Tone;

/// Damaged copies stay as they are on every arrival; they are logged but never toasted.
const DAMAGED_END: &str = ".damaged.json";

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
    drives.log.line(&format!(
        "vault copies without Windows Hello data drive={name} rewritten={} failed={}",
        report.rewritten,
        report.failed.len()
    ));
    for (file, text) in &report.failed {
        drives.log.line(&format!(
            "warn vault copy not rewritten drive={name} file={file}: {text}"
        ));
    }
    drives.stripped += report.rewritten;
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
