//! Shared data types of the autofill API.

use std::fmt;

use zeroize::Zeroizing;

use crate::Step;

/// A captured top-level window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    /// Native window handle (`HWND`).
    pub handle: isize,
    /// Owning process id.
    pub pid: u32,
    /// Executable file name only, for example `FortiClient.exe`. Empty when
    /// the image name is unreadable.
    pub exe: String,
    /// Window title.
    pub title: String,
}

/// What to type and where.
pub struct FillRequest {
    /// Window that must stay in the foreground while typing.
    pub window: isize,
    /// Process that owned the window when it was captured. Typing stops with
    /// [`FillError::FocusLost`] if the handle now belongs to another process.
    pub pid: u32,
    /// Title captured with the window. When set, the window must still show
    /// exactly this title (a browser tab switch changes it).
    pub title: Option<String>,
    /// Value for [`Step::Username`].
    pub username: Zeroizing<String>,
    /// Value for [`Step::Password`].
    pub password: Zeroizing<String>,
    /// The sequence to type.
    pub steps: Vec<Step>,
}

impl fmt::Debug for FillRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FillRequest")
            .field("window", &self.window)
            .field("username", &"<redacted>")
            .field("password", &"<redacted>")
            .field("steps", &self.steps.len())
            .finish()
    }
}

/// Why typing did not happen or stopped early.
#[derive(Debug, thiserror::Error)]
pub enum FillError {
    /// Typing into other windows is not available on this OS.
    #[error("Quick fill typing is not available on this operating system.")]
    Unsupported,
    /// The target window is no longer in the foreground.
    #[error("The target window lost focus. Nothing more was typed.")]
    FocusLost,
    /// The system refused the synthetic keystrokes.
    #[error("Windows blocked the typed input. The target may run as administrator.")]
    Blocked,
    /// A modifier key stayed down, so typing would have been garbled.
    #[error("Release the Ctrl, Alt, Shift and Windows keys, then try again.")]
    KeysHeld,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_redacts_secrets() {
        let request = FillRequest {
            window: 7,
            pid: 1,
            title: None,
            username: Zeroizing::new("alice".into()),
            password: Zeroizing::new("hunter2".into()),
            steps: vec![Step::Username],
        };
        let text = format!("{request:?}");
        assert!(!text.contains("alice") && !text.contains("hunter2"));
        assert!(text.contains("<redacted>"));
    }

    #[test]
    fn errors_have_plain_messages() {
        assert!(FillError::FocusLost.to_string().contains("lost focus"));
        assert!(FillError::KeysHeld.to_string().contains("Release"));
    }
}
