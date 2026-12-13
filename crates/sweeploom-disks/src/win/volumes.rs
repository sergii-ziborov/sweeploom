//! Volume enumeration: letters, labels, file systems, space. Owner: D1.
//!
//! The pure helpers (id normalization, extents, file-system names) compile on every OS.
//! The enumeration uses `FindFirstVolumeW` and the volume information calls; it never opens a
//! volume with more than access 0 and skips volumes that sit on no disk (optical drives).

use std::path::PathBuf;

use super::handle::{i64_at, u32_at};
use crate::DiskError;
use crate::model_volume::{BitLocker, FsKind, VolFlags, Volume, VolumeId};

/// A volume with the disk extents it occupies: `(disk number, offset, length)`.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// The volume, flags not yet set.
    pub volume: Volume,
    /// Where it sits. More than one entry means a spanned or dynamic volume.
    pub extents: Vec<(u32, u64, u64)>,
}

/// File system family from the name Windows reports.
#[must_use]
pub fn fs_kind(name: &str) -> FsKind {
    match name.to_ascii_uppercase().as_str() {
        "NTFS" => FsKind::Ntfs,
        "REFS" => FsKind::Refs,
        "FAT32" => FsKind::Fat32,
        "FAT" | "FAT16" | "FAT12" => FsKind::Fat,
        "EXFAT" => FsKind::ExFat,
        "RAW" => FsKind::Raw,
        _ => FsKind::Other,
    }
}

/// `\\?\Volume{guid}\` with a lowercase guid, whatever case or form the OS used.
#[must_use]
pub fn normalize_id(raw: &str) -> VolumeId {
    const PREFIX: &str = r"\\?\Volume{";
    let mut text = match raw.get(..PREFIX.len()) {
        Some(head) if head.eq_ignore_ascii_case(PREFIX) => {
            format!("{PREFIX}{}", raw[PREFIX.len()..].to_ascii_lowercase())
        }
        _ => raw.to_owned(),
    };
    if !text.ends_with('\\') {
        text.push('\\');
    }
    VolumeId(text)
}

/// The path to open for queries: the id without its trailing backslash.
#[must_use]
pub fn open_path(id: &VolumeId) -> String {
    id.0.trim_end_matches('\\').to_owned()
}

/// The id has the shape `\\?\Volume{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}\`.
#[must_use]
pub fn is_volume_id(id: &str) -> bool {
    let Some(rest) = id.strip_prefix(r"\\?\Volume{") else {
        return false;
    };
    let Some(guid) = rest.strip_suffix("}\\") else {
        return false;
    };
    guid.len() == 36
        && guid.chars().enumerate().all(|(index, c)| match index {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        })
}

/// Drive letter of a path such as `C:\`.
#[must_use]
pub fn letter_of(path: &str) -> Option<char> {
    let mut chars = path.chars();
    let letter = chars.next()?;
    (letter.is_ascii_alphabetic() && chars.next() == Some(':') && chars.as_str() == "\\")
        .then(|| letter.to_ascii_uppercase())
}

/// `VOLUME_DISK_EXTENTS`: `(disk number, starting offset, length)` per extent.
pub fn parse_disk_extents(bytes: &[u8]) -> Result<Vec<(u32, u64, u64)>, DiskError> {
    let count = u32_at(bytes, 0)? as usize;
    (0..count)
        .map(|index| {
            let at = 8 + index * 24;
            Ok((
                u32_at(bytes, at)?,
                i64_at(bytes, at + 8)?.max(0) as u64,
                i64_at(bytes, at + 16)?.max(0) as u64,
            ))
        })
        .collect()
}

/// A volume that could not be read (locked BitLocker, damaged): no file system, no space.
#[must_use]
pub fn unreadable(id: VolumeId, label: String, paths: &[String]) -> Volume {
    let mut volume = readable(id, label, "", paths);
    volume.fs = FsKind::Unreadable;
    volume.fs_name = "Unreadable".to_owned();
    volume
}

/// A volume with `fs_name`, letters and mount points from `paths`, space left at 0.
#[must_use]
pub fn readable(id: VolumeId, label: String, fs_name: &str, paths: &[String]) -> Volume {
    Volume {
        id,
        letters: paths.iter().filter_map(|path| letter_of(path)).collect(),
        mount_points: paths.iter().map(PathBuf::from).collect(),
        label,
        fs: fs_kind(fs_name),
        fs_name: fs_name.to_owned(),
        cluster: 0,
        total: 0,
        free: 0,
        flags: VolFlags::default(),
        bitlocker: BitLocker::Unknown,
    }
}

/// Every volume the OS knows, with letters, label, file system and space.
#[cfg(windows)]
pub fn list() -> Result<Vec<Volume>, DiskError> {
    Ok(list_with_extents()?.into_iter().map(|f| f.volume).collect())
}

/// Windows only.
#[cfg(not(windows))]
pub fn list() -> Result<Vec<Volume>, DiskError> {
    Err(DiskError::Unsupported("Windows only"))
}

/// Windows only.
#[cfg(not(windows))]
pub fn list_with_extents() -> Result<Vec<Found>, DiskError> {
    Err(DiskError::Unsupported("Windows only"))
}

/// Volumes with their disk extents. Volumes on no disk (optical, network) are left out.
#[cfg(windows)]
pub fn list_with_extents() -> Result<Vec<Found>, DiskError> {
    list_checked().map(|(found, _)| found)
}

/// Like `list_with_extents`, with the number of volumes whose place on disk could not be
/// read (locked by another program, refused). Their partitions look empty but are not.
#[cfg(windows)]
pub fn list_checked() -> Result<(Vec<Found>, usize), DiskError> {
    let mut found = Vec::new();
    let mut unplaced = 0;
    for name in sys::volume_names()? {
        let id = normalize_id(&name);
        let extents = match sys::extents(&id) {
            Ok(Some(extents)) => extents,
            Ok(None) => continue,
            Err(_) => {
                unplaced += 1;
                continue;
            }
        };
        let paths = sys::paths_of(&name);
        let volume = match sys::information(&name) {
            Some((label, fs_name, read_only)) => {
                let mut volume = readable(id, label, &fs_name, &paths);
                volume.flags.read_only = read_only;
                let (total, free) = sys::space(&name);
                volume.total = total;
                volume.free = free;
                volume.cluster = sys::cluster_bytes(&name);
                volume
            }
            None => unreadable(id, String::new(), &paths),
        };
        found.push(Found { volume, extents });
    }
    Ok((found, unplaced))
}

/// The volume a path lives on.
#[cfg(windows)]
#[must_use]
pub fn volume_of_path(path: &std::path::Path) -> Option<VolumeId> {
    sys::volume_of(&path.to_string_lossy())
}

/// Bytes per cluster and cluster count of a volume.
#[cfg(windows)]
#[must_use]
pub fn geometry(id: &VolumeId) -> Option<(u32, u64)> {
    sys::geometry(&id.0)
}

#[cfg(windows)]
#[path = "volumes_sys.rs"]
pub(super) mod sys;
