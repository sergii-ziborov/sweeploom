//! Tests that touch the OS: read-only volume identity, the hidden window, `replace_file`.
//! Nothing here inserts or removes media, ejects, or locks anything.

use std::fs;
use std::path::Path;

use super::*;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sl-devices-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[cfg(windows)]
#[test]
fn the_system_volume_is_identified_read_only_with_a_serial() {
    let guid = guid_of(&std::env::temp_dir()).unwrap();
    assert!(
        guid.starts_with("\\\\?\\Volume{") && guid.ends_with("}\\"),
        "{guid}"
    );
    let ident = identify(&guid).unwrap();
    assert_eq!(ident.guid_path, guid);
    assert!(ident.serial.is_some() && !ident.locked);
    assert!(!ident.fs.is_empty() && ident.size > 0, "{ident:?}");
    assert!(!ident.mounts.is_empty(), "the system volume has a letter");
    assert!(present_volumes().unwrap().contains(&guid));
}

#[cfg(windows)]
#[test]
fn a_path_that_is_not_a_volume_guid_is_refused_without_touching_anything() {
    assert_eq!(
        identify("C:\\").unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
}

#[cfg(windows)]
#[test]
fn the_hidden_window_is_created_never_visible_and_destroyed_on_drop() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, IsWindowVisible};

    let watcher = Watcher::start(Box::new(|_| {})).unwrap();
    let hwnd = watcher.window.hwnd();
    assert_ne!(hwnd, 0);
    // SAFETY: both calls only read the state of a window handle, valid or not.
    unsafe {
        assert_ne!(IsWindow(hwnd as _), 0);
        assert_eq!(IsWindowVisible(hwnd as _), 0, "the window is never shown");
    }
    assert!(
        watcher.registrations().interface,
        "the volume class registers"
    );
    watcher.watch_handles(Vec::new());
    drop(watcher);
    // SAFETY: as above.
    let alive = unsafe { IsWindow(hwnd as _) };
    assert_eq!(alive, 0, "drop destroys the window");
}

#[cfg(windows)]
#[test]
fn two_watchers_can_live_at_once_and_stop_independently() {
    let first = Watcher::start(Box::new(|_| {})).unwrap();
    let second = Watcher::start(Box::new(|_| {})).unwrap();
    drop(first);
    second.watch_handles(Vec::new());
    drop(second);
}

#[cfg(not(windows))]
#[test]
fn off_windows_the_event_api_is_unsupported() {
    assert_eq!(
        identify("x").unwrap_err().kind(),
        io::ErrorKind::Unsupported
    );
    assert!(Watcher::start(Box::new(|_| {})).is_err());
}

#[test]
fn replace_puts_the_new_file_in_place_and_the_old_one_in_the_backup() {
    let dir = temp_dir("replace");
    let (fin, part, backup) = (dir.join("a.txt"), dir.join("a.txt.part"), dir.join("a.bak"));
    fs::write(&fin, "old").unwrap();
    fs::write(&part, "new").unwrap();
    replace_file(&fin, &part, Some(&backup)).unwrap();
    assert_eq!(fs::read_to_string(&fin).unwrap(), "new");
    assert_eq!(fs::read_to_string(&backup).unwrap(), "old");
    assert!(!part.exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn replace_without_a_backup_and_replace_of_a_missing_file() {
    let dir = temp_dir("replace2");
    let (fin, part) = (dir.join("b.txt"), dir.join("b.part"));
    fs::write(&part, "first").unwrap();
    replace_file(&fin, &part, None).unwrap();
    assert_eq!(fs::read_to_string(&fin).unwrap(), "first");
    fs::write(&part, "second").unwrap();
    replace_file(&fin, &part, None).unwrap();
    assert_eq!(fs::read_to_string(&fin).unwrap(), "second");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn replace_over_an_existing_backup_keeps_the_newest_old_file() {
    let dir = temp_dir("replace3");
    let (fin, part, backup) = (dir.join("c.txt"), dir.join("c.part"), dir.join("c.bak"));
    fs::write(&fin, "v1").unwrap();
    fs::write(&backup, "ancient").unwrap();
    fs::write(&part, "v2").unwrap();
    replace_file(&fin, &part, Some(&backup)).unwrap();
    assert_eq!(fs::read_to_string(&fin).unwrap(), "v2");
    assert_eq!(fs::read_to_string(&backup).unwrap(), "v1");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn hidden_keeps_the_file_readable_and_background_io_starts_and_ends() {
    let dir = temp_dir("hidden");
    let file = dir.join(".meta");
    fs::write(&file, "x").unwrap();
    set_hidden(&file).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "x");
    assert!(set_hidden(Path::new("definitely/not/here")).is_err() || cfg!(not(windows)));
    let guard = background_io();
    assert_eq!(guard.is_active(), cfg!(windows));
    drop(guard);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn poll_mounts_never_fails_here() {
    assert!(poll_mounts().is_ok());
}
