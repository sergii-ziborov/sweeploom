//! What kind of drive a path is on (read-only). Frozen contract (W2-0). Owner: package W2.
//!
//! Lazy and read-only: nothing enumerates volumes, no handle can read or write data, and no call
//! needs admin rights. Windows uses the drive type and the storage bus; Linux `mountinfo` and
//! `/sys/class/block`; macOS `statfs` (coarse: any volume outside the boot disk is External).

use std::io;
use std::path::{Path, PathBuf};

/// The kind of volume.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DriveKind {
    /// Removable media (USB stick, SD card).
    Removable,
    /// An external disk on a USB, SD or MMC bus (or a Mac volume outside the boot disk).
    External,
    /// Optical drive.
    Optical,
    /// A fixed internal disk.
    Fixed,
    /// A network share.
    Network,
    /// A RAM disk.
    Ram,
    /// Not known.
    Unknown,
}

impl DriveKind {
    /// Removable, external and optical drives: where a program or a bulk read is worth a note.
    #[must_use]
    pub const fn is_removable(self) -> bool {
        matches!(self, Self::Removable | Self::External | Self::Optical)
    }
}

/// Identity of a volume, enough to recognise the same stick again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VolumeId {
    /// Volume serial number.
    pub serial: Option<u64>,
    /// Volume label.
    pub label: String,
    /// Size in bytes; 0 when unknown.
    pub size: u64,
}

/// Facts about one mounted volume.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriveFacts {
    /// Mount root: `E:\` or `/Volumes/Stick`.
    pub root: PathBuf,
    /// The kind.
    pub kind: DriveKind,
    /// Identity.
    pub volume: VolumeId,
    /// Bus name when known: "usb", "sd", "mmc".
    pub bus: Option<&'static str>,
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn unsupported() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "drive facts are not built for this OS",
    )
}

/// The mount root that holds `path`.
pub fn mount_root(path: &Path) -> io::Result<PathBuf> {
    #[cfg(windows)]
    return win::mount_root(path);
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    return unix::mount_root(path);
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = path;
        Err(unsupported())
    }
}

/// Classify the volume mounted at `root`.
pub fn classify(root: &Path) -> io::Result<DriveFacts> {
    #[cfg(windows)]
    return win::classify(root);
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    return unix::classify(root);
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = root;
        Err(unsupported())
    }
}

/// One bit per drive letter present (Windows `GetLogicalDrives`, one call, no I/O); 0 elsewhere.
/// Watch compares it between samples to drop its drive cache when a stick comes or goes.
#[must_use]
pub fn present_mask() -> u32 {
    #[cfg(windows)]
    return win::present_mask();
    #[cfg(not(windows))]
    0
}

/// `GetDriveTypeW` and the storage bus (`STORAGE_BUS_TYPE`) to a kind and a bus name. Pure.
#[must_use]
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn kind_of(drive_type: u32, bus: Option<i32>) -> (DriveKind, Option<&'static str>) {
    match drive_type {
        2 => (DriveKind::Removable, bus.and_then(bus_name)),
        3 => match bus.and_then(bus_name) {
            Some(name) => (DriveKind::External, Some(name)),
            None => (DriveKind::Fixed, None),
        },
        4 => (DriveKind::Network, None),
        5 => (DriveKind::Optical, None),
        6 => (DriveKind::Ram, None),
        _ => (DriveKind::Unknown, None),
    }
}

/// Buses that mean "plugged in from outside": USB (7), SD (0xC), MMC (0xD).
#[cfg_attr(not(windows), allow(dead_code))]
const fn bus_name(bus: i32) -> Option<&'static str> {
    match bus {
        7 => Some("usb"),
        0xC => Some("sd"),
        0xD => Some("mmc"),
        _ => None,
    }
}

// The parsers are pure and tested on every OS; only Linux and macOS call them.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) mod unix;
#[cfg(windows)]
mod win;

#[cfg(test)]
#[path = "../tests_drive.rs"]
mod tests;
