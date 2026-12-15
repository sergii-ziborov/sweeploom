//! Windows Hello through `KeyCredentialManager` (WinRT). Owner: A2.
//!
//! The vault wraps its key with `SHA-256(label || challenge || signature)`, where the signature is
//! the deterministic RSA PKCS#1 v1.5 signature this module returns from [`sign`]. Every call that
//! can show a prompt ([`create`], [`sign`]) brings the SweepLoom window to the front first and, while
//! it runs, nudges the Hello prompt to the front (`KeyCredentialManager` takes no owner window).
//! All calls block: use a worker thread.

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

/// Create a Hello-protected key named `key` (RSA-2048, in the TPM when there is one).
/// Succeeds without a change when the key already exists, so setting up twice is harmless.
pub fn create(key: &str) -> Result<(), HelloError> {
    imp::create(key)
}

/// Sign `challenge` with the key named `key`. The Hello prompt shows.
/// Returns the raw PKCS#1 v1.5 signature; it is the same bytes every time for the same key and challenge.
pub fn sign(key: &str, challenge: &[u8; 32]) -> Result<Vec<u8>, HelloError> {
    imp::sign(key, challenge)
}

/// Delete the key named `key`. A key that is already gone is not an error.
pub fn delete(key: &str) -> Result<(), HelloError> {
    imp::delete(key)
}

/// `UserConsentVerifier` can prompt on this PC. Blocks, so call it from a worker thread.
#[must_use]
pub fn verify_available() -> bool {
    imp::verify_available()
}

/// Ask the person to confirm `message` with Windows Hello, owned by `hwnd` (or by this process's
/// main window). `Ok(true)` when verified; `Unsupported` when Hello cannot prompt here.
pub fn verify(message: &str, hwnd: Option<isize>) -> Result<bool, HelloError> {
    imp::verify(message, hwnd)
}

#[cfg(all(windows, feature = "ui"))]
mod imp {
    use windows::Security::Credentials::{
        KeyCredentialCreationOption, KeyCredentialManager, KeyCredentialStatus,
    };
    use windows::Storage::Streams::{DataReader, DataWriter, IBuffer};
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    use windows::core::{HRESULT, HSTRING};

    use super::HelloError;

    /// `NTE_NO_KEY`: what `DeleteAsync` reports for a key that is already gone.
    const KEY_MISSING: HRESULT = HRESULT(0x8009_000D_u32 as i32);
    use super::front;

    pub(super) fn init_com() {
        // SAFETY: plain COM initialization of the calling thread. A thread that is already
        // initialized (S_FALSE or a different apartment) is fine: the WinRT calls below work in both.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    }

    fn fail(error: windows::core::Error) -> HelloError {
        HelloError::Failed(error.message())
    }

    /// Turn a Hello status into `Ok` or the matching error.
    pub(super) fn check(status: KeyCredentialStatus) -> Result<(), HelloError> {
        if status == KeyCredentialStatus::Success {
            Ok(())
        } else if status == KeyCredentialStatus::NotFound {
            Err(HelloError::NotFound)
        } else if status == KeyCredentialStatus::UserCanceled
            || status == KeyCredentialStatus::UserPrefersPassword
        {
            Err(HelloError::Cancelled)
        } else if status == KeyCredentialStatus::SecurityDeviceLocked {
            Err(HelloError::Failed("the security device is locked".into()))
        } else {
            Err(HelloError::Failed("unknown error".into()))
        }
    }

    fn to_buffer(bytes: &[u8]) -> windows::core::Result<IBuffer> {
        let writer = DataWriter::new()?;
        writer.WriteBytes(bytes)?;
        writer.DetachBuffer()
    }

    fn from_buffer(buffer: &IBuffer) -> windows::core::Result<Vec<u8>> {
        let reader = DataReader::FromBuffer(buffer)?;
        let mut bytes = vec![0u8; reader.UnconsumedBufferLength()? as usize];
        reader.ReadBytes(&mut bytes)?;
        Ok(bytes)
    }

    pub(super) fn supported() -> bool {
        init_com();
        KeyCredentialManager::IsSupportedAsync()
            .and_then(|operation| operation.get())
            .unwrap_or(false)
    }

    pub(super) fn create(key: &str) -> Result<(), HelloError> {
        init_com();
        front::bring_own_window_front();
        let _watch = front::watch_prompt();
        let result = KeyCredentialManager::RequestCreateAsync(
            &HSTRING::from(key),
            KeyCredentialCreationOption::FailIfExists,
        )
        .and_then(|operation| operation.get())
        .map_err(fail)?;
        let status = result.Status().map_err(fail)?;
        if status == KeyCredentialStatus::CredentialAlreadyExists {
            return Ok(());
        }
        check(status)
    }

    pub(super) fn sign(key: &str, challenge: &[u8; 32]) -> Result<Vec<u8>, HelloError> {
        init_com();
        let opened = KeyCredentialManager::OpenAsync(&HSTRING::from(key))
            .and_then(|operation| operation.get())
            .map_err(fail)?;
        check(opened.Status().map_err(fail)?)?;
        let credential = opened.Credential().map_err(fail)?;
        let buffer = to_buffer(challenge).map_err(fail)?;
        front::bring_own_window_front();
        let watch = front::watch_prompt();
        let signed = credential
            .RequestSignAsync(&buffer)
            .and_then(|operation| operation.get());
        drop(watch);
        let signed = signed.map_err(fail)?;
        check(signed.Status().map_err(fail)?)?;
        from_buffer(&signed.Result().map_err(fail)?).map_err(fail)
    }

    pub(super) fn verify_available() -> bool {
        super::verify::available()
    }

    pub(super) fn verify(message: &str, hwnd: Option<isize>) -> Result<bool, HelloError> {
        init_com();
        super::verify::verify(message, hwnd)
    }

    pub(super) fn delete(key: &str) -> Result<(), HelloError> {
        init_com();
        match KeyCredentialManager::DeleteAsync(&HSTRING::from(key)).and_then(|action| action.get())
        {
            Err(error) if error.code() == KEY_MISSING => Ok(()),
            other => other.map_err(fail),
        }
    }
}

#[cfg(not(all(windows, feature = "ui")))]
mod imp {
    use super::HelloError;

