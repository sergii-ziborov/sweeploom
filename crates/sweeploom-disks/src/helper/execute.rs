//! Running a prepared operation: guards, the PowerShell template, then reading the result
//! back. The environment map, timeouts, expected effects and result sentences are pure
//! and tested on every OS; only `execute_local` touches Windows.

use std::sync::atomic::AtomicBool;
use std::time::Duration;

use super::decide::Prepared;
use crate::DiskError;
use crate::model::{Disk, Extent, TableStyle};
use crate::model_ops::{FsChoice, OpKind, OptimizeMode, RepairMode};
use crate::model_plan::OpEvent;
use crate::model_volume::FsKind;
use crate::safety::name_of;
use crate::safety_rules::size_text;

const MIB: u64 = 1 << 20;

/// PowerShell's name of a file system choice.
#[must_use]
pub const fn fs_arg(fs: FsChoice) -> &'static str {
    match fs {
        FsChoice::Ntfs => "NTFS",
        FsChoice::ExFat => "exFAT",
        FsChoice::Fat32 => "FAT32",
    }
}

/// The variables of the shared prologue: the disk, and the extent when there is one.
#[must_use]
pub fn base_env(disk: &Disk, extent: Option<Extent>) -> Vec<(&'static str, String)> {
    let style = match disk.style {
        TableStyle::Gpt => "gpt",
        TableStyle::Mbr => "mbr",
        TableStyle::Raw => "raw",
    };
    let mut env = vec![
        ("SL_DISK", disk.id.number.to_string()),
        ("SL_DISK_ID", disk.id.unique.clone()),
        ("SL_DISK_SIZE", disk.size.to_string()),
        ("SL_STYLE", style.to_owned()),
    ];
    if let Some(extent) = extent {
        env.push(("SL_OFFSET", extent.offset.to_string()));
        env.push(("SL_SIZE", extent.size.to_string()));
    }
    env
}

/// The `SL_*` variables the template of `prepared` reads, and nothing else.
#[must_use]
pub fn env_for(prepared: &Prepared) -> Vec<(&'static str, String)> {
    let request = &prepared.request;
    let extent = match &request.op {
        OpKind::NewVolume { extent, .. } => Some(*extent),
        OpKind::Analyze | OpKind::Clone { .. } => None,
        _ => Some(request.target.extent),
    };
    let mut env = base_env(&prepared.disk, extent);
    let letter_of_part = || {
        prepared
            .part
            .as_ref()
            .and_then(|p| p.volume.as_ref())
            .and_then(|v| v.letters.first())
            .map(char::to_string)
    };
    if matches!(request.op, OpKind::Format { .. } | OpKind::Delete)
        && prepared.part.as_ref().is_some_and(|p| p.volume.is_none())
    {
        env.push(("SL_RAW", "1".to_owned()));
    }
    match &request.op {
        OpKind::Check | OpKind::Delete | OpKind::Analyze => {}
        OpKind::Repair { mode } => {
            let word = match mode {
                RepairMode::Scan => "scan",
                RepairMode::SpotFix => "spotfix",
                RepairMode::AtRestart => "restart",
            };
            env.push(("SL_MODE", word.to_owned()));
            if *mode == RepairMode::AtRestart {
                env.extend(letter_of_part().map(|l| ("SL_LETTER", l)));
            }
        }
        OpKind::Optimize { mode } => {
            let word = match mode {
                OptimizeMode::Analyze => "analyze",
                OptimizeMode::Defrag => "defrag",
                OptimizeMode::Retrim => "retrim",
            };
            env.push(("SL_MODE", word.to_owned()));
        }
        OpKind::Format {
            fs,
            label,
            quick,
            unit,
        } => {
            env.push(("SL_FS", fs_arg(*fs).to_owned()));
            env.push(("SL_LABEL", label.clone()));
            env.push(("SL_FULL", if *quick { "0" } else { "1" }.to_owned()));
            env.extend(unit.map(|u| ("SL_UNIT", u.to_string())));
        }
        OpKind::NewVolume {
            fs, label, letter, ..
        } => {
            env.push(("SL_FS", fs_arg(*fs).to_owned()));
            env.push(("SL_LABEL", label.clone()));
            env.push(("SL_FULL", "0".to_owned()));
            env.extend(letter.map(|l| ("SL_LETTER", l.to_string())));
        }
        OpKind::Resize { new_size } => env.push(("SL_NEW_SIZE", new_size.to_string())),
        OpKind::SetLetter { letter } => env.extend(letter.map(|l| ("SL_LETTER", l.to_string()))),
        OpKind::SetLabel { label } => env.push(("SL_LABEL", label.clone())),
        OpKind::Clone { destination } => {
            if let Some(destination) = destination
                .as_ref()
                .and_then(|id| prepared.disks.iter().find(|disk| &disk.id == id))
            {
                for (key, value) in base_env(destination, None) {
                    let key = match key {
                        "SL_DISK" => "SL_DEST",
                        "SL_DISK_ID" => "SL_DEST_ID",
                        "SL_DISK_SIZE" => "SL_DEST_SIZE",
                        "SL_STYLE" => "SL_DEST_STYLE",
                        other => other,
                    };
                    env.push((key, value));
                }
            }
        }
    }
    env
}

