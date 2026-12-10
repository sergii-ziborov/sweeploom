//! Platform-correct names for the recoverable bin and the file manager.
//!
//! Every user-visible string that mentions either goes through here, so a
//! Windows user never reads "Finder" and a Mac user never reads "Recycle Bin".

/// Operating system families that differ in wording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Os {
    Windows,
    Mac,
    Other,
}

/// The OS this build runs on.
pub(crate) const NOW: Os = if cfg!(windows) {
    Os::Windows
} else if cfg!(target_os = "macos") {
    Os::Mac
} else {
    Os::Other
};

/// Where "move to trash" puts things: "Recycle Bin" on Windows, "Trash" elsewhere.
pub(crate) const fn trash_name_for(os: Os) -> &'static str {
    match os {
        Os::Windows => "Recycle Bin",
        Os::Mac | Os::Other => "Trash",
    }
}

/// The file manager's name on `os`.
pub(crate) const fn file_manager_for(os: Os) -> &'static str {
    match os {
        Os::Windows => "File Explorer",
        Os::Mac => "Finder",
        Os::Other => "file manager",
    }
}

/// "Recycle Bin" or "Trash".
pub(crate) const fn trash_name() -> &'static str {
    trash_name_for(NOW)
}

/// "File Explorer", "Finder" or "file manager".
pub(crate) const fn file_manager() -> &'static str {
    file_manager_for(NOW)
}

/// "Show in File Explorer" / "Show in Finder" / "Show in file manager".
pub(crate) fn show_in(os: Os) -> String {
    format!("Show in {}", file_manager_for(os))
}

/// Label of every reveal button and menu entry.
pub(crate) fn reveal_label() -> String {
    show_in(NOW)
}

/// Pill text for rows that can only be moved to the bin by hand.
pub(crate) const fn manual_label() -> &'static str {
    match NOW {
        Os::Windows => "manual Recycle Bin",
        Os::Mac | Os::Other => "manual Trash",
    }
}

/// "Move to Recycle Bin…" / "Move to Trash…": the button that opens the confirmation.
pub(crate) fn move_to_trash_label() -> String {
    format!("Move to {}…", trash_name())
}

/// What the confirmation explains: where items go and how to get them back.
pub(crate) fn trash_explainer(os: Os) -> String {
    let bin = trash_name_for(os);
    format!("Items go to the {bin} and can be restored from it. Space is freed after you empty it.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_the_os() {
        assert_eq!(trash_name_for(Os::Windows), "Recycle Bin");
        assert_eq!(trash_name_for(Os::Mac), "Trash");
        assert_eq!(trash_name_for(Os::Other), "Trash");
        assert_eq!(file_manager_for(Os::Windows), "File Explorer");
        assert_eq!(file_manager_for(Os::Mac), "Finder");
        assert_eq!(file_manager_for(Os::Other), "file manager");
        assert_eq!(show_in(Os::Windows), "Show in File Explorer");
        assert_eq!(show_in(Os::Mac), "Show in Finder");
    }

    #[test]
    fn current_os_matches_the_build_target() {
        assert_eq!(NOW == Os::Windows, cfg!(windows));
        assert_eq!(NOW == Os::Mac, cfg!(target_os = "macos"));
        assert_eq!(reveal_label(), show_in(NOW));
        assert!(move_to_trash_label().ends_with('…'));
    }

    #[test]
    fn explainer_names_only_the_platform_bin() {
        let windows = trash_explainer(Os::Windows);
        assert!(windows.contains("Recycle Bin"));
        assert!(!windows.contains("Finder") && !windows.contains("macOS"));
        let mac = trash_explainer(Os::Mac);
        assert!(mac.contains("Trash") && !mac.contains("Recycle"));
        assert!(mac.contains("restore") && mac.contains("freed"));
    }
}
