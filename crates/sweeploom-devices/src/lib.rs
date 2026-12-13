//! Device and session events, per-volume identity and the workstation lock.
//!
//! This crate does **not** list volumes for display (that is `sweeploom-disks`). It
//! identifies one volume at a time for matching and arming drives, watches device and
//! session events from a hidden window, and holds the one call that locks the PC.
//!
//! Windows implements everything. macOS and Linux have no event window (the caller polls
//! [`poll_mounts`]); `identify`, `guid_of`, `present_volumes` and `Watcher` answer
//! `Unsupported` there. No call here writes to a volume, ejects it or locks it, except the
//! feature-gated lock call in `lock.rs`.

use std::io;
use std::path::{Path, PathBuf};

mod attrs;
mod lock;
#[cfg_attr(not(windows), allow(dead_code))]
mod parse;
mod poll;
mod replace;
#[cfg(windows)]
mod win_list;
#[cfg(windows)]
mod win_notify;
#[cfg(windows)]
mod win_state;
#[cfg(windows)]
mod win_volume;
#[cfg(windows)]
mod win_window;

#[cfg(any(test, feature = "fake"))]
pub mod fake;
#[cfg(test)]
mod parse_tests;
#[cfg(test)]
mod tests;

pub use attrs::{BackgroundIo, background_io, set_hidden};
#[cfg(all(feature = "real-lock", not(test)))]
pub use lock::lock_workstation;
pub use poll::poll_mounts;
pub use replace::{free_space, replace_file};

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
    /// The medium can be removed while the drive stays (card reader slot). A USB stick, which
    /// is removed together with its device, reports false.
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

/// Which notification registrations of the window Windows accepted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Registrations {
    /// Volume interface arrival and removal.
    pub interface: bool,
    /// Session lock and unlock.
    pub session: bool,
    /// Suspend and resume.
    pub suspend: bool,
    /// Console display on and off.
    pub display: bool,
}

#[cfg(not(windows))]
fn unsupported(what: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        format!("{what} is only built for Windows"),
    )
}

/// Read one volume: `GetVolumeInformationW`, `GetVolumePathNamesForVolumeNameW`,
/// `GetDiskFreeSpaceExW` and `IOCTL_STORAGE_GET_HOTPLUG_INFO`. Reads only; no scan.
pub fn identify(guid_path: &str) -> io::Result<Ident> {
    #[cfg(windows)]
    {
        win_volume::identify(guid_path)
    }
    #[cfg(not(windows))]
    {
        let _ = guid_path;
        Err(unsupported("identify"))
    }
}

/// The GUID path of the volume that holds `path`.
pub fn guid_of(path: &Path) -> io::Result<String> {
    #[cfg(windows)]
    {
        win_volume::guid_of(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err(unsupported("guid_of"))
    }
}

/// GUID paths of every volume present (`CM_Get_Device_Interface_ListW`).
pub fn present_volumes() -> io::Result<Vec<String>> {
    #[cfg(windows)]
    {
        win_list::present_volumes()
    }
    #[cfg(not(windows))]
    {
        Err(unsupported("present_volumes"))
    }
}

/// The thread with the hidden top-level window that receives device and session messages.
pub struct Watcher {
    #[cfg(windows)]
    window: win_window::Window,
    #[cfg(not(windows))]
    _private: (),
}

impl Watcher {
    /// Start the thread. `sink` is called from it for every event, so it must be quick (send
    /// on a channel). Unsupported off Windows.
    pub fn start(sink: Box<dyn Fn(DeviceEvent) + Send + Sync>) -> io::Result<Self> {
        #[cfg(windows)]
        {
            Ok(Self {
                window: win_window::Window::start(sink)?,
            })
        }
        #[cfg(not(windows))]
        {
            let _ = sink;
            Err(unsupported("Watcher"))
        }
    }

    /// Replace the set of volumes that get their own handle registration.
    pub fn watch_handles(&self, guids: Vec<String>) {
        #[cfg(windows)]
        self.window.watch_handles(guids);
        #[cfg(not(windows))]
        let _ = guids;
    }

    /// Which notifications Windows accepted (all false off Windows).
    #[must_use]
    pub fn registrations(&self) -> Registrations {
        #[cfg(windows)]
        {
            self.window.registrations()
        }
        #[cfg(not(windows))]
        {
            Registrations::default()
        }
    }
}
