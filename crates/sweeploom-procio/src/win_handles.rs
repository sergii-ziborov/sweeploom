//! The system handle table (`SystemExtendedHandleInformation`), parsed by offset.
//!
//! Layout (phnt): header `{ NumberOfHandles: usize, Reserved: usize }`, then
//! entries `{ Object: usize, UniqueProcessId: usize, HandleValue: usize,
//! GrantedAccess: u32, CreatorBackTraceIndex: u16, ObjectTypeIndex: u16,
//! HandleAttributes: u32, Reserved: u32 }`: 40 bytes on 64-bit, 28 on 32-bit.

use std::collections::HashSet;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING,
};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;

use crate::win_query::{self, CLASS_HANDLES, HANDLES, Owned, u16_at, u32_at, usize_at};

const W: usize = size_of::<usize>();
const HEADER: usize = 2 * W;
const ENTRY: usize = 3 * W + 16;
/// `SYNCHRONIZE` alone: the handle carries no file access.
const SYNCHRONIZE_ONLY: u32 = 0x0010_0000;

static FILE_TYPE: OnceLock<u16> = OnceLock::new();

/// One handle of one process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) pid: u32,
    pub(crate) handle: usize,
    pub(crate) granted: u32,
    pub(crate) type_index: u16,
}

/// Entries of `pids` (plus our own pid), and the `File` object type index.
///
/// The type index is learned once per run: a probe handle on our own exe is
/// open while the snapshot is taken, and its entry names the type. The big
/// kernel buffer is dropped before this returns.
pub(crate) fn snapshot(pids: &HashSet<u32>) -> Result<(Vec<Entry>, Option<u16>), i32> {
    let probe = if FILE_TYPE.get().is_none() {
        open_probe()
    } else {
        None
    };
    let own = current_pid();
    let entries = {
        let buf = win_query::query(CLASS_HANDLES, &HANDLES)?;
        parse(buf.bytes(), |pid| pid == own || pids.contains(&pid))
    };
    if let Some(probe) = &probe {
        let value = probe.0 as usize;
        if let Some(hit) = entries
            .iter()
            .find(|entry| entry.pid == own && entry.handle == value)
        {
            let _ = FILE_TYPE.set(hit.type_index);
        }
    }
    drop(probe);
    Ok((entries, FILE_TYPE.get().copied()))
}

/// Parse the table, keeping entries whose pid passes `keep`.
pub(crate) fn parse(bytes: &[u8], keep: impl Fn(u32) -> bool) -> Vec<Entry> {
    let count = usize_at(bytes, 0).unwrap_or(0);
    let fits = bytes.len().saturating_sub(HEADER) / ENTRY;
    let mut out = Vec::new();
    for index in 0..count.min(fits) {
        let at = HEADER + index * ENTRY;
        let Some(entry) = bytes.get(at..at + ENTRY) else {
            break;
        };
        let pid = usize_at(entry, W).unwrap_or(0) as u32;
        if !keep(pid) {
            continue;
        }
        out.push(Entry {
            pid,
            handle: usize_at(entry, 2 * W).unwrap_or(0),
            granted: u32_at(entry, 3 * W).unwrap_or(0),
            type_index: u16_at(entry, 3 * W + 6).unwrap_or(0),
        });
    }
    out
}

/// File handles of `pid` worth inspecting: right type, carries access, not stalled before.
pub(crate) fn files_of(entries: &[Entry], pid: u32, file_type: u16, max: usize) -> Vec<Entry> {
    entries
        .iter()
        .filter(|entry| {
            entry.pid == pid
                && entry.type_index == file_type
                && entry.granted != SYNCHRONIZE_ONLY
                && !crate::watch::skipped((pid, entry.handle as u64))
        })
        .take(max)
        .copied()
        .collect()
}

pub(crate) fn current_pid() -> u32 {
    // SAFETY: no arguments, cannot fail.
    unsafe { GetCurrentProcessId() }
}

/// Our own exe opened for attributes only: a handle of the `File` type.
fn open_probe() -> Option<Owned> {
    let exe = std::env::current_exe().ok()?;
    let wide: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: `wide` is a NUL-terminated UTF-16 path that outlives the call;
    // no security attributes or template handle.
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    (handle != INVALID_HANDLE_VALUE && !handle.is_null()).then_some(Owned(handle))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_reads_entries_by_offset_and_bounds_the_count() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&5_usize.to_le_bytes());
        bytes.extend_from_slice(&0_usize.to_le_bytes());
        for (pid, handle) in [(10_usize, 0x44_usize), (11, 0x48)] {
            bytes.extend_from_slice(&0xdead_usize.to_le_bytes());
            bytes.extend_from_slice(&pid.to_le_bytes());
            bytes.extend_from_slice(&handle.to_le_bytes());
            bytes.extend_from_slice(&0x0012_019F_u32.to_le_bytes());
            bytes.extend_from_slice(&0_u16.to_le_bytes());
            bytes.extend_from_slice(&37_u16.to_le_bytes());
            bytes.extend_from_slice(&[0_u8; 8]);
        }
        let all = parse(&bytes, |_| true);
        assert_eq!(all.len(), 2, "count says 5 but only 2 fit");
        assert_eq!(all[1].pid, 11);
        assert_eq!(all[1].handle, 0x48);
        assert_eq!(all[0].granted, 0x0012_019F);
        assert_eq!(all[0].type_index, 37);
        assert_eq!(parse(&bytes, |pid| pid == 10).len(), 1);
        let files = files_of(&all, 10, 37, 10);
        assert_eq!(files.len(), 1, "read-write handles are listed");
        assert!(files_of(&all, 10, 38, 10).is_empty());
    }
}
