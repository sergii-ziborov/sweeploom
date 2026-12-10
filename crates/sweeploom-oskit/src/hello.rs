//! Windows Hello through `KeyCredentialManager` (WinRT). Owner: A2.
//!
//! P0 implements only [`supported`]; the other calls are stubs that return `Unsupported`.

use std::fmt;

/// Why a Hello call failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HelloError {
    /// Hello is not available on this PC or build.
    Unsupported,
    /// The person closed the prompt.
    Cancelled,
    /// The key does not exist (Hello was reset).
    NotFound,
    /// Anything else, with the OS text.
    Failed(String),
}

impl fmt::Display for HelloError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported => f.write_str("Windows Hello is not available"),
            Self::Cancelled => f.write_str("Windows Hello was cancelled"),
            Self::NotFound => f.write_str("Windows Hello was reset on this PC"),
            Self::Failed(text) => write!(f, "Windows Hello failed: {text}"),
        }
    }
}

impl std::error::Error for HelloError {}

/// `KeyCredentialManager::IsSupportedAsync()`. Blocks, so call it from a worker thread.
/// False off Windows and without the `ui` feature.
#[must_use]
pub fn supported() -> bool {
    imp::supported()
}

/// Create a Hello-protected key named `key`.
pub fn create(_key: &str) -> Result<(), HelloError> {
    Err(HelloError::Unsupported)
}

/// Sign `challenge` with the key named `key`. The Hello prompt shows.
pub fn sign(_key: &str, _challenge: &[u8; 32]) -> Result<Vec<u8>, HelloError> {
    Err(HelloError::Unsupported)
}

/// Delete the key named `key`.
pub fn delete(_key: &str) -> Result<(), HelloError> {
    Err(HelloError::Unsupported)
}

#[cfg(all(windows, feature = "ui"))]
mod imp {
    use windows::Security::Credentials::KeyCredentialManager;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

    pub(super) fn supported() -> bool {
        // SAFETY: plain COM initialization of the calling thread. A thread that is already
        // initialized (S_FALSE or a different apartment) is fine: the WinRT call below works in both.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        KeyCredentialManager::IsSupportedAsync()
            .and_then(|operation| operation.get())
            .unwrap_or(false)
    }
}

#[cfg(not(all(windows, feature = "ui")))]
mod imp {
    pub(super) fn supported() -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_capability_check_answers_without_a_prompt() {
        // Only checks that the WinRT activation links and returns; the answer depends on the PC.
        let answer: bool = supported();
        eprintln!("hello::supported() = {answer}");
    }

    #[test]
    fn stubs_say_unsupported_and_errors_read_plainly() {
        assert_eq!(create("k"), Err(HelloError::Unsupported));
        assert_eq!(sign("k", &[0; 32]), Err(HelloError::Unsupported));
        assert_eq!(delete("k"), Err(HelloError::Unsupported));
        assert!(HelloError::NotFound.to_string().contains("reset"));
    }
}
