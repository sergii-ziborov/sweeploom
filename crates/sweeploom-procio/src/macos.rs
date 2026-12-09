//! macOS: libproc fd listing, vnode paths and `proc_pid_rusage` disk bytes.

use std::ffi::CStr;
use std::io::Error;
use std::mem::{offset_of, size_of};
use std::path::PathBuf;

use sweeploom_core::ProcessKey;

use crate::watch::{self, NO_HOOKS, Outcome, Shared};
use crate::{Access, IoTotals, Limits, Listing, OpenFile, OpenKind, paths};

/// `PROC_PIDFDVNODEPATHINFO` in `sys/proc_info.h`.
const PROC_PIDFDVNODEPATHINFO: i32 = 2;
/// `VDIR` in `sys/vnode.h`.
const VDIR: i32 = 2;

/// `struct proc_fileinfo`.
#[repr(C)]
#[derive(Clone, Copy)]
struct ProcFileInfo {
    fi_openflags: u32,
    fi_status: u32,
    fi_offset: i64,
    fi_type: i32,
    fi_guardflags: u32,
}

/// `struct vnode_fdinfowithpath`.
#[repr(C)]
struct VnodeFdInfoWithPath {
    pfi: ProcFileInfo,
    pvip: libc::vnode_info_path,
}

const _: () = assert!(size_of::<ProcFileInfo>() == 24);
const _: () = assert!(offset_of!(VnodeFdInfoWithPath, pvip) == 24);
const _: () = assert!(offset_of!(VnodeFdInfoWithPath, pvip.vip_path) == 176);
const _: () = assert!(size_of::<VnodeFdInfoWithPath>() == 1200);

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
    let mut live = Vec::new();
    let mut groups = Vec::new();
    for key in keys {
        match start_unix_s(key.pid) {
            Err(err) => {
                sink(*key, denied(&err));
                continue;
            }
            Ok(os) if !same_start(*key, os) => {
                sink(*key, Listing::Gone);
                continue;
            }
            Ok(_) => {}
        }
        match vnode_fds(key.pid) {
            Ok(fds) => {
                let items = fds
                    .into_iter()
                    .filter(|fd| !watch::skipped((key.pid, *fd as u64)))
                    .take(limits.max_handles)
                    .map(|fd| ((key.pid, fd as u64), (key.pid, fd)))
                    .collect();
                live.push(*key);
                groups.push(items);
            }
            Err(err) => sink(*key, denied(&err)),
        }
    }
    if live.is_empty() {
        return;
    }
    let work = |_member: usize, (pid, fd): (u32, i32), _shared: &Shared| inspect(pid, fd);
    watch::run(groups, limits, work, &NO_HOOKS, &mut |member, listing| {
        sink(live[member], listing);
    });
}

fn denied(err: &Error) -> Listing {
    match err.raw_os_error() {
        Some(libc::ESRCH) => Listing::Gone,
        Some(libc::EPERM) | Some(libc::EACCES) => Listing::Denied(Access::OtherUser),
        code => Listing::Denied(Access::Other(code.unwrap_or(0))),
    }
}

fn same_start(key: ProcessKey, os: u64) -> bool {
    key.started_at_unix_ms == 0 || os.abs_diff(key.started_at_unix_ms / 1000) <= 1
}

pub(crate) fn start_unix_s(pid: u32) -> Result<u64, Error> {
    // SAFETY: `proc_bsdinfo` is plain old data; all-zero is a valid value.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = size_of::<libc::proc_bsdinfo>() as i32;
    // SAFETY: `info` is writable for exactly `size` bytes.
    let got = unsafe {
        libc::proc_pidinfo(
            pid as i32,
            libc::PROC_PIDTBSDINFO,
            0,
            std::ptr::from_mut(&mut info).cast(),
            size,
        )
    };
    if got != size {
        let err = Error::last_os_error();
        return Err(if got == 0 && err.raw_os_error() == Some(0) {
            Error::from_raw_os_error(libc::ESRCH)
        } else {
            err
        });
    }
    Ok(info.pbi_start_tvsec)
}

