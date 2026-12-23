//! The words that name the operating system. Every string of Vault, Drive Sync, lock-on-removal
//! and Settings that names the OS goes through here (A.8 wording table).
//!
//! The Vault, Drive Sync and tray packages are the first callers, so dead-code warnings are off.
#![allow(dead_code)]

/// An operating system family for wording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Os {
    /// Windows.
    Windows,
    /// macOS.
    Mac,
    /// Linux and everything else.
    Linux,
}

/// The OS this build runs on.
pub(crate) const CURRENT: Os = if cfg!(windows) {
    Os::Windows
} else if cfg!(target_os = "macos") {
    Os::Mac
} else {
    Os::Linux
};

/// "this PC", "this Mac" or "this computer".
pub(crate) const fn this_device_for(os: Os) -> &'static str {
    match os {
        Os::Windows => "this PC",
        Os::Mac => "this Mac",
        Os::Linux => "this computer",
    }
}

/// The file manager.
pub(crate) const fn file_manager_for(os: Os) -> &'static str {
    match os {
        Os::Windows => "File Explorer",
        Os::Mac => "Finder",
        Os::Linux => "the file manager",
    }
}

/// The biometric unlock, when there is one. The Mac App Store edition has none (no passkey sheet).
pub(crate) const fn biometric_for(os: Os, store: bool) -> Option<&'static str> {
    match os {
        Os::Windows => Some("Windows Hello"),
        Os::Mac if !store => Some("Touch ID or passkey"),
        Os::Mac | Os::Linux => None,
    }
}

/// When the OS locks the session, as a clause: "when {…}".
pub(crate) const fn os_lock_for(os: Os) -> &'static str {
    match os {
        Os::Windows => "Windows locks or sleeps",
        Os::Mac => "the Mac locks or sleeps",
        Os::Linux => "the session locks",
    }
}

/// "Recycle Bin" or "Trash".
pub(crate) const fn trash_name_for(os: Os) -> &'static str {
    match os {
        Os::Windows => "Recycle Bin",
        Os::Mac | Os::Linux => "Trash",
    }
}

/// "this PC", "this Mac" or "this computer".
pub(crate) const fn this_device() -> &'static str {
    this_device_for(CURRENT)
}

/// "File Explorer", "Finder" or "the file manager".
pub(crate) const fn file_manager() -> &'static str {
    file_manager_for(CURRENT)
}

/// "Windows Hello", "Touch ID or passkey", or none.
pub(crate) const fn biometric() -> Option<&'static str> {
    biometric_for(CURRENT, crate::edition::STORE)
}

/// "Windows locks or sleeps", "the Mac locks or sleeps" or "the session locks".
pub(crate) const fn os_lock() -> &'static str {
    os_lock_for(CURRENT)
}

/// "Recycle Bin" or "Trash".
pub(crate) const fn trash_name() -> &'static str {
    trash_name_for(CURRENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_wording() {
        assert_eq!(this_device_for(Os::Windows), "this PC");
        assert_eq!(file_manager_for(Os::Windows), "File Explorer");
        assert_eq!(biometric_for(Os::Windows, false), Some("Windows Hello"));
        assert_eq!(os_lock_for(Os::Windows), "Windows locks or sleeps");
        assert_eq!(trash_name_for(Os::Windows), "Recycle Bin");
    }

    #[test]
    fn mac_wording_and_the_store_edition_has_no_biometric() {
        assert_eq!(this_device_for(Os::Mac), "this Mac");
        assert_eq!(file_manager_for(Os::Mac), "Finder");
        assert_eq!(biometric_for(Os::Mac, false), Some("Touch ID or passkey"));
        assert_eq!(biometric_for(Os::Mac, true), None);
        assert_eq!(os_lock_for(Os::Mac), "the Mac locks or sleeps");
        assert_eq!(trash_name_for(Os::Mac), "Trash");
    }

    #[test]
    fn linux_wording() {
        assert_eq!(this_device_for(Os::Linux), "this computer");
        assert_eq!(file_manager_for(Os::Linux), "the file manager");
        assert_eq!(biometric_for(Os::Linux, false), None);
        assert_eq!(os_lock_for(Os::Linux), "the session locks");
        assert_eq!(trash_name_for(Os::Linux), "Trash");
    }

    #[test]
    fn the_current_os_wording_matches_this_build() {
        let want = if cfg!(windows) {
            ("this PC", "Recycle Bin")
        } else if cfg!(target_os = "macos") {
            ("this Mac", "Trash")
        } else {
            ("this computer", "Trash")
        };
        assert_eq!((this_device(), trash_name()), want);
        assert_eq!(file_manager(), file_manager_for(CURRENT));
        assert_eq!(os_lock(), os_lock_for(CURRENT));
        assert_eq!(
            biometric().is_some(),
            cfg!(windows) || (cfg!(target_os = "macos") && !crate::edition::STORE)
        );
    }
}
