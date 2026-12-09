//! Socket fds of one process via `proc_pidinfo(PROC_PIDLISTFDS)` and `proc_pidfdinfo`.

use super::Endpoint;
use super::macos::{proc_pidfdinfo, proc_pidinfo};
use super::macos_flow::{SOCKET_INFO, TCP_STATE, endpoint_from_socket};

/// `struct proc_fdinfo`: `int proc_fd; uint32_t proc_fdtype`.
const FD_INFO: usize = 8;
const FD_SOCKET: u32 = 2;
const PROC_PIDLISTFDS: i32 = 1;
const PROC_PIDFDSOCKETINFO: i32 = 3;
/// File descriptors read per process.
const MAX_FDS: usize = 1_024;
/// Traffic sockets kept per process.
const MAX_SOCKETS: usize = 512;
const MAX_SIDE_LINKS: usize = 8;

// The offsets in `macos_flow` assume this `vinfo_stat` size.
const _: () = assert!(size_of::<libc::vinfo_stat>() == 136);
const _: () = assert!(size_of::<libc::proc_fdinfo>() == FD_INFO);

/// Sockets of `pid`, and whether a cap cut the list.
pub(super) fn sockets_of(pid: u32) -> (Vec<Endpoint>, bool) {
    let (fds, mut truncated) = fd_bytes(pid as i32);
    let mut out = Vec::new();
    let mut traffic = 0_usize;
    let mut sides = 0_usize;
    for chunk in fds.chunks_exact(FD_INFO) {
        let fd = i32::from_le_bytes(chunk[0..4].try_into().unwrap_or([0; 4]));
        let kind = u32::from_le_bytes(chunk[4..8].try_into().unwrap_or([0; 4]));
        if kind != FD_SOCKET {
            continue;
        }
        let Some(endpoint) = socket_endpoint(pid as i32, fd) else {
            continue;
        };
        if side_only(&endpoint) {
            if sides < MAX_SIDE_LINKS {
                sides += 1;
                out.push(endpoint);
            }
            continue;
        }
        if traffic == MAX_SOCKETS {
            truncated = true;
            break;
        }
        traffic += 1;
        out.push(endpoint);
    }
    (out, truncated)
}

/// A control or driver socket. It names a link and is not a port.
fn side_only(endpoint: &Endpoint) -> bool {
    endpoint.local_port == 0 && endpoint.remote.is_none() && !endpoint.listening
}

/// Raw `proc_fdinfo` records, at most `MAX_FDS`, and whether more exist.
fn fd_bytes(pid: i32) -> (Vec<u8>, bool) {
    // SAFETY: a null buffer with size 0 asks only for the needed byte count.
    let need = unsafe { proc_pidinfo(pid, PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
    if need <= 0 {
        return (Vec::new(), false);
    }
    let cap = (MAX_FDS * FD_INFO) as i32;
    let size = need.min(cap);
    let mut buf = vec![0_u8; size as usize];
    // SAFETY: `buf` is writable for exactly `size` bytes.
    let got = unsafe { proc_pidinfo(pid, PROC_PIDLISTFDS, 0, buf.as_mut_ptr().cast(), size) };
    if got <= 0 {
        return (Vec::new(), false);
    }
    buf.truncate((got as usize).min(buf.len()));
    // `need` carries kernel slack, so only a full buffer counts as cut.
    let truncated = need > cap && got >= cap;
    (buf, truncated)
}

fn socket_endpoint(pid: i32, fd: i32) -> Option<Endpoint> {
    let mut info = [0_u8; SOCKET_INFO];
    // SAFETY: `info` is writable for exactly `SOCKET_INFO` bytes, the size of
    // `struct socket_fdinfo`; the kernel writes at most that many.
    let got = unsafe {
        proc_pidfdinfo(
            pid,
            fd,
            PROC_PIDFDSOCKETINFO,
            info.as_mut_ptr().cast(),
            SOCKET_INFO as i32,
        )
    };
    if got < TCP_STATE as i32 + 4 {
        return None;
    }
    endpoint_from_socket(&info)
}
