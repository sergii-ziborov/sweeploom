//! Windows: identify one volume, map paths to volume GUID paths, list present volumes.
//!
//! Every call reads one volume and returns in milliseconds. Nothing here writes, locks or lists
//! volumes for display (that is `sweeploom-disks`).

use std::fs::OpenOptions;
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetVolumeInformationW, GetVolumeNameForVolumeMountPointW,
    GetVolumePathNameW, GetVolumePathNamesForVolumeNameW,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{
    GET_LENGTH_INFORMATION, IOCTL_DISK_GET_LENGTH_INFO, IOCTL_STORAGE_GET_HOTPLUG_INFO,
    STORAGE_HOTPLUG_INFO,
};

use crate::Ident;

const ERROR_MORE_DATA: i32 = 234;
/// Errors of `GetVolumeInformationW` that mean "there is a volume, but nothing can be read":
/// access denied (BitLocker To Go, locked), not ready (no medium), unrecognized volume.
const LOCKED_ERRORS: [i32; 3] = [5, 21, 1005];
const SHARE_ALL: u32 = 7;

pub(crate) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(crate) fn from_wide(units: &[u16]) -> String {
    let end = units
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

fn check_guid_path(guid_path: &str) -> io::Result<()> {
    let lower = guid_path.to_ascii_lowercase();
    if lower.starts_with("\\\\?\\volume{") && lower.ends_with("}\\") {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a volume GUID path",
        ))
    }
}

/// Open a volume with no access rights: enough for `IOCTL_STORAGE_GET_HOTPLUG_INFO` and the
/// length query, and it never blocks a format or an eject.
pub(crate) fn open_volume(guid_path: &str) -> io::Result<std::fs::File> {
    OpenOptions::new()
        .access_mode(0)
        .share_mode(SHARE_ALL)
        .open(guid_path.trim_end_matches('\\'))
}

fn volume_info(root: &[u16]) -> io::Result<(String, u32, String)> {
    let mut label = [0u16; 261];
    let mut fs = [0u16; 261];
    let mut serial = 0u32;
    // SAFETY: `root` is NUL terminated; both buffers hold 261 units and the lengths passed
    // say so; `serial` lives for the call; the optional out pointers are null.
    let ok = unsafe {
        GetVolumeInformationW(
            root.as_ptr(),
            label.as_mut_ptr(),
            261,
            &raw mut serial,
            null_mut(),
            null_mut(),
            fs.as_mut_ptr(),
            261,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((from_wide(&label), serial, from_wide(&fs)))
}

fn total_size(root: &[u16], volume: &str) -> u64 {
    let mut total = 0u64;
    // SAFETY: `root` is NUL terminated and `total` lives for the call; the other two out
    // pointers are optional and null.
    let ok = unsafe { GetDiskFreeSpaceExW(root.as_ptr(), null_mut(), &raw mut total, null_mut()) };
    if ok != 0 {
        return total;
    }
    open_volume(volume).map_or(0, |file| ioctl_length(&file))
}

fn ioctl_length(file: &std::fs::File) -> u64 {
    let mut info = GET_LENGTH_INFORMATION { Length: 0 };
    let mut returned = 0u32;
    // SAFETY: the handle is open for the whole call; the output is a `GET_LENGTH_INFORMATION`
    // of the size passed; `returned` lives for the call; there is no input and no overlapped.
    let ok = unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            IOCTL_DISK_GET_LENGTH_INFO,
            null(),
            0,
            (&raw mut info).cast(),
            size_of::<GET_LENGTH_INFORMATION>() as u32,
            &raw mut returned,
            null_mut(),
        )
    };
    if ok == 0 {
        0
    } else {
        u64::try_from(info.Length).unwrap_or(0)
    }
}

