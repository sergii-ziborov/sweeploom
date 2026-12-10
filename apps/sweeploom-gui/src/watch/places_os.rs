//! Windows OS folders that earn trust, anchored to their real location.
//!
//! A folder that is merely *named* `WindowsApps`, or a user-writable corner of
//! `%SystemRoot%` such as `Tasks` or `Temp`, must not count as an OS location.

use super::Places;

/// First folder under `%SystemRoot%` that holds OS binaries.
const OS_DIRS: &[&str] = &[
    "system32",
    "syswow64",
    "sysnative",
    "winsxs",
    "servicing",
    "systemapps",
    "immersivecontrolpanel",
    "microsoft.net",
    "uus",
    "systemresources",
    "shellexperiences",
    "assembly",
    "boot",
    "diagnostics",
];

/// Folders anywhere below `%SystemRoot%` that a standard user can write to.
const USER_WRITABLE: &[&str] = &[
    "tasks",
    "tasks_migrated",
    "temp",
    "tracing",
    "fxstmp",
    "printers",
    "dmp",
    "temporary asp.net files",
];

impl Places {
    /// `%ProgramFiles%\WindowsApps`: where packaged apps really live. The alias
    /// folder under `%LOCALAPPDATA%` is user-writable and does not count.
    pub(crate) fn windows_apps(&self, exe: &str) -> bool {
        self.windows
            && self
                .program_files
                .iter()
                .any(|dir| self.at(exe, &self.join(dir, "windowsapps")))
    }

    /// The user-writable alias folder `%LOCALAPPDATA%\Microsoft\WindowsApps`.
    pub(crate) fn windows_apps_alias(&self, exe: &str) -> bool {
        self.local
            .as_ref()
            .is_some_and(|local| self.at(exe, &self.join(local, "microsoft/windowsapps")))
    }

    /// An OS binary folder: System32, SysWOW64, WinSxS, servicing, the update
    /// stack and a program directly in `%SystemRoot%`; never its user-writable
    /// folders.
    pub(crate) fn os_root(&self, exe: &str) -> bool {
        let Some(rest) = self.below_system_root(exe) else {
            return false;
        };
        let first = rest.split('\\').next().unwrap_or("");
        let direct = !rest.contains('\\') && !rest.is_empty();
        (direct || OS_DIRS.contains(&first)) && !user_writable(rest)
    }

    /// Inside `%SystemRoot%` but in a folder any user can write to: Tasks,
    /// Temp, Tracing and the like. Other folders (an enterprise agent's) are
    /// neither trusted nor odd.
    pub(crate) fn system_root_odd(&self, exe: &str) -> bool {
        self.windows && self.below_system_root(exe).is_some_and(user_writable)
    }

    /// The part of `exe` below `%SystemRoot%`.
    fn below_system_root<'a>(&self, exe: &'a str) -> Option<&'a str> {
        let root = self.system_root.as_deref().filter(|r| self.at(exe, r))?;
        Some(exe[root.len()..].trim_start_matches('\\'))
    }
}

/// A path below `%SystemRoot%` that runs through a folder users can write to.
fn user_writable(rest: &str) -> bool {
    let below = format!("\\{rest}\\");
    USER_WRITABLE
        .iter()
        .any(|dir| below.contains(&format!("\\{dir}\\")))
        || below.contains("\\spool\\drivers\\color\\")
}
