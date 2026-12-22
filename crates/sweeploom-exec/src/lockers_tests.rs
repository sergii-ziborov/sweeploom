#[cfg(windows)]
use super::lockers_windows::{acceptable, normalize_rm_path, parts_to_unix_ms};
#[cfg(windows)]
use windows_sys::Win32::System::RestartManager::{RmConsole, RmCritical};

#[cfg(windows)]
#[test]
fn self_critical_and_unknown_processes_are_refused() {
    let me = std::process::id();
    assert!(acceptable(4, 10, RmCritical, me).is_none());
    assert!(acceptable(me, 10, RmConsole, me).is_none());
    assert!(acceptable(42, 0, RmConsole, me).is_none());
    let key = acceptable(42, 10, RmConsole, me).unwrap();
    assert_eq!(key.pid, 42);
    assert_eq!(key.started_at_unix_ms, 10);
}

#[cfg(windows)]
#[test]
fn windows_file_time_is_converted_without_epoch_overflow() {
    assert_eq!(parts_to_unix_ms(0, 0), None);
    let milliseconds = 1_700_000_000_000_u64;
    let ticks = (milliseconds + 11_644_473_600_000) * 10_000;
    let low = ticks as u32;
    let high = (ticks >> 32) as u32;
    assert_eq!(parts_to_unix_ms(low, high), Some(milliseconds));
}

#[cfg(windows)]
#[test]
fn restart_manager_receives_ordinary_windows_paths() {
    assert_eq!(
        normalize_rm_path(r"\\?\C:\Users\me\old.bin"),
        r"C:\Users\me\old.bin"
    );
    assert_eq!(
        normalize_rm_path(r"\\?\UNC\server\share\old.bin"),
        r"\\server\share\old.bin"
    );
    assert_eq!(
        normalize_rm_path(r"C:\Users\me\old.bin"),
        r"C:\Users\me\old.bin"
    );
}

#[cfg(not(windows))]
#[test]
fn unsupported_platforms_do_not_guess_lockers() {
    let error = super::locking_processes(&[std::path::PathBuf::from("/tmp/old")]).unwrap_err();
    assert!(error.contains("Unsupported"));
}
