//! Live tests against this test process. They share one lock because the
//! watchdog test arms a process-wide hook.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::*;

static LIVE: Mutex<()> = Mutex::new(());

fn lock() -> std::sync::MutexGuard<'static, ()> {
    LIVE.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A fresh file under the target dir (next to the test binary).
fn scratch(tag: &str) -> PathBuf {
    let exe = std::env::current_exe().expect("test exe");
    let dir = exe.parent().expect("deps dir").join("procio-live");
    std::fs::create_dir_all(&dir).expect("scratch dir");
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|item| item.as_nanos())
        .unwrap_or(0);
    dir.join(format!("{tag}-{}-{nanos}.bin", std::process::id()))
}

/// Read+write open: `GENERIC_READ | GENERIC_WRITE` on Windows.
fn open_rw(path: &PathBuf) -> File {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)
        .expect("open scratch file")
}

fn own_key() -> ProcessKey {
    #[cfg(windows)]
    let unix_ms = {
        use windows_sys::Win32::Foundation::FILETIME;
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
        let mut times = [FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        }; 4];
        let [created, exited, kernel, user] = &mut times;
        // SAFETY: pseudo handle and four live FILETIME out slots.
        let ok = unsafe { GetProcessTimes(GetCurrentProcess(), created, exited, kernel, user) };
        assert_ne!(ok, 0);
        let ticks = (u64::from(times[0].dwHighDateTime) << 32) | u64::from(times[0].dwLowDateTime);
        ticks / 10_000 - 11_644_473_600_000
    };
    #[cfg(target_os = "linux")]
    let unix_ms = linux::start_unix_s(std::process::id()).expect("own start") * 1000;
    #[cfg(target_os = "macos")]
    let unix_ms = macos::start_unix_s(std::process::id()).expect("own start") * 1000;
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    let unix_ms = 0;
    ProcessKey {
        pid: std::process::id(),
        started_at_unix_ms: unix_ms,
    }
}

fn list(keys: &[ProcessKey], limits: &Limits) -> Vec<(ProcessKey, Listing)> {
    let mut seen = Vec::new();
    open_files_many(keys, limits, &mut |key, listing| seen.push((key, listing)));
    seen
}

