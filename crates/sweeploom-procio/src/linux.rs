//! Linux: `/proc/<pid>/fd`, `fdinfo` and `io`. The fd walk runs on the watched
//! worker because `stat` on a dead network mount can block.

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use sweeploom_core::ProcessKey;

use crate::watch::{self, NO_HOOKS, Outcome, Shared};
use crate::{Access, IoTotals, Limits, Listing, OpenFile, OpenKind, paths};

/// `ESRCH`: reported for a process that no longer exists.
const GONE: i32 = 3;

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
        if !key_matches(*key) {
            sink(*key, Listing::Gone);
            continue;
        }
        match fs::read_dir(format!("/proc/{}/fd", key.pid)) {
            Ok(dir) => {
                let fds: Vec<((u32, u64), (u32, u64))> = dir
                    .flatten()
                    .filter_map(|entry| entry.file_name().to_str()?.parse::<u64>().ok())
                    .filter(|fd| !watch::skipped((key.pid, *fd)))
                    .take(limits.max_handles)
                    .map(|fd| ((key.pid, fd), (key.pid, fd)))
                    .collect();
                live.push(*key);
                groups.push(fds);
            }
            Err(err) => sink(*key, denied(&err)),
        }
    }
    if live.is_empty() {
        return;
    }
    let work = |_member: usize, (pid, fd): (u32, u64), _shared: &Shared| inspect(pid, fd);
    watch::run(groups, limits, work, &NO_HOOKS, &mut |member, listing| {
        sink(live[member], listing);
    });
}

fn denied(err: &std::io::Error) -> Listing {
    match err.kind() {
        ErrorKind::NotFound => Listing::Gone,
        ErrorKind::PermissionDenied => Listing::Denied(Access::OtherUser),
        _ => Listing::Denied(Access::Other(err.raw_os_error().unwrap_or(0))),
    }
}

fn inspect(pid: u32, fd: u64) -> Outcome {
    let link = PathBuf::from(format!("/proc/{pid}/fd/{fd}"));
    let Ok(target) = fs::read_link(&link) else {
        return Outcome::Failed;
    };
    let Some(text) = target.to_str() else {
        return Outcome::Failed;
    };
    if !paths::linux_keeps(text) {
        return Outcome::NotFile;
    }
    let kind = match fs::metadata(&link) {
        Ok(meta) if meta.is_dir() => OpenKind::Dir,
        _ => OpenKind::File,
    };
    let info = fs::read_to_string(format!("/proc/{pid}/fdinfo/{fd}")).unwrap_or_default();
    let (read, write) = paths::fdinfo_access(&info, kind);
    Outcome::File(OpenFile {
        path: target,
        kind,
        read,
        write,
    })
}

/// Start time from `/proc/<pid>/stat` field 22 (clock ticks after boot) and `btime`.
pub(crate) fn start_unix_s(pid: u32) -> Option<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let after_comm = stat.rsplit_once(')')?.1;
    let ticks: u64 = after_comm.split_whitespace().nth(19)?.parse().ok()?;
    let boot = fs::read_to_string("/proc/stat").ok()?;
    let btime: u64 = boot
        .lines()
        .find_map(|line| line.strip_prefix("btime "))?
        .trim()
        .parse()
        .ok()?;
    // SAFETY: `sysconf` only reads a configuration value.
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    let hz = u64::try_from(hz).ok().filter(|hz| *hz > 0)?;
    Some(btime + ticks / hz)
}

fn key_matches(key: ProcessKey) -> bool {
    if fs::metadata(format!("/proc/{}", key.pid)).is_err() {
        return false;
    }
    if key.started_at_unix_ms == 0 {
        return true;
    }
    start_unix_s(key.pid).is_some_and(|os| os.abs_diff(key.started_at_unix_ms / 1000) <= 1)
}

pub(crate) fn io_totals_many(keys: &[ProcessKey]) -> Vec<(ProcessKey, Result<IoTotals, Access>)> {
    keys.iter().map(|key| (*key, io_totals(*key))).collect()
}

fn io_totals(key: ProcessKey) -> Result<IoTotals, Access> {
    if !key_matches(key) {
        return Err(Access::Other(GONE));
    }
    let text =
        fs::read_to_string(format!("/proc/{}/io", key.pid)).map_err(|err| match err.kind() {
            ErrorKind::PermissionDenied => Access::OtherUser,
            ErrorKind::NotFound => Access::Other(GONE),
            _ => Access::Other(err.raw_os_error().unwrap_or(0)),
        })?;
    let field = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(name))
            .and_then(|value| value.trim().parse::<u64>().ok())
    };
    Ok(IoTotals {
        read_bytes: field("read_bytes:").unwrap_or(0),
        write_bytes: field("write_bytes:").unwrap_or(0),
        other_bytes: None,
        logical: field("rchar:").zip(field("wchar:")),
        history_ok: true,
    })
}
