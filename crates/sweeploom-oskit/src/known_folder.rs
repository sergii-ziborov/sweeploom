//! Windows known folders, read from the shell and not from environment variables (feature `pipe`).
//!
//! `%APPDATA%` and `%USERPROFILE%` belong to the process: whoever starts the app sets them. The
//! known folder comes from the shell, so a caller that must not trust the environment (the gate
//! that decides whether the GUI answers MCP approvals) compares against this. The shell still
//! follows per-user registry redirections of Roaming `AppData`, so the profile folder is the
//! reference for the default place.

use std::path::PathBuf;

/// The Roaming `AppData` folder of the current user (`FOLDERID_RoamingAppData`), asked from the
/// shell with the environment ignored. `None` off Windows, or when the shell cannot answer.
///
/// The shell follows `HKCU\...\User Shell Folders`, which any process of the same user can write,
/// so this alone does not prove the folder is the profile's default one: compare it with
/// [`profile`] plus `AppData\Roaming`.
#[must_use]
pub fn roaming_app_data() -> Option<PathBuf> {
    imp::folder(&imp::ROAMING)
}

/// The profile folder of the current user (`FOLDERID_Profile`, `C:\Users\<name>`). The shell
/// derives it from the profile list of the machine, not from the per-user registry keys that move
/// Roaming `AppData`. `None` off Windows, or when the shell cannot answer.
#[must_use]
pub fn profile() -> Option<PathBuf> {
    imp::folder(&imp::PROFILE)
}

#[cfg(windows)]
mod imp {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;

    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{
        FOLDERID_Profile, FOLDERID_RoamingAppData, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath,
    };
    use windows_sys::core::GUID;

    pub(super) const ROAMING: GUID = FOLDERID_RoamingAppData;
    pub(super) const PROFILE: GUID = FOLDERID_Profile;

    pub(super) fn folder(id: &GUID) -> Option<PathBuf> {
        let mut path: *mut u16 = std::ptr::null_mut();
        // SAFETY: the folder id is a static GUID; `path` is an out pointer that the call fills on
        // success. The string is NUL-terminated, read once up to its terminator, copied, and then
        // freed with `CoTaskMemFree` exactly once (also after a failure, as the docs require).
        unsafe {
            let code = SHGetKnownFolderPath(
                id,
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

    pub(super) struct Id;
    pub(super) const ROAMING: Id = Id;
    pub(super) const PROFILE: Id = Id;

    pub(super) fn folder(_id: &Id) -> Option<PathBuf> {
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

    #[cfg(windows)]
    #[test]
    fn the_shell_answers_with_an_absolute_profile_folder() {
        let profile = super::profile().expect("the shell knows the profile folder");
        assert!(profile.is_absolute(), "{profile:?}");
    }

    #[cfg(not(windows))]
    #[test]
    fn off_windows_there_is_no_answer() {
        assert!(super::roaming_app_data().is_none());
        assert!(super::profile().is_none());
    }
}