#[test]
fn own_read_write_file_is_listed_with_write() {
    let _guard = lock();
    let path = scratch("rw");
    let mut file = open_rw(&path);
    file.write_all(b"procio").expect("write");
    let seen = list(&[own_key()], &Limits::default());
    assert_eq!(seen.len(), 1);
    let Listing::Files { items, .. } = &seen[0].1 else {
        panic!("own process must list files, got {:?}", seen[0].1);
    };
    let name = path.file_name().expect("name");
    let hit = items
        .iter()
        .find(|item| item.path.file_name() == Some(name))
        .unwrap_or_else(|| panic!("{} not among {} items", path.display(), items.len()));
    assert!(hit.write, "read-write handle must report write");
    assert!(hit.read);
    assert_eq!(hit.kind, OpenKind::File);
    drop(file);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn reused_pid_is_gone() {
    let _guard = lock();
    let mut key = own_key();
    key.started_at_unix_ms += 10_000;
    let seen = list(&[key], &Limits::default());
    assert_eq!(seen, vec![(key, Listing::Gone)]);
    assert!(io_totals_many(&[key])[0].1.is_err());
}

#[test]
fn protected_target_is_denied() {
    let _guard = lock();
    #[cfg(windows)]
    let pid = 4;
    #[cfg(not(windows))]
    let pid = 1;
    #[cfg(unix)]
    // SAFETY: `geteuid` only reads this process's credentials.
    if unsafe { libc::geteuid() } == 0 {
        return; // root can read pid 1
    }
    let key = ProcessKey {
        pid,
        started_at_unix_ms: 0,
    };
    let seen = list(&[key], &Limits::default());
    assert!(
        matches!(seen[0].1, Listing::Denied(_)),
        "got {:?}",
        seen[0].1
    );
}

#[test]
fn stalled_handle_times_out_and_is_skipped_next_time() {
    let _guard = lock();
    let path = scratch("stall");
    let file = open_rw(&path);
    #[cfg(windows)]
    let raw = std::os::windows::io::AsRawHandle::as_raw_handle(&file) as u64;
    #[cfg(unix)]
    let raw = std::os::fd::AsRawFd::as_raw_fd(&file) as u64;
    let key = own_key();
    let stall = (key.pid, raw);
    *watch::STALL_ON.lock().unwrap() = Some(stall);
    let started = Instant::now();
    let seen = list(&[key], &Limits::default());
    let took = started.elapsed();
    *watch::STALL_ON.lock().unwrap() = None;
    assert!(took < Duration::from_millis(4_500), "took {took:?}");
    assert!(
        matches!(
            seen[0].1,
            Listing::Files {
                timed_out: true,
                ..
            }
        ),
        "got {:?}",
        seen[0].1
    );
    assert!(watch::skipped(stall));
    // Keep the stalled handle open for the rest of the run: the skip-set is
    // keyed by handle value, and a reused value would hide another test's file.
    std::mem::forget(file);
}

#[test]
fn io_totals_count_our_writes() {
    let _guard = lock();
    if cfg!(target_os = "macos") && std::env::var_os("SWEEPLOOM_IO_TEST").is_none() {
        return; // APFS defers physical writes
    }
    let path = scratch("io");
    let mut file = open_rw(&path);
    let before = io_totals_many(&[own_key()])[0].1;
    file.write_all(&vec![7_u8; 1 << 20]).expect("write");
    file.sync_all().expect("sync");
    let after = io_totals_many(&[own_key()])[0].1.expect("own io totals");
    assert!(after.history_ok);
    if cfg!(windows) {
        let before = before.expect("own io totals").write_bytes;
        assert!(after.write_bytes >= before + (1 << 20), "{after:?}");
    } else if cfg!(target_os = "linux") {
        let logical = after.logical.map_or(0, |pair| pair.1);
        assert!(after.write_bytes > 0 || logical >= 1 << 20, "{after:?}");
    } else {
        assert!(after.write_bytes > 0, "{after:?}");
    }
    drop(file);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_background_stall_stops_background_only() {
    let _guard = lock();
    let limits = Limits {
        budget: Duration::from_millis(250),
        background: true,
        ..Limits::default()
    };
    let work = |_member: usize, _item: u8, _shared: &watch::Shared| {
        std::thread::sleep(Duration::from_millis(1_200));
        watch::Outcome::NotFile
    };
    watch::run(
        vec![vec![((9_998, 1), 0_u8)]],
        &limits,
        work,
        &watch::NO_HOOKS,
        &mut |_, _| {},
    );
    assert!(background_stopped());
    assert!(!paused(), "a background stall must not pause the Inspector");
    let seen = list(&[own_key()], &Limits::default());
    assert!(
        matches!(seen[0].1, Listing::Files { .. }),
        "got {:?}",
        seen[0].1
    );
    let seen = list(&[own_key()], &limits);
    assert_eq!(seen[0].1, Listing::Unsupported(budget::STOPPED));
}

#[test]
fn batches_are_serialized() {
    let _guard = lock();
    let (held_tx, held_rx) = std::sync::mpsc::channel();
    let holder = std::thread::spawn(move || {
        let _batch = budget::serialize();
        held_tx.send(()).expect("signal");
        std::thread::sleep(Duration::from_millis(300));
    });
    held_rx.recv().expect("holder started");
    let started = Instant::now();
    let seen = list(&[own_key()], &Limits::default());
    assert!(
        started.elapsed() >= Duration::from_millis(250),
        "the second batch must wait for the first"
    );
    assert_eq!(seen.len(), 1);
    holder.join().expect("holder");
}

#[cfg(windows)]
#[path = "tests_win.rs"]
mod win;
