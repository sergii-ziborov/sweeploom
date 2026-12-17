//! Connected volumes for "Add drive" (read through `sweeploom-disks`, H.4) and the marker written
//! to a drive when it is added (B.2).

use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::json;
use sweeploom_disks::{BitLocker, DiskSnapshot, FsKind, Platform};
use sweeploom_drivesync::{DriveConfig, DriveKey};

use super::super::config_rules::{new_id, new_marker};

/// The marker of a drive that is matched by serial number only.
const NO_MARKER: &str = "00000000-0000-0000-0000-000000000000";

/// A volume offered by "Add drive".
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VolumeChoice {
    /// `\\?\Volume{GUID}\`.
    pub guid: String,
    /// Volume label.
    pub label: String,
    /// Drive letter, display only.
    pub letter: Option<char>,
    /// File system name.
    pub fs: String,
    /// Size in bytes.
    pub total: u64,
    /// Free bytes.
    pub free: u64,
    /// BitLocker state.
    pub bitlocker: BitLocker,
    /// On a removable disk.
    pub removable: bool,
}

impl VolumeChoice {
    /// "BACKUP-64 \u{b7} E: \u{b7} exFAT \u{b7} 64 GB \u{b7} 31 GB free".
    pub(crate) fn menu_text(&self) -> String {
        let bytes = crate::format::format_bytes;
        let letter = self
            .letter
            .map_or(String::new(), |c| format!(" \u{b7} {c}:"));
        let name = if self.label.is_empty() {
            "No label"
        } else {
            &self.label
        };
        format!(
            "{name}{letter} \u{b7} {} \u{b7} {} \u{b7} {} free",
            self.fs,
            bytes(self.total),
            bytes(self.free)
        )
    }
}

/// A drive ready to be saved.
pub(crate) struct Added {
    /// The new settings entry, with no jobs.
    pub config: DriveConfig,
    /// The volume's GUID path on this PC.
    pub guid: String,
    /// Free bytes when it was added, for the info line.
    pub free: u64,
}

fn platform() -> Platform {
    if cfg!(windows) {
        Platform::Windows
    } else if cfg!(target_os = "macos") {
        if crate::edition::STORE {
            Platform::MacStore
        } else {
            Platform::MacFull
        }
    } else {
        Platform::Linux
    }
}

/// Read the volumes now. Runs on the worker, never on the UI thread.
pub(super) fn list(taken: &[String]) -> Result<Vec<VolumeChoice>, String> {
    let snapshot = sweeploom_disks::backend(platform())
        .snapshot()
        .map_err(|e| e.to_string())?;
    Ok(from_snapshot(&snapshot, taken))
}

/// Mounted, non-system volumes that are not configured yet; removable disks first.
pub(super) fn from_snapshot(snapshot: &DiskSnapshot, taken: &[String]) -> Vec<VolumeChoice> {
    let mut out = Vec::new();
    for disk in snapshot.disks.iter().filter(|disk| !disk.system_disk) {
        for volume in disk
            .partitions
            .iter()
            .filter_map(|part| part.volume.as_ref())
        {
            let flags = volume.flags;
            let mounted = !volume.letters.is_empty() || !volume.mount_points.is_empty();
            let readable = !matches!(volume.fs, FsKind::Raw | FsKind::Unreadable)
                || volume.bitlocker == BitLocker::Locked;
            if flags.boot || flags.system || flags.app || flags.pagefile || !mounted || !readable {
                continue;
            }
            if taken.contains(&volume.id.0) {
                continue;
            }
            out.push(VolumeChoice {
                guid: volume.id.0.clone(),
                label: volume.label.clone(),
                letter: volume.letters.first().copied(),
                fs: volume.fs_name.clone(),
                total: volume.total,
                free: volume.free,
                bitlocker: volume.bitlocker,
                removable: disk.removable,
            });
        }
    }
    out.sort_by_key(|choice| (!choice.removable, choice.letter));
    out
}

/// Identify the volume, write its marker (unless `key_only`) and build the settings entry.
pub(super) fn add(volume: &VolumeChoice, key_only: bool) -> Result<Added, String> {
    let ident = sweeploom_devices::identify(&volume.guid)
        .map_err(|error| format!("The drive could not be read: {error}"))?;
    if ident.locked {
        let manager = crate::os_words::file_manager();
        return Err(format!("Unlock the drive in {manager} first."));
    }
    let serial = ident
        .serial
        .ok_or("The drive has no serial number, so SweepLoom could not recognize it later.")?;
    let marker = if key_only {
        NO_MARKER.to_owned()
    } else {
        write_marker(&volume.guid, &ident.label)?
    };
    let key: DriveKey = serde_json::from_value(json!({
        "serial": serial, "marker": marker, "label": ident.label, "fs": ident.fs,
        "size": ident.size, "serial_only": key_only,
    }))
    .map_err(|error| error.to_string())?;
    let name = if ident.label.is_empty() {
        "Drive".to_owned()
    } else {
        ident.label.clone()
    };
    let config = DriveConfig {
        id: new_id('d'),
        name,
        key,
        root_dir: "SweepLoom Sync".to_owned(),
        auto_start: !key_only,
        lock_on_removal: false,
        lock_vault_on_removal: true,
        jobs: Vec::new(),
    };
    Ok(Added {
        config,
        guid: volume.guid.clone(),
        free: volume.free,
    })
}

