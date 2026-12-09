//! `SystemProcessInformation`: pids, create times and I/O transfer counts for
//! every process in one snapshot, without opening any of them.

use std::mem::size_of;

use sweeploom_core::ProcessKey;
use windows_sys::Win32::Foundation::ERROR_INVALID_PARAMETER;
use windows_sys::Win32::System::Threading::PROCESS_QUERY_LIMITED_INFORMATION;

use crate::win_query::{self, CLASS_PROCESSES, PROCESSES, u32_at, u64_at, usize_at};
use crate::{Access, IoTotals};

/// One process from the snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ProcInfo {
    pub(crate) pid: u32,
    /// `FILETIME` ticks (100 ns since 1601).
    pub(crate) create_time: u64,
    pub(crate) read: u64,
    pub(crate) write: u64,
    pub(crate) other: u64,
}

/// Field offsets of `SYSTEM_PROCESS_INFORMATION` (phnt) for this pointer width.
struct Layout {
    create: usize,
    pid: usize,
    read: usize,
    write: usize,
    other: usize,
    /// Size of the fixed part (before `Threads[]`).
    fixed: usize,
}

const LAYOUT: Layout = if size_of::<usize>() == 8 {
    Layout {
        create: 32,
        pid: 80,
        read: 232,
        write: 240,
        other: 248,
        fixed: 256,
    }
} else {
    Layout {
        create: 32,
        pid: 68,
        read: 160,
        write: 168,
        other: 176,
        fixed: 184,
    }
};

const UNIX_EPOCH_AS_FILETIME_S: u64 = 11_644_473_600;
/// Win32 code reported for a process that no longer exists.
pub(crate) const GONE: u32 = ERROR_INVALID_PARAMETER;

pub(crate) fn snapshot() -> Result<Vec<ProcInfo>, i32> {
    let buf = win_query::query(CLASS_PROCESSES, &PROCESSES)?;
    Ok(parse(buf.bytes()))
}

/// Walk the `NextEntryOffset` chain. Every entry is bounds-checked; a
/// malformed chain ends the walk instead of reading past the buffer.
pub(crate) fn parse(bytes: &[u8]) -> Vec<ProcInfo> {
    let mut out = Vec::new();
    let mut at = 0_usize;
    while let Some(entry) = at
        .checked_add(LAYOUT.fixed)
        .and_then(|end| bytes.get(at..end))
    {
        out.push(ProcInfo {
            pid: usize_at(entry, LAYOUT.pid).unwrap_or(0) as u32,
            create_time: u64_at(entry, LAYOUT.create).unwrap_or(0),
            read: u64_at(entry, LAYOUT.read).unwrap_or(0),
            write: u64_at(entry, LAYOUT.write).unwrap_or(0),
            other: u64_at(entry, LAYOUT.other).unwrap_or(0),
        });
        let next = u32_at(entry, 0).unwrap_or(0) as usize;
        if next == 0 {
            break;
        }
        at = match at.checked_add(next) {
            Some(value) => value,
            None => break,
        };
    }
    out
}

/// Process start in whole Unix seconds, when the snapshot has one.
pub(crate) fn start_unix_s(create_time: u64) -> Option<u64> {
    (create_time / 10_000_000).checked_sub(UNIX_EPOCH_AS_FILETIME_S)
}

/// PID-reuse check at second granularity, ±1 s. A key without a start time passes.
pub(crate) fn key_matches(key: ProcessKey, info: &ProcInfo) -> bool {
    if key.started_at_unix_ms == 0 {
        return true;
    }
    let Some(os) = start_unix_s(info.create_time) else {
        return false;
    };
    os.abs_diff(key.started_at_unix_ms / 1000) <= 1
}

/// The live process for `key`, or `None` when it is gone or the pid was reused.
pub(crate) fn find(procs: &[ProcInfo], key: ProcessKey) -> Option<&ProcInfo> {
    procs
        .iter()
        .find(|info| info.pid == key.pid)
        .filter(|info| key_matches(key, info))
}

pub(crate) fn io_totals_many(keys: &[ProcessKey]) -> Vec<(ProcessKey, Result<IoTotals, Access>)> {
    let procs = match snapshot() {
        Ok(procs) => procs,
        Err(status) => {
            return keys
                .iter()
                .map(|key| (*key, Err(Access::Other(status))))
                .collect();
        }
    };
    keys.iter()
        .map(|key| {
            let Some(info) = find(&procs, *key) else {
                return (*key, Err(Access::Other(GONE as i32)));
            };
            let history_ok =
                win_query::open_process(PROCESS_QUERY_LIMITED_INFORMATION, key.pid).is_ok();
            let totals = IoTotals {
                read_bytes: info.read,
                write_bytes: info.write,
                other_bytes: Some(info.other),
                logical: None,
                history_ok,
            };
            (*key, Ok(totals))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(next: u32, pid: usize, read: u64) -> Vec<u8> {
        let mut raw = vec![0_u8; LAYOUT.fixed];
        raw[0..4].copy_from_slice(&next.to_le_bytes());
        raw[LAYOUT.pid..LAYOUT.pid + size_of::<usize>()].copy_from_slice(&pid.to_le_bytes());
        raw[LAYOUT.read..LAYOUT.read + 8].copy_from_slice(&read.to_le_bytes());
        raw
    }

    #[test]
    fn walk_follows_offsets_and_stops_at_the_buffer_end() {
        let mut bytes = entry(LAYOUT.fixed as u32 + 16, 4, 7);
        bytes.extend_from_slice(&[0_u8; 16]);
        bytes.extend(entry(0, 1234, 9));
        let procs = parse(&bytes);
        assert_eq!(procs.len(), 2);
        assert_eq!((procs[1].pid, procs[1].read), (1234, 9));
        let broken = entry(64, 5, 1);
        assert_eq!(parse(&broken).len(), 1, "a chain past the end stops");
    }

    #[test]
    fn key_check_is_second_granular() {
        let unix_s = 1_700_000_000_u64;
        let info = ProcInfo {
            pid: 9,
            create_time: (unix_s + UNIX_EPOCH_AS_FILETIME_S) * 10_000_000 + 4_000_000,
            read: 0,
            write: 0,
            other: 0,
        };
        let key = |ms: u64| ProcessKey {
            pid: 9,
            started_at_unix_ms: ms,
        };
        assert!(key_matches(key(unix_s * 1000), &info));
        assert!(key_matches(key((unix_s + 1) * 1000 + 999), &info));
        assert!(!key_matches(key((unix_s + 5) * 1000), &info));
        assert!(key_matches(key(0), &info));
    }
}
