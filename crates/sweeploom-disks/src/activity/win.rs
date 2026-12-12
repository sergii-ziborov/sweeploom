//! Windows disk counters: `IOCTL_DISK_PERFORMANCE` on `\\.\PhysicalDriveN`, opened with access 0.
//! Owner: package D4.
//!
//! The open asks for no access at all (a handle for queries, never for data) and the IOCTL only
//! reads the driver's counters, so no administrator rights are needed. Each read opens, asks and
//! closes again: a few microseconds, and no handle outlives the call. The record is parsed by a pure
//! function so a fixture can test it on every platform.
#![cfg_attr(not(windows), allow(dead_code))]

use crate::DiskError;

use super::{CounterSource, Counters, Device};

#[cfg(windows)]
use std::sync::Mutex;
#[cfg(windows)]
use std::time::{Duration, Instant};

/// Disk numbers tried, `0..LIMIT`.
const LIMIT: u32 = 64;
/// The scan stops after this many numbers in a row that do not exist.
const MISSES: u32 = 8;
/// Smallest record that holds every field read here (up to `StorageDeviceNumber`).
const MIN_LEN: usize = 68;
/// `IOCTL_DISK_PERFORMANCE`: `FILE_DEVICE_DISK`, function 8, `METHOD_BUFFERED`, `FILE_ANY_ACCESS`.
#[cfg(windows)]
const IOCTL_DISK_PERFORMANCE: u32 = 0x0007_0020;
/// `DISK_PERFORMANCE` on x64.
#[cfg(windows)]
const RECORD_LEN: usize = 88;
/// How long a found list of disks is trusted before the numbers are tried again.
#[cfg(windows)]
const RESCAN_AFTER: Duration = Duration::from_secs(10);

/// Reads the 88-byte `DISK_PERFORMANCE` of every disk (D4).
pub struct WinCounters;

fn le_i64(bytes: &[u8], at: usize) -> u64 {
    let raw = i64::from_le_bytes(bytes[at..at + 8].try_into().unwrap_or([0; 8]));
    u64::try_from(raw).unwrap_or(0)
}

fn le_u32(bytes: &[u8], at: usize) -> u64 {
    u64::from(u32::from_le_bytes(
        bytes[at..at + 4].try_into().unwrap_or([0; 4]),
    ))
}

/// The disk number and the counters inside one `DISK_PERFORMANCE` record.
///
/// Layout: 0 `BytesRead`, 8 `BytesWritten`, 16 `ReadTime`, 24 `WriteTime`, 32 `IdleTime` (all i64,
/// the times in 100 ns), 40 `ReadCount`, 44 `WriteCount`, 48 `QueueDepth` (u32), 56 `QueryTime`
/// (FILETIME), 64 `StorageDeviceNumber` (u32).
pub(super) fn parse_performance(bytes: &[u8]) -> Result<(u32, Counters), DiskError> {
    if bytes.len() < MIN_LEN {
        return Err(DiskError::Parse(format!(
            "The disk counter record is {} bytes, expected 88.",
            bytes.len()
        )));
    }
    let counters = Counters {
        clock_100ns: le_i64(bytes, 56),
        read_bytes: le_i64(bytes, 0),
        write_bytes: le_i64(bytes, 8),
        reads: le_u32(bytes, 40),
        writes: le_u32(bytes, 44),
        read_time_100ns: Some(le_i64(bytes, 16)),
        write_time_100ns: Some(le_i64(bytes, 24)),
        idle_100ns: Some(le_i64(bytes, 32)),
        in_flight: Some(le_u32(bytes, 48) as u32),
        ..Counters::default()
    };
    Ok((le_u32(bytes, 64) as u32, counters))
}

/// The disk numbers that exist: tries `0..64` and stops after eight misses in a row, so a machine
/// with disks 0, 1 and 5 shows all three and one with only disk 0 costs nine tries.
pub(super) fn scan_numbers(mut exists: impl FnMut(u32) -> bool) -> Vec<u32> {
    let (mut found, mut misses) = (Vec::new(), 0);
    for number in 0..LIMIT {
        if exists(number) {
            found.push(number);
            misses = 0;
        } else {
            misses += 1;
            if misses >= MISSES {
                break;
            }
        }
    }
    found
}

