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

/// What `UserConsentVerifier` can do on this PC right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verifier {
    /// A Hello PIN, face or finger can confirm.
    Ready,
    /// No Hello here: no device, not set up for this user, or off by policy. A click must do.
    Absent,
    /// Hello is there but cannot answer now (busy, an unknown state, or the check failed). An
    /// approval is refused until it answers.
    Unusable,
}

/// The verifier's state, the same check [`verify`] makes first. Blocks; shows no prompt.
/// `Absent` off Windows and without the `ui` feature.
#[must_use]
pub fn verifier() -> Verifier {
    imp::verifier()
}

/// `UserConsentVerifier` can prompt on this PC. Blocks, so call it from a worker thread.
#[must_use]
pub fn verify_available() -> bool {
    verifier() == Verifier::Ready
}

/// Ask the person to confirm `message` with Windows Hello, owned by `hwnd` (or by this process's
/// main window). `Ok(true)` when verified; `Unsupported` only when [`verifier`] is `Absent`; a
/// busy or failing Hello is `Failed`, to retry.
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

    type Job = Box<dyn FnOnce() + Send>;

    /// KeyCredentialManager is kept on one thread for the lifetime of the process. Besides
    /// serializing prompts, this avoids WinRT failures when independent worker threads call
    /// different Hello operations in sequence.
    fn run<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> Result<T, HelloError> {
        static WORKER: std::sync::OnceLock<Result<crossbeam_channel::Sender<Job>, String>> =
            std::sync::OnceLock::new();
        let sender = WORKER.get_or_init(|| {
            let (tx, rx) = crossbeam_channel::unbounded::<Job>();
            std::thread::Builder::new()
                .name("sweeploom-windows-hello".into())
                .spawn(move || {
                    while let Ok(job) = rx.recv() {
                        job();
                    }
                })
                .map(|_| tx)
                .map_err(|error| error.to_string())
        });
        let sender = sender
            .as_ref()
            .map_err(|error| HelloError::Failed(format!("Windows Hello worker: {error}")))?;
        let (reply_tx, reply_rx) = crossbeam_channel::bounded(1);
        sender
            .send(Box::new(move || {
                let answer = job();
                let _ = reply_tx.send(answer);
            }))
            .map_err(|_| HelloError::Failed("Windows Hello worker stopped".into()))?;
        reply_rx
            .recv()
            .map_err(|_| HelloError::Failed("Windows Hello worker stopped".into()))
    }

    pub(super) fn supported() -> bool {
        run(supported_local).unwrap_or(false)
    }

    fn supported_local() -> bool {
        init_com();
        KeyCredentialManager::IsSupportedAsync()
            .and_then(|operation| operation.get())
            .unwrap_or(false)
    }

    pub(super) fn create(key: &str) -> Result<(), HelloError> {
        let key = key.to_owned();
        run(move || create_local(&key)).and_then(|result| result)
    }

    fn create_local(key: &str) -> Result<(), HelloError> {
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
        let key = key.to_owned();
        let challenge = *challenge;
        run(move || sign_local(&key, &challenge)).and_then(|result| result)
    }

    fn sign_local(key: &str, challenge: &[u8; 32]) -> Result<Vec<u8>, HelloError> {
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

    pub(super) fn verifier() -> super::Verifier {
        run(super::verify::state).unwrap_or(super::Verifier::Unusable)
    }

    pub(super) fn verify(message: &str, hwnd: Option<isize>) -> Result<bool, HelloError> {
        let message = message.to_owned();
        run(move || super::verify::verify(&message, hwnd)).and_then(|result| result)
    }

    pub(super) fn delete(key: &str) -> Result<(), HelloError> {
        let key = key.to_owned();
        run(move || delete_local(&key)).and_then(|result| result)
    }

    fn delete_local(key: &str) -> Result<(), HelloError> {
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

    pub(super) fn verifier() -> super::Verifier {
        super::Verifier::Absent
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
mod tests;
