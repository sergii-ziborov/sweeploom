//! Linux and macOS: no window or tab titles. The reasons are stated, not
//! papered over.

use super::{OpenWindow, Support, TabRead, Target};

pub(crate) fn support() -> Support {
    Support {
        windows: false,
        tabs: false,
        reason: if cfg!(target_os = "macos") {
            "macOS gives window titles only to apps with the Screen Recording permission, \
             which SweepLoom does not ask for. Roles come from the command line."
        } else {
            "Window titles need an X11 or Wayland client, which SweepLoom does not link. \
             Roles come from the command line."
        },
    }
}

pub(crate) fn windows(_pids: &[u32]) -> Vec<OpenWindow> {
    Vec::new()
}

pub(crate) fn tab_windows(_pids: &[u32]) -> Vec<Target> {
    Vec::new()
}

pub(crate) fn tabs(_targets: &[Target]) -> TabRead {
    TabRead::default()
}