/// `<guid>\.sweeploom-sync\drive.json`. A marker that is already there is kept, so the same drive
/// is recognized on every PC.
fn write_marker(guid: &str, label: &str) -> Result<String, String> {
    let dir = Path::new(guid).join(".sweeploom-sync");
    let file = dir.join("drive.json");
    let sentence =
        |error: std::io::Error| format!("SweepLoom could not write to the drive: {error}");
    if let Some(found) = fs::read(&file)
        .ok()
        .and_then(|bytes| existing_marker(&bytes))
    {
        return Ok(found);
    }
    fs::create_dir_all(&dir).map_err(sentence)?;
    let marker = new_marker();
    let created = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let body = json!({ "version": 1, "marker": marker, "label": label, "created_ms": created });
    let bytes = serde_json::to_vec_pretty(&body).map_err(|error| error.to_string())?;
    super::super::config_io::write_atomic(&file, &bytes).map_err(sentence)?;
    let _ = sweeploom_devices::set_hidden(&dir);
    Ok(marker)
}

fn existing_marker(bytes: &[u8]) -> Option<String> {
    let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let marker = value.get("marker")?.as_str()?;
    (marker.len() == 36 && marker != NO_MARKER).then(|| marker.to_owned())
}

#[cfg(test)]
mod tests {
    use sweeploom_disks::DiskBackend;

    use super::*;

    #[test]
    fn the_add_menu_lists_user_volumes_only_removable_first() {
        let snapshot = sweeploom_disks::fake::FakeBackend::new()
            .snapshot()
            .unwrap();
        let all = from_snapshot(&snapshot, &[]);
        assert!(!all.is_empty());
        assert!(
            all.iter().all(|v| v.letter != Some('C')),
            "the system volume is never offered"
        );
        let taken = vec![all[0].guid.clone()];
        let rest = from_snapshot(&snapshot, &taken);
        assert_eq!(rest.len(), all.len() - 1);
        assert!(rest.iter().all(|v| v.guid != taken[0]));
    }

    /// A USB NVMe enclosure as this PC reports it: bus USB, one exFAT data volume with a letter.
    fn usb_data_disk(removable: bool) -> (DiskSnapshot, String) {
        let mut snapshot = sweeploom_disks::fake::FakeBackend::new()
            .snapshot()
            .unwrap();
        let disk = snapshot
            .disks
            .iter_mut()
            .find(|disk| !disk.system_disk)
            .unwrap();
        disk.bus = sweeploom_disks::Bus::Usb;
        disk.removable = removable;
        disk.partitions.retain(|part| part.volume.is_some());
        disk.partitions.truncate(1);
        let volume = disk.partitions[0].volume.as_mut().unwrap();
        volume.fs = FsKind::ExFat;
        volume.fs_name = "exFAT".to_owned();
        volume.letters = vec!['D'];
        volume.flags = sweeploom_disks::VolFlags::default();
        let guid = volume.id.0.clone();
        (snapshot, guid)
    }

    #[test]
    fn a_usb_drive_that_reports_fixed_media_is_offered_unless_it_is_added() {
        for removable in [true, false] {
            let (snapshot, guid) = usb_data_disk(removable);
            let offered = from_snapshot(&snapshot, &[]);
            let choice = offered.iter().find(|v| v.guid == guid).expect("offered");
            assert_eq!((choice.letter, choice.fs.as_str()), (Some('D'), "exFAT"));
            assert_eq!(choice.removable, removable);
            let rest = from_snapshot(&snapshot, std::slice::from_ref(&guid));
            assert!(
                rest.iter().all(|v| v.guid != guid),
                "an added drive is left out"
            );
        }
    }

    #[test]
    fn markers_are_uuids_and_an_existing_one_is_kept() {
        let marker = new_marker();
        assert_eq!(marker.len(), 36);
        assert_eq!(marker.as_bytes()[14], b'4');
        let text = format!("{{\"version\":1,\"marker\":\"{marker}\"}}");
        assert_eq!(existing_marker(text.as_bytes()), Some(marker));
        assert_eq!(existing_marker(b"not json"), None);
        let nil = format!("{{\"marker\":\"{NO_MARKER}\"}}");
        assert_eq!(existing_marker(nil.as_bytes()), None);
    }

    #[test]
    fn a_marker_is_written_once_below_a_plain_folder() {
        let root = std::env::temp_dir().join(format!("sl-b3-marker-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let guid = root.display().to_string();
        let first = write_marker(&guid, "KEY").unwrap();
        let second = write_marker(&guid, "KEY").unwrap();
        assert_eq!(first, second);
        let _ = fs::remove_dir_all(&root);
    }
}
