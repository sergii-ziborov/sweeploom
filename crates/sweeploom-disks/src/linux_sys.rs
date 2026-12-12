//! Linux sysfs, battery, temperature and `statvfs` reads. Owner: D1.

use std::path::Path;

use crate::DiskError;
use crate::model::DiskId;
use crate::model_more::DiskHealth;
use crate::model_volume::Battery;
use crate::win::health::Temperature;

/// A disk as sysfs describes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SysDisk {
    /// Kernel name, "sda".
    pub name: String,
    /// Size in bytes.
    pub size: u64,
    /// `queue/rotational`.
    pub rotational: Option<bool>,
    /// Logical block size.
    pub sector: u32,
    /// `removable`.
    pub removable: bool,
    /// `ro`.
    pub read_only: bool,
    /// `device/model`.
    pub model: String,
    /// `device/serial`.
    pub serial: Option<String>,
    /// `device/firmware_rev`.
    pub firmware: Option<String>,
    /// Partitions, by number.
    pub parts: Vec<SysPart>,
}

/// A partition as sysfs describes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SysPart {
    /// Kernel name, "sda1".
    pub name: String,
    /// `partition`.
    pub number: u32,
    /// Start in bytes.
    pub offset: u64,
    /// Length in bytes.
    pub size: u64,
}

const SKIPPED: [&str; 6] = ["loop", "ram", "zram", "sr", "fd", "dm-"];

pub(super) fn read_text(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

pub(super) fn read_number(path: &Path) -> Option<u64> {
    read_text(path)?.parse().ok()
}

/// Disks under `block` (`/sys/block`), sorted by name, without loop, RAM, optical and
/// floppy devices.
#[must_use]
pub fn read_sys(block: &Path) -> Vec<SysDisk> {
    let mut names: Vec<String> = std::fs::read_dir(block)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| !SKIPPED.iter().any(|prefix| name.starts_with(prefix)))
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|name| {
            let dir = block.join(&name);
            let device = dir.join("device");
            let mut parts: Vec<SysPart> = std::fs::read_dir(&dir)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|entry| {
                    let part = entry.file_name().into_string().ok()?;
                    let path = entry.path();
                    let number = read_number(&path.join("partition"))?;
                    Some(SysPart {
                        name: part,
                        number: u32::try_from(number).ok()?,
                        offset: read_number(&path.join("start"))? * 512,
                        size: read_number(&path.join("size"))? * 512,
                    })
                })
                .collect();
            parts.sort_by_key(|part| part.number);
            SysDisk {
                size: read_number(&dir.join("size")).unwrap_or(0) * 512,
                rotational: read_number(&dir.join("queue/rotational")).map(|v| v == 1),
                sector: read_number(&dir.join("queue/logical_block_size"))
                    .and_then(|v| u32::try_from(v).ok())
                    .unwrap_or(512),
                removable: read_number(&dir.join("removable")) == Some(1),
                read_only: read_number(&dir.join("ro")) == Some(1),
                model: read_text(&device.join("model")).unwrap_or_else(|| name.clone()),
                serial: read_text(&device.join("serial")),
                firmware: read_text(&device.join("firmware_rev"))
                    .or_else(|| read_text(&device.join("rev"))),
                name,
                parts,
            }
        })
        .collect()
}

/// First battery under `power_supply`: on battery when it reports "Discharging".
#[must_use]
pub fn read_battery(power_supply: &Path) -> Option<Battery> {
    let entry = std::fs::read_dir(power_supply)
        .ok()?
        .flatten()
        .find(|entry| entry.file_name().to_string_lossy().starts_with("BAT"))?;
    let status = read_text(&entry.path().join("status"))?;
    let percent = read_number(&entry.path().join("capacity"))
        .unwrap_or(100)
        .min(100);
    Some(Battery {
        on_battery: status.eq_ignore_ascii_case("discharging"),
        percent: percent as u8,
    })
}

/// Temperature of the disk named by `disk.number` from `hwmon`, when the kernel exposes it.
pub fn read_health(block: &Path, disk: &DiskId) -> Result<DiskHealth, DiskError> {
    let sys = read_sys(block);
    let name = &sys
        .get(disk.number as usize)
        .ok_or(DiskError::NotFound)?
        .name;
    let hwmon = std::fs::read_dir(block.join(name).join("device"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("hwmon"))
        .map(|entry| entry.path())
        .next();
    let degrees = |file: &str| {
        let millis = hwmon.as_ref().and_then(|dir| read_text(&dir.join(file)))?;
        i16::try_from(millis.parse::<i64>().ok()? / 1000).ok()
    };
    let current = degrees("temp1_input");
    let temperature = current.map(|now| Temperature {
        current: Some(now),
        warning: degrees("temp1_max"),
        critical: degrees("temp1_crit"),
    });
    Ok(crate::win::health::compose(
        disk,
        temperature,
        None,
        Vec::new(),
        None,
    ))
}

#[cfg(unix)]
pub(super) fn is_root() -> bool {
    // SAFETY: `geteuid` has no arguments and cannot fail.
    unsafe { libc::geteuid() == 0 }
}

#[cfg(not(unix))]
pub(super) fn is_root() -> bool {
    false
}

/// `(total, free)` bytes of the file system at `path`. The field types differ per OS.
#[cfg(unix)]
#[allow(clippy::unnecessary_cast, clippy::useless_conversion)]
pub(crate) fn statvfs(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::ffi::OsStrExt;
    let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: an all-zero `statvfs` is a valid out value and `c_path` is NUL-terminated.
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are valid for the call.
    if unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) } != 0 {
        return None;
    }
    let block = u64::from(stat.f_frsize);
    Some((stat.f_blocks as u64 * block, stat.f_bavail as u64 * block))
}

#[cfg(not(unix))]
pub(crate) fn statvfs(_path: &Path) -> Option<(u64, u64)> {
    None
}
