//! What kind of drive a path is on (read-only). Frozen contract (W2-0). Owner: package W2.
//!
//! **Stub.** `mount_root` and `classify` answer `Unsupported` until W2 lands.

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

fn unsupported() -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, "drive facts are not built yet")
}

/// The mount root that holds `path`.
pub fn mount_root(path: &Path) -> io::Result<PathBuf> {
    let _ = path;
    Err(unsupported())
}

/// Classify the volume mounted at `root`.
pub fn classify(root: &Path) -> io::Result<DriveFacts> {
    let _ = root;
    Err(unsupported())
}
