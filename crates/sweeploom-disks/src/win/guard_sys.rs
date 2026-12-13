//! The Windows reads behind the guards. Run only inside the elevated helper.

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_INSUFFICIENT_BUFFER, GENERIC_READ, GENERIC_WRITE, HANDLE,
    INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_NO_BUFFERING, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile,
};
use windows_sys::Win32::Storage::Vhd::{
    GET_STORAGE_DEPENDENCY_FLAG_DISK_HANDLE, GET_STORAGE_DEPENDENCY_FLAG_HOST_VOLUMES,
    GetStorageDependencyInformation, STORAGE_DEPENDENCY_INFO, STORAGE_DEPENDENCY_INFO_TYPE_2,
    STORAGE_DEPENDENCY_INFO_VERSION_2,
};
use windows_sys::Win32::System::IO::{DeviceIoControl, OVERLAPPED};
use windows_sys::Win32::System::Ioctl::{FSCTL_LOCK_VOLUME, FSCTL_UNLOCK_VOLUME};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

const BLOCK: usize = 4096;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A handle closed on drop.
struct Owned(HANDLE);

impl Owned {
    fn open(path: &str, access: u32, flags: u32) -> Option<Self> {
        let name = wide(path);
        // SAFETY: `name` is a NUL-terminated UTF-16 string that outlives the call.
        let handle = unsafe {
            CreateFileW(
                name.as_ptr(),
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                flags,
                std::ptr::null_mut(),
            )
        };
        (handle != INVALID_HANDLE_VALUE && !handle.is_null()).then_some(Self(handle))
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateFileW and is closed once.
        unsafe { CloseHandle(self.0) };
    }
}

/// `(on battery, percent)`.
pub(super) fn battery() -> (bool, Option<u8>) {
    let mut status: SYSTEM_POWER_STATUS = SYSTEM_POWER_STATUS::default();
    // SAFETY: `status` is a valid out pointer for the call.
    if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
        return (false, None);
    }
    let percent = (status.BatteryLifePercent <= 100).then_some(status.BatteryLifePercent);
    (status.ACLineStatus == 0, percent)
}

/// The first 4 KiB at `offset` of `\\.\PhysicalDrive{disk}`, read-only, unbuffered and
/// aligned.
pub(super) fn read_sector(disk: u32, offset: u64) -> Option<Vec<u8>> {
    let handle = Owned::open(
        &format!("\\\\.\\PhysicalDrive{disk}"),
        GENERIC_READ,
        FILE_FLAG_NO_BUFFERING,
    )?;
    let base = offset / BLOCK as u64 * BLOCK as u64;
    let skip = usize::try_from(offset - base).ok()?;
    let mut raw = vec![0u8; BLOCK * 3];
    let start = raw.as_ptr().align_offset(BLOCK);
    let buffer = &mut raw[start..start + BLOCK * 2];
    let mut overlapped = OVERLAPPED::default();
    overlapped.Anonymous.Anonymous.Offset = base as u32;
    overlapped.Anonymous.Anonymous.OffsetHigh = (base >> 32) as u32;
    let mut read = 0u32;
    // SAFETY: the buffer is 4 KiB aligned and 8 KiB long; the handle is synchronous, so
    // the OVERLAPPED only carries the offset and outlives the call.
    let ok = unsafe {
        ReadFile(
            handle.0,
            buffer.as_mut_ptr(),
            (BLOCK * 2) as u32,
            &mut read,
            &mut overlapped,
        )
    };
    let read = read as usize;
    (ok != 0 && read >= skip + 1084).then(|| buffer[skip..read].to_vec())
}

fn ioctl(handle: &Owned, code: u32) -> bool {
    let mut returned = 0u32;
    // SAFETY: no input or output buffers; the handle is valid.
    unsafe {
        DeviceIoControl(
            handle.0,
            code,
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut(),
        ) != 0
    }
}

/// Lock the volume and unlock it at once. False when another program holds it open (or it
/// cannot be opened). Never dismounts.
pub(super) fn lock_test(volume: &str) -> bool {
    let path = volume.trim_end_matches('\\');
    let Some(handle) = Owned::open(path, GENERIC_READ | GENERIC_WRITE, 0) else {
        return false;
    };
    if !ioctl(&handle, FSCTL_LOCK_VOLUME) {
        return false;
    }
    ioctl(&handle, FSCTL_UNLOCK_VOLUME);
    true
}

fn read_wide(text: *const u16) -> Option<String> {
    if text.is_null() {
        return None;
    }
    // SAFETY: the API returns NUL-terminated strings inside the buffer it filled.
    let len = (0..).take_while(|&i| unsafe { *text.add(i) } != 0).count();
    // SAFETY: `len` characters before the NUL were just read.
    let slice = unsafe { std::slice::from_raw_parts(text, len) };
    Some(String::from_utf16_lossy(slice))
}

fn hosts_of(disk: u32) -> Option<Vec<String>> {
    let handle = Owned::open(&format!("\\\\.\\PhysicalDrive{disk}"), 0, 0)?;
    let mut size = 16 * 1024u32;
    for _ in 0..3 {
        let mut buffer = vec![0u64; size as usize / 8];
        let info = buffer.as_mut_ptr().cast::<STORAGE_DEPENDENCY_INFO>();
        let mut used = 0u32;
        // SAFETY: the buffer is 8-byte aligned and `size` bytes long; Version is set
        // before the call as the API requires.
        let code = unsafe {
            (*info).Version = STORAGE_DEPENDENCY_INFO_VERSION_2;
            GetStorageDependencyInformation(
                handle.0,
                GET_STORAGE_DEPENDENCY_FLAG_DISK_HANDLE | GET_STORAGE_DEPENDENCY_FLAG_HOST_VOLUMES,
                size,
                info,
                &mut used,
            )
        };
        if code == ERROR_INSUFFICIENT_BUFFER && used > size {
            size = used;
            continue;
        }
        if code != 0 {
            return None;
        }
        // SAFETY: on success the buffer holds `NumberEntries` version 2 entries.
        return Some(unsafe {
            let count = (*info).NumberEntries as usize;
            let first: *const STORAGE_DEPENDENCY_INFO_TYPE_2 =
                std::ptr::addr_of!((*info).Anonymous.Version2Entries).cast();
            (0..count)
                .filter_map(|i| read_wide((*first.add(i)).HostVolumeName))
                .collect()
        });
    }
    None
}

/// Host volumes of every attached virtual disk in `disks`; `None` when any of them could
/// not be asked, so the caller refuses rather than guess.
pub(super) fn host_volumes(disks: &[u32]) -> Option<Vec<String>> {
    let mut hosts = Vec::new();
    for disk in disks {
        hosts.extend(hosts_of(*disk)?);
    }
    Some(hosts)
}