/// True when the medium itself is removable (card reader slot), false for a stick whose whole
/// device is pulled out.
fn media_removable(volume: &str) -> bool {
    let Ok(file) = open_volume(volume) else {
        return false;
    };
    let mut info = STORAGE_HOTPLUG_INFO {
        Size: 0,
        MediaRemovable: false,
        MediaHotplug: false,
        DeviceHotplug: false,
        WriteCacheEnableOverride: false,
    };
    let mut returned = 0u32;
    // SAFETY: the handle is open for the whole call; the output is a `STORAGE_HOTPLUG_INFO`
    // of the size passed; `returned` lives for the call; there is no input and no overlapped.
    let ok = unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            IOCTL_STORAGE_GET_HOTPLUG_INFO,
            null(),
            0,
            (&raw mut info).cast(),
            size_of::<STORAGE_HOTPLUG_INFO>() as u32,
            &raw mut returned,
            null_mut(),
        )
    };
    ok != 0 && info.MediaRemovable
}

/// Drive letters and folders a volume is mounted at.
fn mount_points(volume: &[u16]) -> Vec<PathBuf> {
    let mut buf = vec![0u16; 260];
    for _ in 0..3 {
        let mut needed = 0u32;
        // SAFETY: `volume` is NUL terminated; `buf` holds `buf.len()` units; `needed` lives
        // for the call.
        let ok = unsafe {
            GetVolumePathNamesForVolumeNameW(
                volume.as_ptr(),
                buf.as_mut_ptr(),
                buf.len() as u32,
                &raw mut needed,
            )
        };
        if ok != 0 {
            return buf
                .split(|unit| *unit == 0)
                .filter(|part| !part.is_empty())
                .map(|part| PathBuf::from(String::from_utf16_lossy(part)))
                .collect();
        }
        if io::Error::last_os_error().raw_os_error() != Some(ERROR_MORE_DATA) {
            break;
        }
        buf.resize(needed as usize + 2, 0);
    }
    Vec::new()
}

/// Read one volume by its GUID path.
pub(crate) fn identify(guid_path: &str) -> io::Result<Ident> {
    check_guid_path(guid_path)?;
    let root = wide(guid_path);
    let mut ident = Ident {
        guid_path: guid_path.to_owned(),
        serial: None,
        fs: String::new(),
        label: String::new(),
        size: 0,
        mounts: mount_points(&root),
        removable_media: media_removable(guid_path),
        locked: false,
    };
    match volume_info(&root) {
        Ok((label, serial, fs)) => {
            (ident.label, ident.serial, ident.fs) = (label, Some(serial), fs);
        }
        Err(error)
            if error
                .raw_os_error()
                .is_some_and(|c| LOCKED_ERRORS.contains(&c)) =>
        {
            ident.locked = true;
        }
        Err(error) => return Err(error),
    }
    ident.size = total_size(&root, guid_path);
    Ok(ident)
}

/// The volume GUID path of the volume that holds `path`.
pub(crate) fn guid_of(path: &Path) -> io::Result<String> {
    let text = path.to_string_lossy();
    let input = wide(&text);
    let mut root = vec![0u16; 1024];
    // SAFETY: `input` is NUL terminated and `root` holds `root.len()` units.
    let ok = unsafe { GetVolumePathNameW(input.as_ptr(), root.as_mut_ptr(), root.len() as u32) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    guid_of_mount(&from_wide(&root)).ok_or_else(io::Error::last_os_error)
}

/// `GetVolumeNameForVolumeMountPointW` for a mount point such as `E:\` (trailing backslash).
pub(crate) fn guid_of_mount(mount: &str) -> Option<String> {
    let input = wide(mount);
    let mut out = [0u16; 64];
    // SAFETY: `input` is NUL terminated and `out` holds 64 units, as the length says.
    let ok = unsafe {
        GetVolumeNameForVolumeMountPointW(input.as_ptr(), out.as_mut_ptr(), out.len() as u32)
    };
    (ok != 0).then(|| from_wide(&out))
}

/// A volume interface symbolic link as a volume GUID path. The GUID inside the link is the
/// instance of the disk, not the volume, so the mount manager answers instead.
pub(crate) fn guid_of_link(link: &str) -> Option<String> {
    guid_of_mount(&format!("{}\\", link.trim_end_matches('\\')))
}