    pub(super) fn supported() -> bool {
        false
    }

    pub(super) fn create(_key: &str) -> Result<(), HelloError> {
        Err(HelloError::Unsupported)
    }

    pub(super) fn sign(_key: &str, _challenge: &[u8; 32]) -> Result<Vec<u8>, HelloError> {
        Err(HelloError::Unsupported)
    }

    pub(super) fn delete(_key: &str) -> Result<(), HelloError> {
        Err(HelloError::Unsupported)
    }

    pub(super) fn verify_available() -> bool {
        false
    }

    pub(super) fn verify(_message: &str, _hwnd: Option<isize>) -> Result<bool, HelloError> {
        Err(HelloError::Unsupported)
    }
}

#[cfg(all(windows, feature = "ui"))]
mod front;
#[cfg(all(windows, feature = "ui"))]
mod verify;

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
    fn errors_read_plainly() {
        assert!(HelloError::NotFound.to_string().contains("reset"));
        assert!(HelloError::Cancelled.to_string().contains("cancelled"));
        assert!(
            HelloError::Failed("boom".into())
                .to_string()
                .contains("boom")
        );
    }

    #[cfg(not(all(windows, feature = "ui")))]
    #[test]
    fn without_the_ui_feature_or_off_windows_everything_says_unsupported() {
        assert!(!supported());
        assert_eq!(create("k"), Err(HelloError::Unsupported));
        assert_eq!(sign("k", &[0; 32]), Err(HelloError::Unsupported));
        assert_eq!(delete("k"), Err(HelloError::Unsupported));
        assert!(!verify_available());
        assert_eq!(verify("m", None), Err(HelloError::Unsupported));
    }

    #[cfg(all(windows, feature = "ui"))]
    mod windows_only {
        use windows::Security::Credentials::KeyCredentialStatus as Status;

        use super::super::imp::check;
        use super::*;

        #[test]
        fn every_status_maps_to_the_right_error() {
            assert_eq!(check(Status::Success), Ok(()));
            assert_eq!(check(Status::NotFound), Err(HelloError::NotFound));
            assert_eq!(check(Status::UserCanceled), Err(HelloError::Cancelled));
            assert_eq!(
                check(Status::UserPrefersPassword),
                Err(HelloError::Cancelled)
            );
            assert!(matches!(
                check(Status::SecurityDeviceLocked),
                Err(HelloError::Failed(_))
            ));
            assert!(matches!(
                check(Status::UnknownError),
                Err(HelloError::Failed(_))
            ));
        }

        #[test]
        fn a_key_that_was_never_made_is_not_found_and_shows_no_prompt() {
            // `OpenAsync` on a missing key reports NotFound without UI. Never call `create` or `sign`
            // on a real key in a test: they open the Hello prompt.
            let name = "SweepLoom oskit test key that does not exist";
            if !supported() {
                return;
            }
            assert_eq!(sign(name, &[7; 32]), Err(HelloError::NotFound));
            assert_eq!(delete(name), Ok(()));
        }
    }
}
