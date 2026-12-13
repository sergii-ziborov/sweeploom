//! macOS reads that are not pure: the Mac App Store edition, `getfsstat`, `diskutil` and `plutil`.
//! Owner: D1.

use std::path::PathBuf;

use super::{MacInfo, is_boot, parse};
use crate::DiskError;
use crate::model::{
    Bus, Disk, DiskId, DiskSnapshot, Extent, Media, PartKind, Partition, TableStyle,
};
use crate::model_more::{DiskHealth, HealthStatus};
use crate::model_volume::{BitLocker, FsKind, HostFacts, Platform, VolFlags, Volume, VolumeId};

/// One mounted file system, from `getfsstat`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FsRow {
    /// Mount point.
    pub mount: PathBuf,
    /// Device name, "/dev/disk3s1".
    pub device: String,
    /// File system type name, "apfs".
    pub fstype: String,
    /// Total bytes.
    pub total: u64,
    /// Free bytes.
    pub free: u64,
    /// Mounted read-only.
    pub read_only: bool,
}

/// The Mac App Store edition's snapshot: mounted volumes as one pseudo-disk, no offsets that
/// mean anything (they are laid end to end).
#[must_use]
pub fn build_store(rows: &[FsRow]) -> DiskSnapshot {
    let mut cursor = 0_u64;
    let partitions: Vec<Partition> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let extent = Extent::new(cursor, row.total);
            cursor += row.total;
            let label = row.mount.file_name().map_or_else(
                || "Macintosh HD".to_owned(),
                |n| n.to_string_lossy().into_owned(),
            );
            Partition {
                number: index as u32 + 1,
                extent,
                kind: PartKind::Basic,
                type_id: String::new(),
                guid: None,
                name: String::new(),
                attributes: 0,
                volume: Some(Volume {
                    id: VolumeId(row.device.clone()),
                    letters: Vec::new(),
                    mount_points: vec![row.mount.clone()],
                    label,
                    fs: match row.fstype.as_str() {
                        "msdos" => FsKind::Fat32,
                        "exfat" => FsKind::ExFat,
                        "ntfs" => FsKind::Ntfs,
                        _ => FsKind::Other,
                    },
                    fs_name: row.fstype.to_ascii_uppercase(),
                    cluster: 0,
                    total: row.total,
                    free: row.free,
                    flags: VolFlags {
                        boot: is_boot(&row.mount),
                        read_only: row.read_only,
                        ..VolFlags::default()
                    },
                    bitlocker: BitLocker::Unknown,
                }),
            }
        })
        .collect();
    let boot = partitions
        .iter()
        .filter_map(|p| p.volume.as_ref())
        .find(|v| v.flags.boot)
        .map(|v| v.id.clone());
    let disk = Disk {
        id: DiskId {
            number: 0,
            unique: "store:mounted".to_owned(),
        },
        model: "Mounted volumes".to_owned(),
        serial: None,
        firmware: None,
        bus: Bus::Other("mounted".to_owned()),
        media: Media::Unknown,
        size: cursor,
        sector: 512,
        physical_sector: None,
        style: TableStyle::Raw,
        removable: false,
        read_only: false,
        offline: false,
        managed: None,
        system_disk: boot.is_some(),
        trim: None,
        seek_penalty: None,
        partitions,
        free: Vec::new(),
        error: None,
    };
    DiskSnapshot {
        host: HostFacts {
            boot_volume: boot.clone(),
            app_volumes: Vec::new(),
            profile_volume: boot,
            pagefile_volumes: Vec::new(),
            battery: None,
            platform: Platform::MacStore,
            volumes_incomplete: false,
        },
        disks: vec![disk],
        taken_ms: crate::win::read::now_ms(),
        elevated: false,
        notes: Vec::new(),
    }
}