/// How long the template may run.
#[must_use]
pub fn timeout_for(op: &OpKind) -> Duration {
    let minutes = match op {
        OpKind::Check
        | OpKind::Repair {
            mode: RepairMode::Scan,
        } => 120,
        OpKind::Repair { .. } => 30,
        OpKind::Format { quick: true, .. } => 10,
        OpKind::Format { quick: false, .. } => 72 * 60,
        OpKind::Resize { .. } => 120,
        OpKind::NewVolume { .. } => 15,
        OpKind::Optimize { .. } => 12 * 60,
        OpKind::Analyze => 30,
        OpKind::SetLetter { .. } | OpKind::SetLabel { .. } => 5,
        OpKind::Delete => 10,
        OpKind::Clone { .. } => 24 * 60,
    };
    Duration::from_secs(minutes * 60)
}

const fn fs_of(choice: FsChoice) -> FsKind {
    match choice {
        FsChoice::Ntfs => FsKind::Ntfs,
        FsChoice::ExFat => FsKind::ExFat,
        FsChoice::Fat32 => FsKind::Fat32,
    }
}

/// Check that `after` (the target disk read again) shows what the operation should have
/// done. `Err` carries what is wrong.
pub fn expected(prepared: &Prepared, after: Option<&Disk>) -> Result<(), String> {
    let after = after.ok_or("the disk is gone")?;
    let at = prepared.request.target.extent;
    let near = |a: u64, b: u64| a.abs_diff(b) <= MIB;
    let find = |offset: u64| {
        after
            .partitions
            .iter()
            .find(|p| near(p.extent.offset, offset))
    };
    let volume = || find(at.offset).and_then(|p| p.volume.as_ref());
    let ok = match &prepared.request.op {
        OpKind::Delete => find(at.offset).is_none(),
        OpKind::Resize { new_size } => {
            find(at.offset).is_some_and(|p| near(p.extent.size, *new_size))
        }
        OpKind::NewVolume { extent, .. } => find(extent.offset).is_some(),
        OpKind::Format { fs, label, .. } => {
            volume().is_some_and(|v| v.fs == fs_of(*fs) && &v.label == label)
        }
        OpKind::SetLabel { label } => volume().is_some_and(|v| &v.label == label),
        OpKind::SetLetter { letter } => {
            volume().is_some_and(|v| v.letters.first().copied() == *letter)
        }
        OpKind::Check
        | OpKind::Repair { .. }
        | OpKind::Optimize { .. }
        | OpKind::Analyze
        | OpKind::Clone { .. } => true,
    };
    if ok {
        Ok(())
    } else {
        Err("Windows reported success but the layout is not what was expected; check Disk Management.".to_owned())
    }
}

