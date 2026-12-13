//! Requests a view hands back to the modal.

use std::path::PathBuf;

use sweeploom_core::ProcessKey;

use super::{InspectTab, Scope, Subject};

/// Requests a view hands back to the modal.
#[derive(Clone, Debug)]
pub(crate) enum Action {
    /// Close the modal.
    Close,
    /// Change scope.
    Scope(Scope),
    /// Change tab.
    Tab(InspectTab),
    /// Replace the subject.
    Subject(Subject, Scope),
    /// Stop these processes.
    Stop(Vec<ProcessKey>),
    /// Reveal a path.
    OpenPath(PathBuf),
    /// Copy text.
    Copy(String),
    /// Set the Network tab filter.
    Filter(String),
    /// Show or hide the stop confirmation.
    ConfirmStop(bool),
    /// Set the Disk tab filter.
    DiskFilter(String),
    /// Expand or collapse a folder on the Disk tab.
    ToggleFolder(PathBuf),
    /// Read the open files again now.
    RefreshDisk,
    /// Close the modal and open this Watch alert.
    Alert(crate::watch::AlertId),
    /// Rewound: move the timeline to this time.
    Seek(std::time::SystemTime),
    /// Rewound: go back to live.
    BackToLive,
}
