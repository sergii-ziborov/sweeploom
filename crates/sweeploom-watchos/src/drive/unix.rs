//! Linux and macOS drive facts (A.7 of the spec), read-only and without privileges.
//!
//! Linux: the longest-prefix mount in `/proc/self/mountinfo`, its source `/dev/sdXn`, then
//! `/sys/class/block/<disk>/removable` or a `/usb` in the device path. macOS: `statfs`; a volume
//! under `/Volumes/` that is not on the boot disk reads as External (coarse, so the GUI says
//! "external drive", never "USB"). The parsers are pure and run on every OS.

#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::io;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::path::{Path, PathBuf};

#[cfg(any(target_os = "linux", target_os = "macos"))]
use super::{DriveFacts, DriveKind, VolumeId};

/// One line of `mountinfo`: mount point and source device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Mount {
    /// Where it is mounted.
    pub point: String,
    /// Source (`/dev/sdb1`), or the file-system name for virtual mounts.
    pub source: String,
}

/// Undo the octal escapes of `mountinfo` (`\040` is a space).
pub(crate) fn unescape(field: &str) -> String {
    let bytes = field.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let octal = bytes
            .get(at + 1..at + 4)
            .filter(|d| d.iter().all(|c| (b'0'..=b'7').contains(c)));
        match (bytes[at], octal) {
            (b'\\', Some(d)) => {
                out.push((d[0] - b'0') * 64 + (d[1] - b'0') * 8 + (d[2] - b'0'));
                at += 4;
            }
            (byte, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Parse `/proc/self/mountinfo`.
pub(crate) fn parse_mountinfo(text: &str) -> Vec<Mount> {
    text.lines()
        .filter_map(|line| {
            let (head, tail) = line.split_once(" - ")?;
            let point = head.split(' ').nth(4)?;
            let source = tail.split(' ').nth(1)?;
            Some(Mount {
                point: unescape(point),
                source: unescape(source),
            })
        })
        .collect()
}

/// The mount whose point is the longest prefix of `path`.
pub(crate) fn longest<'a>(mounts: &'a [Mount], path: &str) -> Option<&'a Mount> {
    mounts
        .iter()
        .filter(|m| {
            m.point == "/"
                || path == m.point
                || path
                    .strip_prefix(m.point.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
        })
        .max_by_key(|m| m.point.len())
}

/// The whole disk of a partition device: `/dev/sdb1` -> `sdb`, `/dev/mmcblk0p1` -> `mmcblk0`,
/// `/dev/nvme0n1p2` -> `nvme0n1`. `None` for anything not under `/dev/`.
pub(crate) fn disk_of(source: &str) -> Option<String> {
    let name = source.strip_prefix("/dev/")?;
    if name.is_empty() || name.contains('/') {
        return None;
    }
    let numbered =
        name.starts_with("mmcblk") || name.starts_with("nvme") || name.starts_with("loop");
    if numbered {
        if let Some(at) = name.rfind('p').filter(|at| {
            *at > 0 && name[at + 1..].bytes().all(|b| b.is_ascii_digit()) && name.len() > at + 1
        }) {
            return Some(name[..at].to_owned());
        }
        return Some(name.to_owned());
    }
    Some(
        name.trim_end_matches(|c: char| c.is_ascii_digit())
            .to_owned(),
    )
}

/// Linux kind from what sysfs said: `removable` contents and the resolved device path.
pub(crate) fn linux_kind(
    removable: Option<&str>,
    device_path: Option<&str>,
) -> (bool, Option<&'static str>) {
    let usb = device_path.is_some_and(|p| p.contains("/usb"));
    let mmc = device_path.is_some_and(|p| p.contains("/mmc"));
    let flagged = removable.is_some_and(|text| text.trim() == "1");
    let bus = if usb {
        Some("usb")
    } else if mmc {
        Some("mmc")
    } else {
        None
    };
    (flagged || usb || mmc, bus)
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
/// macOS: under `/Volumes/` and from another disk than the boot volume (`disk3s1` vs `disk1s5`).
pub(crate) fn mac_external(root: &str, from: &str, boot_from: &str) -> bool {
    let base = |dev: &str| -> String {
        let name = dev.trim_start_matches("/dev/");
        match name.strip_prefix("disk") {
            Some(rest) => {
                let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
                format!("disk{digits}")
            }
            None => name.to_owned(),
        }
    };
    root.starts_with("/Volumes/") && base(from) != base(boot_from)
}

/// The mount root that holds `path` (Linux: `mountinfo`; macOS: `statfs`).
#[cfg(target_os = "linux")]
pub(super) fn mount_root(path: &Path) -> io::Result<PathBuf> {
    let text = std::fs::read_to_string("/proc/self/mountinfo")?;
    let mounts = parse_mountinfo(&text);
    let path = path.to_string_lossy();
    longest(&mounts, &path)
        .map(|m| PathBuf::from(&m.point))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no mount holds this path"))
}

/// Classify the volume at `root`.
#[cfg(target_os = "linux")]
pub(super) fn classify(root: &Path) -> io::Result<DriveFacts> {
    let text = std::fs::read_to_string("/proc/self/mountinfo")?;
    let mounts = parse_mountinfo(&text);
    let mount = longest(&mounts, &root.to_string_lossy())
        .cloned()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no mount holds this path"))?;
    let disk = disk_of(&mount.source);
    let (removable, bus) = match &disk {
        Some(disk) => {
            let sys = Path::new("/sys/class/block").join(disk);
            let flag = std::fs::read_to_string(sys.join("removable")).ok();
            let real = std::fs::canonicalize(&sys).ok();
            linux_kind(flag.as_deref(), real.as_deref().and_then(Path::to_str))
        }
        None => (false, None),
    };
    let kind = match (removable, bus) {
        (true, None) => DriveKind::Removable,
        (true, Some(_)) => DriveKind::External,
        _ if mount.source.starts_with("//") || mount.source.contains(":/") => DriveKind::Network,
        _ if disk.is_some() => DriveKind::Fixed,
        _ => DriveKind::Unknown,
    };
    let serial = (std::fs::read_dir("/dev/disk/by-uuid").ok())
        .into_iter()
        .flatten()
        .flatten()
        .find(|entry| {
            std::fs::canonicalize(entry.path())
                .is_ok_and(|t| t.as_os_str() == mount.source.as_str())
        })
        .map(|entry| crate::drive::unix::fnv(entry.file_name().to_string_lossy().as_bytes()));
    Ok(DriveFacts {
        root: PathBuf::from(&mount.point),
        kind,
        volume: VolumeId {
            serial,
            label: Path::new(&mount.point)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            size: size(root),
        },
        bus,
    })
}

/// FNV-1a 64.
pub(crate) fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash: u64, b| {
        (hash ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(target_os = "linux")]
fn size(root: &Path) -> u64 {
    use std::os::unix::ffi::OsStrExt;
    let Ok(name) = std::ffi::CString::new(root.as_os_str().as_bytes()) else {
        return 0;
    };
    // SAFETY: statvfs is plain old data; all-zero is a valid value.
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `name` is NUL-terminated and `st` is a live, writable statvfs.
    let ok = unsafe { libc::statvfs(name.as_ptr(), &raw mut st) };
    // The field widths differ between Linux (u64) and macOS (u32).
    #[allow(clippy::useless_conversion)]
    if ok == 0 {
        u64::from(st.f_blocks).saturating_mul(u64::from(st.f_frsize))
    } else {
        0
    }
}

#[cfg(target_os = "macos")]
fn statfs(path: &Path) -> io::Result<libc::statfs> {
    use std::os::unix::ffi::OsStrExt;
    let name = std::ffi::CString::new(path.as_os_str().as_bytes())?;
    // SAFETY: statfs is plain old data; all-zero is a valid value.
    let mut st: libc::statfs = unsafe { std::mem::zeroed() };
    // SAFETY: `name` is NUL-terminated and `st` is a live, writable statfs.
    let ok = unsafe { libc::statfs(name.as_ptr(), &raw mut st) };
    if ok == 0 {
        Ok(st)
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(target_os = "macos")]
fn c_text(chars: &[libc::c_char]) -> String {
    let bytes: Vec<u8> = chars
        .iter()
        .take_while(|c| **c != 0)
        .map(|c| *c as u8)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The mount root that holds `path`.
#[cfg(target_os = "macos")]
pub(super) fn mount_root(path: &Path) -> io::Result<PathBuf> {
    Ok(PathBuf::from(c_text(&statfs(path)?.f_mntonname)))
}

/// Classify the volume at `root`.
#[cfg(target_os = "macos")]
pub(super) fn classify(root: &Path) -> io::Result<DriveFacts> {
    let st = statfs(root)?;
    let boot = statfs(Path::new("/"))?;
    let point = c_text(&st.f_mntonname);
    let local = st.f_flags & (libc::MNT_LOCAL as u32) != 0;
    let kind = if !local {
        DriveKind::Network
    } else if mac_external(
        &point,
        &c_text(&st.f_mntfromname),
        &c_text(&boot.f_mntfromname),
    ) {
        DriveKind::External
    } else {
        DriveKind::Fixed
    };
    // SAFETY: `fsid_t` is `struct { int32_t val[2]; }` (its field is private in libc).
    let fsid: [i32; 2] = unsafe { std::mem::transmute(st.f_fsid) };
    Ok(DriveFacts {
        root: PathBuf::from(&point),
        kind,
        volume: VolumeId {
            serial: Some((u64::from(fsid[0] as u32) << 32) | u64::from(fsid[1] as u32)),
            label: Path::new(&point)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            size: st.f_blocks.saturating_mul(u64::from(st.f_bsize)),
        },
        bus: None,
    })
}