/// Health from `diskutil info`: the S.M.A.R.T. verdict, when the disk gives one.
#[must_use]
pub fn health_of(disk: &DiskId, info: &MacInfo) -> DiskHealth {
    let (status, reasons) = match info.smart.as_deref() {
        Some("Verified") => (HealthStatus::Healthy, Vec::new()),
        Some("Failing") => (
            HealthStatus::Failing,
            vec!["The drive reports that it is failing (S.M.A.R.T.).".to_owned()],
        ),
        _ => (HealthStatus::Unknown, Vec::new()),
    };
    DiskHealth {
        disk: disk.clone(),
        status,
        reasons,
        temperature_c: None,
        temperature_warn_c: None,
        temperature_crit_c: None,
        nvme: None,
        counters: None,
        optimize: Vec::new(),
        trim_enabled_os: None,
    }
}

/// Run `diskutil <args> -plist`, convert with `plutil`, return the JSON text.
pub(super) fn diskutil_json(args: &[&str]) -> Result<String, DiskError> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let plist = Command::new("/usr/sbin/diskutil")
        .args(args)
        .arg("-plist")
        .output()
        .map_err(|error| DiskError::Io(format!("diskutil could not run: {error}")))?;
    if !plist.status.success() {
        return Err(DiskError::Io("diskutil reported an error.".to_owned()));
    }
    let mut child = Command::new("/usr/bin/plutil")
        .args(["-convert", "json", "-r", "-o", "-", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|error| DiskError::Io(format!("plutil could not run: {error}")))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(&plist.stdout)
            .map_err(|error| DiskError::Io(error.to_string()))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|error| DiskError::Io(error.to_string()))?;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub(super) fn info_of(id: &str) -> Option<MacInfo> {
    parse::parse_info(&diskutil_json(&["info", id]).ok()?).ok()
}

/// Mounted local volumes from `getfsstat`, without a subprocess.
#[cfg(target_os = "macos")]
#[allow(clippy::unnecessary_cast, clippy::useless_conversion)]
pub(super) fn statfs_rows() -> Vec<FsRow> {
    use std::ffi::CStr;
    // SAFETY: a null buffer with size 0 only asks for the number of mounted file systems.
    let count = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    if count <= 0 {
        return Vec::new();
    }
    let mut buf: Vec<libc::statfs> = Vec::with_capacity(count as usize);
    let bytes = (count as usize * std::mem::size_of::<libc::statfs>()) as libc::c_int;
    // SAFETY: `buf` has room for `count` entries and `bytes` says so; the call fills at most
    // that many and returns how many it wrote.
    let got = unsafe { libc::getfsstat(buf.as_mut_ptr(), bytes, libc::MNT_NOWAIT) };
    if got <= 0 {
        return Vec::new();
    }
    // SAFETY: the kernel initialized `got` entries.
    unsafe { buf.set_len((got as usize).min(count as usize)) };
    let text = |raw: &[libc::c_char]| {
        // SAFETY: the kernel NUL-terminates these fixed-size name buffers.
        unsafe { CStr::from_ptr(raw.as_ptr()) }
            .to_string_lossy()
            .into_owned()
    };
    buf.iter()
        .filter(|fs| fs.f_flags & (libc::MNT_LOCAL as u32) != 0)
        .map(|fs| FsRow {
            mount: PathBuf::from(text(&fs.f_mntonname)),
            device: text(&fs.f_mntfromname),
            fstype: text(&fs.f_fstypename),
            total: fs.f_blocks as u64 * u64::from(fs.f_bsize),
            free: fs.f_bavail as u64 * u64::from(fs.f_bsize),
            read_only: fs.f_flags & (libc::MNT_RDONLY as u32) != 0,
        })
        .filter(|row| row.device.starts_with("/dev/") && !row.mount.starts_with("/System/Volumes"))
        .collect()
}

#[cfg(not(target_os = "macos"))]
pub(super) fn statfs_rows() -> Vec<FsRow> {
    Vec::new()
}