/// File descriptors of `pid` that are vnodes.
fn vnode_fds(pid: u32) -> Result<Vec<i32>, Error> {
    let record = size_of::<libc::proc_fdinfo>();
    // SAFETY: a null buffer with size 0 asks only for the needed byte count.
    let need = unsafe {
        libc::proc_pidinfo(
            pid as i32,
            libc::PROC_PIDLISTFDS,
            0,
            std::ptr::null_mut(),
            0,
        )
    };
    if need <= 0 {
        return Err(Error::last_os_error());
    }
    let count = (need as usize / record).min(16_384);
    // SAFETY: `proc_fdinfo` is plain old data; all-zero is a valid value.
    let mut fds: Vec<libc::proc_fdinfo> = vec![unsafe { std::mem::zeroed() }; count];
    let bytes = (count * record) as i32;
    // SAFETY: `fds` is writable for exactly `bytes` bytes.
    let got = unsafe {
        libc::proc_pidinfo(
            pid as i32,
            libc::PROC_PIDLISTFDS,
            0,
            fds.as_mut_ptr().cast(),
            bytes,
        )
    };
    if got <= 0 {
        return Err(Error::last_os_error());
    }
    fds.truncate((got as usize / record).min(count));
    Ok(fds
        .iter()
        .filter(|fd| fd.proc_fdtype == libc::PROX_FDTYPE_VNODE as u32)
        .map(|fd| fd.proc_fd)
        .collect())
}

fn inspect(pid: u32, fd: i32) -> Outcome {
    // SAFETY: plain old data; all-zero is a valid value.
    let mut info: VnodeFdInfoWithPath = unsafe { std::mem::zeroed() };
    let size = size_of::<VnodeFdInfoWithPath>() as i32;
    // SAFETY: `info` is writable for exactly `size` bytes.
    let got = unsafe {
        libc::proc_pidfdinfo(
            pid as i32,
            fd,
            PROC_PIDFDVNODEPATHINFO,
            std::ptr::from_mut(&mut info).cast(),
            size,
        )
    };
    if got != size {
        return Outcome::Failed;
    }
    let Ok(path) = CStr::from_bytes_until_nul(path_bytes(&info.pvip.vip_path)) else {
        return Outcome::Failed;
    };
    let Ok(text) = path.to_str() else {
        return Outcome::Failed;
    };
    if !text.starts_with('/') {
        return Outcome::NotFile;
    }
    let kind = if info.pvip.vip_vi.vi_type == VDIR {
        OpenKind::Dir
    } else {
        OpenKind::File
    };
    let (read, write) = paths::bsd_access(info.pfi.fi_openflags, kind);
    Outcome::File(OpenFile {
        path: PathBuf::from(text),
        kind,
        read,
        write,
    })
}

/// The `MAXPATHLEN` path buffer as bytes. libc spells it `[[c_char; 32]; 32]`.
fn path_bytes(raw: &[[libc::c_char; 32]; 32]) -> &[u8] {
    const _: () = assert!(size_of::<[[libc::c_char; 32]; 32]>() == 1024);
    // SAFETY: the nested array is 1024 contiguous `c_char`s with no padding;
    // `c_char` and `u8` share size and alignment and every bit pattern is valid.
    unsafe { std::slice::from_raw_parts(raw.as_ptr().cast::<u8>(), 1024) }
}

pub(crate) fn io_totals_many(keys: &[ProcessKey]) -> Vec<(ProcessKey, Result<IoTotals, Access>)> {
    keys.iter().map(|key| (*key, io_totals(*key))).collect()
}

fn io_totals(key: ProcessKey) -> Result<IoTotals, Access> {
    match start_unix_s(key.pid) {
        Ok(os) if same_start(key, os) => {}
        Ok(_) => return Err(Access::Other(libc::ESRCH)),
        Err(err) => return Err(access_of(&err)),
    }
    // SAFETY: `rusage_info_v2` is plain old data; all-zero is a valid value.
    let mut usage: libc::rusage_info_v2 = unsafe { std::mem::zeroed() };
    // SAFETY: `usage` is a live `rusage_info_v2`, the struct RUSAGE_INFO_V2 fills.
    let rc = unsafe {
        libc::proc_pid_rusage(
            key.pid as i32,
            libc::RUSAGE_INFO_V2,
            std::ptr::from_mut(&mut usage).cast(),
        )
    };
    if rc != 0 {
        return Err(access_of(&Error::last_os_error()));
    }
    Ok(IoTotals {
        read_bytes: usage.ri_diskio_bytesread,
        write_bytes: usage.ri_diskio_byteswritten,
        other_bytes: None,
        logical: None,
        history_ok: true,
    })
}

fn access_of(err: &Error) -> Access {
    match err.raw_os_error() {
        Some(libc::EPERM) | Some(libc::EACCES) => Access::OtherUser,
        code => Access::Other(code.unwrap_or(0)),
    }
}
