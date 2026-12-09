//! Windows-only live checks of the parsed layouts.

use std::collections::HashSet;

use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessIoCounters, IO_COUNTERS};

use super::{lock, own_key};
use crate::{win_handles, win_io};

#[test]
fn handle_table_covers_many_processes_at_medium_integrity() {
    let _guard = lock();
    let buf = crate::win_query::query(crate::win_query::CLASS_HANDLES, &crate::win_query::HANDLES)
        .expect("handle table");
    let entries = win_handles::parse(buf.bytes(), |_| true);
    let pids: HashSet<u32> = entries.iter().map(|entry| entry.pid).collect();
    assert!(pids.len() >= 10, "only {} pids", pids.len());
    let (_, file_type) = win_handles::snapshot(&HashSet::new()).expect("snapshot");
    assert!(file_type.is_some(), "the File type index was found");
}

#[test]
fn process_snapshot_offsets_match_the_documented_apis() {
    let _guard = lock();
    let key = own_key();
    let procs = win_io::snapshot().expect("process snapshot");
    let ours = win_io::find(&procs, key).expect("own entry with a matching start time");
    let mut counters = IO_COUNTERS {
        ReadOperationCount: 0,
        WriteOperationCount: 0,
        OtherOperationCount: 0,
        ReadTransferCount: 0,
        WriteTransferCount: 0,
        OtherTransferCount: 0,
    };
    // SAFETY: pseudo handle and a live IO_COUNTERS out slot.
    let ok = unsafe { GetProcessIoCounters(GetCurrentProcess(), &mut counters) };
    assert_ne!(ok, 0);
    let mib = 1 << 20;
    assert!(
        ours.read.abs_diff(counters.ReadTransferCount) <= mib,
        "read {ours:?}"
    );
    assert!(
        ours.write.abs_diff(counters.WriteTransferCount) <= mib,
        "write {ours:?}"
    );
    let start = win_io::start_unix_s(ours.create_time).expect("create time");
    assert_eq!(start, key.started_at_unix_ms / 1000);
    assert!(procs.len() >= 10);
}