/// The result sentence for the Done state.
#[must_use]
pub fn done_text(prepared: &Prepared, after: Option<&Disk>) -> String {
    let name = prepared
        .part
        .as_ref()
        .map_or_else(|| format!("Disk {}", prepared.disk.id.number), name_of);
    let free: u64 = after.map_or(0, |d| d.free.iter().map(|g| g.size).max().unwrap_or(0));
    let number = prepared.disk.id.number;
    match &prepared.request.op {
        OpKind::Delete => format!(
            "Deleted {name}. {} of free space on Disk {number}.",
            size_text(free)
        ),
        OpKind::Format { fs, .. } => format!("Formatted {name} as {}.", fs_arg(*fs)),
        OpKind::Resize { new_size } => format!("{name} is now {}.", size_text(*new_size)),
        OpKind::NewVolume { extent, letter, .. } => {
            let shown = letter.map_or_else(|| "the new volume".to_owned(), |l| format!("{l}:"));
            format!("Created {shown} ({}).", size_text(extent.size))
        }
        OpKind::SetLetter { letter: Some(l) } => format!("{name} is now {l}:."),
        OpKind::SetLetter { letter: None } => format!("Removed the letter of {name}."),
        OpKind::SetLabel { label } => format!("Renamed {name} to \u{201c}{label}\u{201d}."),
        OpKind::Check => format!("Checked {name}."),
        OpKind::Repair {
            mode: RepairMode::AtRestart,
        } => format!("Windows checks {name} when it starts."),
        OpKind::Repair { .. } => format!("Repaired {name}."),
        OpKind::Optimize { .. } => format!("Optimized {name}."),
        OpKind::Analyze => format!("Read the details of Disk {number}."),
        OpKind::Clone { destination } => {
            let destination = destination
                .as_ref()
                .map_or_else(|| "?".to_owned(), |id| id.number.to_string());
            format!("Cloned Disk {number} to Disk {destination} and flushed the copy.")
        }
    }
}

/// The failure sentence when the template did not finish. After the Run phase started,
/// the layout may have changed, and the GUI reads it again.
#[must_use]
pub fn failure_text(error: &DiskError) -> String {
    let what = match error {
        DiskError::Cancelled => "Cancelled.".to_owned(),
        DiskError::Timeout => "Windows took too long; the operation was stopped.".to_owned(),
        DiskError::Helper { text, .. } => text.clone(),
        other => other.to_string(),
    };
    format!("{what} The layout may have changed; it was read again.")
}

/// Failure text with operation-specific recovery information.
#[must_use]
pub fn failure_text_for(op: &OpKind, error: &DiskError) -> String {
    let mut text = failure_text(error);
    if matches!(op, OpKind::Clone { .. }) {
        text.push_str(" The destination may contain a partial clone and may be offline.");
    }
    text
}

/// Convert the copy template's byte counters into truthful GUI progress.
#[must_use]
pub fn clone_progress(value: &serde_json::Value) -> Option<OpEvent> {
    if value.get("kind")?.as_str()? != "clone_progress" {
        return None;
    }
    let done = value.get("done")?.as_u64()?;
    let total = value.get("total")?.as_u64()?;
    if total == 0 || done > total {
        return None;
    }
    Some(OpEvent::Progress {
        pct: Some(done as f32 * 100.0 / total as f32),
        text: format!("Copied {} of {}", size_text(done), size_text(total)),
    })
}

/// The log line for the Run phase: the cmdlet and where it acts.
#[must_use]
pub fn run_line(prepared: &Prepared) -> String {
    let number = prepared.disk.id.number;
    if let OpKind::Clone {
        destination: Some(destination),
    } = &prepared.request.op
    {
        return format!(
            "Clone Disk {number} to Disk {} in 8 MiB blocks",
            destination.number
        );
    }
    let at: Extent = prepared.request.target.extent;
    let cmdlet = match &prepared.request.op {
        OpKind::Check => "Repair-Volume -Scan",
        OpKind::Repair { .. } => "Repair-Volume",
        OpKind::Optimize { .. } => "Optimize-Volume",
        OpKind::Format { .. } => "Format-Volume",
        OpKind::Delete => "Remove-Partition",
        OpKind::NewVolume { .. } => "New-Partition",
        OpKind::Resize { .. } => "Resize-Partition",
        OpKind::SetLetter { .. } => "Set-Partition",
        OpKind::SetLabel { .. } => "Set-Volume",
        OpKind::Analyze => "Get-StorageReliabilityCounter",
        OpKind::Clone { .. } => "Clone disk",
    };
    format!("{cmdlet} disk {number} offset {}", size_text(at.offset))
}

/// Run `prepared` in this process (the helper, or the elevated VHDX test): guards, the
/// template and the Verify read. Emits phases, progress and log lines; returns `Done`, or
/// `Blocked` when a guard refuses before anything ran.
pub fn execute_local(
    prepared: &Prepared,
    emit: &mut dyn FnMut(OpEvent),
    cancel: &AtomicBool,
) -> OpEvent {
    #[cfg(windows)]
    {
        super::run_win::execute(prepared, emit, cancel)
    }
    #[cfg(not(windows))]
    {
        let _ = (prepared, emit, cancel);
        OpEvent::Done {
            ok: false,
            text: "Disk changes are Windows only.".to_owned(),
            analysis: None,
            fingerprint_after: None,
        }
    }
}
