//! Windows open files: key check, open targets, one handle snapshot, then the
//! watched worker duplicates each handle and resolves disk files only.

use std::collections::HashSet;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::AsRawHandle;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::thread::JoinHandle;

use sweeploom_core::ProcessKey;
use windows_sys::Win32::Foundation::{
    CloseHandle, DUPLICATE_SAME_ACCESS, DuplicateHandle, ERROR_ACCESS_DENIED, HANDLE,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_BASIC_INFO, FILE_NAME_NORMALIZED, FILE_TYPE_DISK, FileBasicInfo,
    GetFileInformationByHandleEx, GetFileType, GetFinalPathNameByHandleW, VOLUME_NAME_DOS,
    VOLUME_NAME_GUID, VOLUME_NAME_NT,
};
use windows_sys::Win32::System::IO::CancelSynchronousIo;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, PROCESS_DUP_HANDLE};

use crate::watch::{self, Hooks, Outcome, Shared};
use crate::win_query::{Owned, open_process};
use crate::{Access, Limits, Listing, OpenFile, OpenKind, paths, win_access, win_handles, win_io};

/// Skip key, then the handle value and its granted access.
type Item = ((u32, u64), (usize, u32));

const PATH_FIRST: usize = 1_024;
const PATH_MAX: usize = 32_768;

const HOOKS: Hooks = Hooks {
    cancel: cancel_io,
    release: close_published,
};

pub(crate) fn open_files_many(
    keys: &[ProcessKey],
    limits: &Limits,
    sink: &mut dyn FnMut(ProcessKey, Listing),
) {
    if watch::paused() {
        keys.iter()
            .for_each(|key| sink(*key, Listing::Unsupported(watch::PAUSED)));
        return;
    }
    let procs = match win_io::snapshot() {
        Ok(procs) => procs,
        Err(status) => {
            keys.iter()
                .for_each(|key| sink(*key, Listing::Denied(Access::Other(status))));
            return;
        }
    };
    let mut members: Vec<(ProcessKey, Owned)> = Vec::new();
    for key in keys {
        if win_io::find(&procs, *key).is_none() {
            sink(*key, Listing::Gone);
        } else if key.pid == 0 || key.pid == 4 {
            sink(*key, Listing::Denied(Access::Protected));
        } else {
            match open_process(PROCESS_DUP_HANDLE, key.pid) {
                Ok(target) => members.push((*key, target)),
                Err(ERROR_ACCESS_DENIED) => {
                    sink(*key, Listing::Denied(win_access::classify(key.pid)));
                }
                Err(code) => sink(*key, Listing::Denied(Access::Other(code as i32))),
            }
        }
    }
    if members.is_empty() {
        return;
    }
    let pids: HashSet<u32> = members.iter().map(|(key, _)| key.pid).collect();
    let table = win_handles::snapshot(&pids);
    let (entries, file_type) = match table {
        Ok((entries, Some(file_type))) => (entries, file_type),
        Ok((_, None)) => {
            let why = "This system did not report which handles are files.";
            members
                .iter()
                .for_each(|(key, _)| sink(*key, Listing::Unsupported(why)));
            return;
        }
        Err(status) => {
            members
                .iter()
                .for_each(|(key, _)| sink(*key, Listing::Denied(Access::Other(status))));
            return;
        }
    };
    let groups: Vec<Vec<Item>> = members
        .iter()
        .map(|(key, _)| {
            win_handles::files_of(&entries, key.pid, file_type, limits.max_handles)
                .into_iter()
                .map(|entry| {
                    (
                        (entry.pid, entry.handle as u64),
                        (entry.handle, entry.granted),
                    )
                })
                .collect()
        })
        .collect();
    drop(entries);
    let keys: Vec<ProcessKey> = members.iter().map(|(key, _)| *key).collect();
    let targets: Vec<(u32, Owned)> = members.into_iter().map(|(key, h)| (key.pid, h)).collect();
    let work = move |member: usize, (handle, granted): (usize, u32), shared: &Shared| {
        let (pid, target) = &targets[member];
        inspect(*pid, target.0, handle, granted, shared)
    };
    watch::run(groups, limits, work, &HOOKS, &mut |member, listing| {
        sink(keys[member], listing);
    });
}

/// A duplicated handle published in `Shared::published` while it is in use.
/// Whoever swaps the published value to 0 first closes it, so it closes once.
struct Dup<'a> {
    raw: HANDLE,
    shared: &'a Shared,
}

impl Drop for Dup<'_> {
    fn drop(&mut self) {
        let mine = self.shared.published.swap(0, Ordering::SeqCst);
        if mine == self.raw as usize {
            // SAFETY: we swapped our own value out, so the watchdog did not
            // close it and nobody else holds it; this is its single close.
            unsafe { CloseHandle(self.raw) };
        }
    }
}