fn device(number: u32) -> Device {
    Device {
        local: format!("disk{number}"),
        number: Some(number),
        name: format!("Disk {number}"),
    }
}

#[cfg(windows)]
mod ffi {
    use std::os::windows::ffi::OsStrExt;

    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, GetLastError,
        INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;

    use super::{IOCTL_DISK_PERFORMANCE, RECORD_LEN};
    use crate::DiskError;

    /// The raw record of disk `number`, read with a handle opened for no access.
    pub(super) fn query(number: u32) -> Result<Vec<u8>, DiskError> {
        let path: Vec<u16> = std::ffi::OsStr::new(&format!(r"\\.\PhysicalDrive{number}"))
            .encode_wide()
            .chain([0])
            .collect();
        // SAFETY: `path` is a NUL-terminated UTF-16 string that outlives the call; access 0 asks for
        // a handle that can only query, no security attributes, no template handle.
        let handle = unsafe {
            CreateFileW(
                path.as_ptr(),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            // SAFETY: reads the calling thread's last error, nothing else.
            return Err(match unsafe { GetLastError() } {
                ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => DiskError::NotFound,
                ERROR_ACCESS_DENIED => DiskError::Denied { admin_helps: false },
                code => DiskError::Io(format!("Windows could not open Disk {number} ({code}).")),
            });
        }
        let mut out = vec![0_u8; RECORD_LEN];
        let mut returned = 0_u32;
        // SAFETY: `handle` is open; the output buffer is `RECORD_LEN` bytes and the call writes at
        // most that many; the IOCTL takes no input; no overlapped I/O.
        let ok = unsafe {
            DeviceIoControl(
                handle,
                IOCTL_DISK_PERFORMANCE,
                std::ptr::null(),
                0,
                out.as_mut_ptr().cast(),
                RECORD_LEN as u32,
                &mut returned,
                std::ptr::null_mut(),
            )
        };
        // SAFETY: `handle` came from `CreateFileW` above and is closed exactly once.
        let error = unsafe {
            let error = GetLastError();
            CloseHandle(handle);
            error
        };
        if ok == 0 {
            return Err(DiskError::Io(format!(
                "Windows would not give the counters of Disk {number} ({error})."
            )));
        }
        out.truncate(returned as usize);
        Ok(out)
    }
}

/// Disk numbers found by the last scan, and when. Shared because `WinCounters` is a unit struct.
#[cfg(windows)]
static KNOWN: Mutex<Option<(Instant, Vec<u32>)>> = Mutex::new(None);

#[cfg(windows)]
fn scan() -> Vec<u32> {
    let found = scan_numbers(|n| !matches!(ffi::query(n), Err(DiskError::NotFound)));
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    *known = Some((Instant::now(), found.clone()));
    found
}

#[cfg(windows)]
fn numbers() -> Vec<u32> {
    let cached = KNOWN
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .filter(|(at, _)| at.elapsed() < RESCAN_AFTER)
        .map(|(_, list)| list.clone());
    cached.unwrap_or_else(scan)
}

impl CounterSource for WinCounters {
    fn devices(&mut self) -> Vec<Device> {
        #[cfg(windows)]
        {
            scan().into_iter().map(device).collect()
        }
        #[cfg(not(windows))]
        {
            Vec::new()
        }
    }

    fn read(&mut self) -> Vec<(String, Result<Counters, DiskError>)> {
        #[cfg(windows)]
        {
            let mut lost = false;
            let out = numbers()
                .into_iter()
                .map(|number| {
                    let read = ffi::query(number).and_then(|bytes| parse_performance(&bytes));
                    lost |= matches!(read, Err(DiskError::NotFound));
                    (device(number).local, read.map(|(_, counters)| counters))
                })
                .collect();
            if lost {
                *KNOWN.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
            out
        }
        #[cfg(not(windows))]
        Vec::new()
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
