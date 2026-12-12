//! Windows drive facts (A.7 of the spec), read-only and without admin rights: `GetDriveTypeW`, and
//! for fixed drives the storage bus through `IOCTL_STORAGE_QUERY_PROPERTY` on a handle opened with
//! access 0 (no read, no write). `GetVolumeInformationW` gives the serial and the label.

use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDiskFreeSpaceExW, GetDriveTypeW,
    GetLogicalDrives, GetVolumeInformationW, GetVolumePathNameW, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{
    IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery, STORAGE_DEVICE_DESCRIPTOR,
    STORAGE_PROPERTY_QUERY, StorageDeviceProperty,
};

use super::{DriveFacts, DriveKind, VolumeId, kind_of};

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    std::ffi::OsString::from_wide(&buf[..end])
        .to_string_lossy()
        .into_owned()
}

/// `GetVolumePathNameW`: the mount root that holds `path`.
pub(super) fn mount_root(path: &Path) -> io::Result<PathBuf> {
    let name = wide(path);
    let mut buf = [0u16; 1024];
    // SAFETY: `name` is NUL-terminated and outlives the call; `buf` is writable for its length.
    let ok = unsafe { GetVolumePathNameW(name.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(PathBuf::from(from_wide(&buf)))
}

/// The storage bus of a drive letter, through a handle that can neither read nor write.
fn bus_type(root: &Path) -> Option<i32> {
    let text = root.to_string_lossy();
    let letter = text.chars().next().filter(char::is_ascii_alphabetic)?;
    let device: Vec<u16> = format!(r"\\.\{letter}:")
        .encode_utf16()
        .chain(Some(0))
        .collect();
    // SAFETY: `device` is NUL-terminated; access 0 asks for no data access at all, so the handle
    // can only be used for queries like the one below.
    let handle = unsafe {
        CreateFileW(
            device.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE || handle.is_null() {
        return None;
    }
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    // SAFETY: STORAGE_DEVICE_DESCRIPTOR is plain old data; all-zero is a valid value.
    let mut desc: STORAGE_DEVICE_DESCRIPTOR = unsafe { std::mem::zeroed() };
    let mut got = 0u32;
    // SAFETY: the in and out buffers are valid for the sizes given; no OVERLAPPED is used.
    let ok = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_STORAGE_QUERY_PROPERTY,
            (&raw const query).cast(),
            size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            (&raw mut desc).cast(),
            size_of::<STORAGE_DEVICE_DESCRIPTOR>() as u32,
            &raw mut got,
            std::ptr::null_mut(),
        )
    };
    // SAFETY: `handle` was opened above and is closed once.
    unsafe { CloseHandle(handle) };
    (ok != 0 && got as usize >= std::mem::offset_of!(STORAGE_DEVICE_DESCRIPTOR, BusType) + 4)
        .then_some(desc.BusType)
}

fn volume(root: &Path) -> VolumeId {
    let name = wide(root);
    let mut label = [0u16; 261];
    let mut serial = 0u32;
    // SAFETY: `name` is NUL-terminated; `label` is writable for its length; the other outputs
    // are optional and passed as null.
    let ok = unsafe {
        GetVolumeInformationW(
            name.as_ptr(),
            label.as_mut_ptr(),
            label.len() as u32,
            &raw mut serial,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0,
        )
    };
    let mut total = 0u64;
    // SAFETY: `name` is NUL-terminated; only the total size is asked for.
    let sized = unsafe {
        GetDiskFreeSpaceExW(
            name.as_ptr(),
            std::ptr::null_mut(),
            &raw mut total,
            std::ptr::null_mut(),
        )
    };
    VolumeId {
        serial: (ok != 0).then_some(u64::from(serial)),
        label: if ok != 0 {
            from_wide(&label)
        } else {
            String::new()
        },
        size: if sized != 0 { total } else { 0 },
    }
}

/// Classify the volume at `root`.
pub(super) fn classify(root: &Path) -> io::Result<DriveFacts> {
    let mut text = root.to_string_lossy().into_owned();
    if !text.ends_with('\\') {
        text.push('\\');
    }
    let root = PathBuf::from(text);
    let name = wide(&root);
    // SAFETY: `name` is NUL-terminated and outlives the call.
    let drive_type = unsafe { GetDriveTypeW(name.as_ptr()) };
    if drive_type <= 1 {
        return Err(io::Error::new(io::ErrorKind::NotFound, "no such volume"));
    }
    let bus = if drive_type == 3 {
        bus_type(&root)
    } else {
        None
    };
    let (kind, bus) = kind_of(drive_type, bus);
    let volume = if kind == DriveKind::Network {
        VolumeId::default()
    } else {
        volume(&root)
    };
    Ok(DriveFacts {
        root,
        kind,
        volume,
        bus,
    })
}

/// `GetLogicalDrives`: one bit per drive letter present.
pub(super) fn present_mask() -> u32 {
    // SAFETY: no arguments; it only reads the drive table.
    unsafe { GetLogicalDrives() }
}