fn inspect(pid: u32, target: HANDLE, handle: usize, granted: u32, shared: &Shared) -> Outcome {
    let mut raw: HANDLE = std::ptr::null_mut();
    // SAFETY: `target` is a live PROCESS_DUP_HANDLE handle owned by this
    // batch; `handle` is a value from its table; `raw` is a writable slot.
    let ok = unsafe {
        DuplicateHandle(
            target,
            handle as HANDLE,
            GetCurrentProcess(),
            &mut raw,
            0,
            0,
            DUPLICATE_SAME_ACCESS,
        )
    };
    if ok == 0 || raw.is_null() {
        return Outcome::Failed;
    }
    shared.published.store(raw as usize, Ordering::SeqCst);
    let dup = Dup { raw, shared };
    #[cfg(test)]
    watch::stall_hook((pid, handle as u64));
    #[cfg(not(test))]
    let _ = pid;
    // After a stall the watchdog may have closed `dup.raw`; stop before using it.
    if shared.abandon.load(Ordering::SeqCst) {
        return Outcome::Failed;
    }
    // SAFETY: `dup.raw` is a live handle we own (see `Dup`). If the watchdog
    // closed it while we were inside a call, the ownership checks between calls
    // stop us, and our results are discarded.
    if unsafe { GetFileType(dup.raw) } != FILE_TYPE_DISK {
        return Outcome::NotFile;
    }
    if shared.abandon.load(Ordering::SeqCst) {
        return Outcome::Failed;
    }
    let Some(path) = final_path(dup.raw, shared) else {
        return Outcome::Failed;
    };
    if shared.abandon.load(Ordering::SeqCst) {
        return Outcome::Failed;
    }
    let kind = kind_of(dup.raw, &path);
    let (read, write) = paths::windows_access(granted, kind);
    Outcome::File(OpenFile {
        path,
        kind,
        read,
        write,
    })
}

/// DOS path, then volume GUID, then NT device path.
fn final_path(handle: HANDLE, shared: &Shared) -> Option<PathBuf> {
    [VOLUME_NAME_DOS, VOLUME_NAME_GUID, VOLUME_NAME_NT]
        .into_iter()
        .find_map(|volume| path_with(handle, shared, FILE_NAME_NORMALIZED | volume))
        .map(|raw| PathBuf::from(paths::display_path(&raw)))
}

/// Still ours: the watchdog swaps `published` to 0 when it closes the duplicate.
fn owned(handle: HANDLE, shared: &Shared) -> bool {
    shared.published.load(Ordering::SeqCst) == handle as usize
}

fn path_with(handle: HANDLE, shared: &Shared, flags: u32) -> Option<String> {
    let mut size = PATH_FIRST;
    for _ in 0..2 {
        if !owned(handle, shared) {
            return None;
        }
        let mut buf = vec![0_u16; size];
        // SAFETY: `buf` is writable for exactly `buf.len()` WCHARs.
        let got =
            unsafe { GetFinalPathNameByHandleW(handle, buf.as_mut_ptr(), buf.len() as u32, flags) }
                as usize;
        if got == 0 {
            return None;
        }
        if got < buf.len() {
            buf.truncate(got);
            return OsString::from_wide(&buf).into_string().ok();
        }
        if got > PATH_MAX {
            return None;
        }
        size = got;
    }
    None
}

fn kind_of(handle: HANDLE, path: &PathBuf) -> OpenKind {
    let mut info = FILE_BASIC_INFO {
        CreationTime: 0,
        LastAccessTime: 0,
        LastWriteTime: 0,
        ChangeTime: 0,
        FileAttributes: 0,
    };
    // SAFETY: `info` is a live FILE_BASIC_INFO and its exact size is passed.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            handle,
            FileBasicInfo,
            std::ptr::from_mut(&mut info).cast(),
            size_of::<FILE_BASIC_INFO>() as u32,
        )
    };
    let dir = if ok != 0 {
        info.FileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0
    } else {
        std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
    };
    if dir { OpenKind::Dir } else { OpenKind::File }
}

fn cancel_io(worker: &JoinHandle<()>) {
    // SAFETY: the JoinHandle is alive, so its thread handle is valid; the call
    // only asks the kernel to cancel that thread's synchronous I/O.
    unsafe { CancelSynchronousIo(worker.as_raw_handle()) };
}

fn close_published(shared: &Shared) {
    let raw = shared.published.swap(0, Ordering::SeqCst);
    if raw != 0 {
        // SAFETY: swapping the value out made us its only owner (see `Dup`);
        // closing it while the worker waits on it is allowed and releases our
        // reference when that wait ends.
        unsafe { CloseHandle(raw as HANDLE) };
    }
}
