//! Per-process TCP/UDP sockets via libproc. Byte counters stay unavailable.
//!
//! `proc_listallpids` on this OS returns a pid count, not a byte count.
//! The scan runs off the UI thread and replaces the whole table each pass.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use super::{Endpoint, PidTable};

type Scan = (HashMap<u32, Vec<Endpoint>>, HashSet<u32>);

static CACHE: Mutex<Option<Scan>> = Mutex::new(None);
static STARTED: OnceLock<()> = OnceLock::new();

pub(super) fn ready() -> bool {
    CACHE.lock().map(|guard| guard.is_some()).unwrap_or(false)
}

pub(super) fn load() -> PidTable {
    STARTED.get_or_init(|| {
        let _ = std::thread::Builder::new()
            .name("sweeploom-net".into())
            .spawn(|| {
                loop {
                    let next = scan();
                    if let Ok(mut guard) = CACHE.lock() {
                        *guard = Some(next);
                    }
                    std::thread::sleep(Duration::from_secs(2));
                }
            });
    });
    let (by_pid, truncated) = CACHE
        .lock()
        .ok()
        .and_then(|guard| guard.clone())
        .unwrap_or_default();
    PidTable { by_pid, truncated }
}

fn scan() -> Scan {
    super::macos_link::refresh();
    let mut out = HashMap::new();
    let mut cut = HashSet::new();
    for pid in list_pids() {
        let (sockets, truncated) = super::macos_fds::sockets_of(pid);
        if truncated {
            cut.insert(pid);
        }
        if !sockets.is_empty() {
            out.insert(pid, sockets);
        }
    }
    (out, cut)
}

fn list_pids() -> Vec<u32> {
    // SAFETY: a null buffer with size 0 asks only for the pid count.
    let hint = unsafe { proc_listallpids(std::ptr::null_mut(), 0) };
    if hint <= 0 || hint > 16_384 {
        return Vec::new();
    }
    let mut raw = vec![0_i32; hint as usize + 32];
    let bytes = (raw.len() * 4) as i32;
    // SAFETY: `raw` is writable for exactly `bytes` bytes.
    let got = unsafe { proc_listallpids(raw.as_mut_ptr().cast(), bytes) };
    if got <= 0 {
        return Vec::new();
    }
    raw.truncate((got as usize).min(raw.len()));
    raw.into_iter()
        .filter(|pid| *pid > 0)
        .map(|pid| pid as u32)
        .collect()
}

// libproc is part of libSystem. The buffer sizes match `proc_info.h`.
#[link(name = "proc")]
unsafe extern "C" {
    fn proc_listallpids(buffer: *mut std::ffi::c_void, buffersize: i32) -> i32;
    pub(super) fn proc_pidinfo(
        pid: i32,
        flavor: i32,
        arg: u64,
        buffer: *mut std::ffi::c_void,
        buffersize: i32,
    ) -> i32;
    pub(super) fn proc_pidfdinfo(
        pid: i32,
        fd: i32,
        flavor: i32,
        buffer: *mut std::ffi::c_void,
        buffersize: i32,
    ) -> i32;
}
