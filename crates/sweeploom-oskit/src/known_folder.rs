//! Windows known folders, read from the shell and not from environment variables (feature `pipe`).
//!
//! `%APPDATA%` and `%USERPROFILE%` belong to the process: whoever starts the app sets them. The
//! known folder comes from the user's profile, so a caller that must not trust the environment
//! (the gate that decides whether the GUI answers MCP approvals) compares against this.

use std::path::PathBuf;

/// The Roaming `AppData` folder of the current user (`FOLDERID_RoamingAppData`), asked from the
/// shell with the environment ignored. `None` off Windows, or when the shell cannot answer.
#[must_use]
pub fn roaming_app_data() -> Option<PathBuf> {
    imp::roaming_app_data()
}

#[cfg(windows)]
mod imp {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;

    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{
        FOLDERID_RoamingAppData, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath,
    };

    pub(super) fn roaming_app_data() -> Option<PathBuf> {
        let mut path: *mut u16 = std::ptr::null_mut();
        // SAFETY: the folder id is a static GUID; `path` is an out pointer that the call fills on
        // success. The string is NUL-terminated, read once up to its terminator, copied, and then
        // freed with `CoTaskMemFree` exactly once (also after a failure, as the docs require).
        unsafe {
            let code = SHGetKnownFolderPath(
                &FOLDERID_RoamingAppData,
                KF_FLAG_DONT_VERIFY as u32,
                std::ptr::null_mut(),
                &mut path,
            );
            if code != 0 || path.is_null() {
                CoTaskMemFree(path.cast());
                return None;
            }
            let mut len = 0;
            while *path.add(len) != 0 {
                len += 1;
            }
            let text = OsString::from_wide(std::slice::from_raw_parts(path, len));
            CoTaskMemFree(path.cast());
            Some(PathBuf::from(text))
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::PathBuf;

    pub(super) fn roaming_app_data() -> Option<PathBuf> {
        None
    }
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    #[test]
    fn the_shell_answers_with_an_absolute_folder() {
        let folder = super::roaming_app_data().expect("the shell knows the roaming folder");
        assert!(folder.is_absolute(), "{folder:?}");
    }

    #[cfg(not(windows))]
    #[test]
    fn off_windows_there_is_no_answer() {
        assert!(super::roaming_app_data().is_none());
    }
}
