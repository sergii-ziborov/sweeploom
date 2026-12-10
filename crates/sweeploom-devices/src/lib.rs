//! Device and session events, per-volume identity and the workstation lock.
//!
//! This crate does **not** list volumes for display (that is `sweeploom-disks`). It
//! identifies one volume at a time for matching and arming drives, watches device and
//! session events from a hidden window, and holds the one call that locks the PC.
//!
//! **Contract status (Vault P0):** the API below is frozen. Every function is a stub that
//! answers `Unsupported` or "nothing" until package B2 lands, and [`fake`] is complete.
//! No stub touches a device, a volume or the lock.

use std::io;
use std::path::{Path, PathBuf};

#[cfg(any(test, feature = "fake"))]
pub mod fake;

/// What `identify` learns about one volume.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ident {
    /// `\\?\Volume{GUID}\` (this PC only).
    pub guid_path: String,
    /// Volume serial number.
    pub serial: Option<u32>,
    /// File system name such as "exFAT".
    pub fs: String,
    /// Volume label.
    pub label: String,
    /// Size in bytes.
    pub size: u64,
    /// Drive letters and folder mount points.
    pub mounts: Vec<PathBuf>,
    /// The medium can be removed (USB stick, SD card).
    pub removable_media: bool,
    /// BitLocker-locked, or no media in the drive.
    pub locked: bool,
}

/// Events the hidden window and the session notifications produce.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceEvent {
    /// A volume appeared (its GUID path).
    Arrived(String),
    /// Windows asks whether a volume may be removed.
    QueryRemove(String),
    /// A removal that was asked for did not happen.
    RemoveFailed(String),
    /// A volume was removed.
    Removed(String),
    /// The medium left a drive that stays.
    MediaRemoved(String),
    /// A program locked the volume.
    VolumeLock(String),
    /// The volume was unlocked again.
    VolumeUnlock(String),
    /// The Windows session was locked.
    SessionLocked,
    /// The Windows session was unlocked.
    SessionUnlocked,
    /// The PC is going to sleep.
    Suspend,
    /// The PC woke up.
    Resume,
    /// The display turned on.
    DisplayOn,
    /// The display turned off.
    DisplayOff,
}

fn unsupported(what: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        format!("{what} is not built yet"),
    )
}

/// Read one volume. `GetVolumeInformationW`, `GetVolumePathNamesForVolumeNameW`,
/// `GetDiskFreeSpaceExW` and `IOCTL_STORAGE_GET_HOTPLUG_INFO`. Stub.
pub fn identify(_guid_path: &str) -> io::Result<Ident> {
    Err(unsupported("identify"))
}

/// The GUID path of the volume that holds `path`. Stub.
pub fn guid_of(_path: &Path) -> io::Result<String> {
    Err(unsupported("guid_of"))
}

/// GUID paths of every volume present (`CM_Get_Device_Interface_ListW`). Stub.
pub fn present_volumes() -> io::Result<Vec<String>> {
    Err(unsupported("present_volumes"))
}

/// The thread with the hidden top-level window that receives device and session messages.
pub struct Watcher {
    _private: (),
}

impl Watcher {
    /// Start the thread. `sink` is called from it for every event. Unsupported off Windows;
    /// the stub is unsupported everywhere.
    pub fn start(_sink: Box<dyn Fn(DeviceEvent) + Send + Sync>) -> io::Result<Self> {
        Err(unsupported("Watcher"))
    }

    /// Replace the set of volumes that get their own handle registration.
    pub fn watch_handles(&self, _guids: Vec<String>) {}
}

impl Drop for Watcher {
    fn drop(&mut self) {
        // B2: WM_CLOSE, unregister the notifications, join the thread.
    }
}

/// Lock the Windows session. Stub until package B2: it never calls `LockWorkStation`.
///
/// Compiled only with the `real-lock` feature and never in this crate's own tests, so no
/// test can lock the PC.
#[cfg(all(feature = "real-lock", not(test)))]
pub fn lock_workstation() -> io::Result<()> {
    Err(unsupported("lock_workstation"))
}

/// `ReplaceFileW(final, part, backup)`: put `part` in place of `final_` and keep the old one at
/// `backup`, as one step. Stub.
pub fn replace_file(_final_: &Path, _part: &Path, _backup: Option<&Path>) -> io::Result<()> {
    Err(unsupported("replace_file"))
}

/// Low-priority background disk I/O for the current thread while alive. A no-op until B2.
#[must_use]
pub struct BackgroundIo {
    _private: (),
}

/// Start background I/O mode for this thread; it ends when the value drops.
pub fn background_io() -> BackgroundIo {
    BackgroundIo { _private: () }
}

/// Set the hidden and system attributes on Windows; nothing elsewhere. A no-op until B2.
pub fn set_hidden(_path: &Path) -> io::Result<()> {
    Ok(())
}

/// Mounted volumes on macOS (`/Volumes`) and Linux (`mountinfo`). Empty until B2.
pub fn poll_mounts() -> io::Result<Vec<Ident>> {
    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_stub_answers_unsupported_or_nothing_and_touches_no_device() {
        assert_eq!(
            identify("x").unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
        assert_eq!(
            guid_of(Path::new("C:\\")).unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
        assert_eq!(
            present_volumes().unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
        assert!(Watcher::start(Box::new(|_| {})).is_err());
        assert_eq!(
            replace_file(Path::new("a"), Path::new("b"), None)
                .unwrap_err()
                .kind(),
            io::ErrorKind::Unsupported
        );
        assert!(set_hidden(Path::new("a")).is_ok());
        assert!(poll_mounts().unwrap().is_empty());
        drop(background_io());
    }
}
