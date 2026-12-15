//! `UserConsentVerifier` through `IUserConsentVerifierInterop`: a Windows Hello check with a
//! message, owned by a window. Windows with feature `ui` only. Blocks: call it from a worker.

use windows::Security::Credentials::UI::{
    UserConsentVerificationResult as Outcome, UserConsentVerifier,
    UserConsentVerifierAvailability as Availability,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::IUserConsentVerifierInterop;
use windows::core::HSTRING;

use super::HelloError;
use super::front;

/// The verifier can show a prompt on this PC (a Hello PIN, face or finger is set up).
pub(super) fn available() -> bool {
    super::imp::init_com();
    UserConsentVerifier::CheckAvailabilityAsync()
        .and_then(|operation| operation.get())
        .is_ok_and(|answer| answer == Availability::Available)
}

/// Show the prompt with `message`, owned by `hwnd` or by this process's main window.
pub(super) fn verify(message: &str, hwnd: Option<isize>) -> Result<bool, HelloError> {
    if !available() {
        return Err(HelloError::Unsupported);
    }
    let owner = hwnd
        .or_else(|| front::own_window().map(|found| found as isize))
        .ok_or_else(|| HelloError::Failed("no SweepLoom window to own the prompt".into()))?;
    let interop = windows::core::factory::<UserConsentVerifier, IUserConsentVerifierInterop>()
        .map_err(|_| HelloError::Unsupported)?;
    front::bring_own_window_front();
    let owner = HWND(owner as *mut core::ffi::c_void);
    // The window-less `RequestVerificationAsync` only names the operation type for the interop
    // call; it is never called.
    let operation = request(
        &interop,
        owner,
        &HSTRING::from(message),
        UserConsentVerifier::RequestVerificationAsync,
    )
    .map_err(|error| HelloError::Failed(error.message()))?;
    let outcome = operation
        .get()
        .map_err(|error| HelloError::Failed(error.message()))?;
    map(outcome)
}

/// `RequestVerificationForWindowAsync`, returning the same operation type as `_like`.
fn request<T: windows::core::Interface>(
    interop: &IUserConsentVerifierInterop,
    owner: HWND,
    message: &HSTRING,
    _like: fn(&HSTRING) -> windows::core::Result<T>,
) -> windows::core::Result<T> {
    // SAFETY: `owner` is a top-level window handle; the call only reads it, and a stale handle
    // makes it fail instead of crashing. `message` outlives the call.
    unsafe { interop.RequestVerificationForWindowAsync::<T>(owner, message) }
}

/// Verified is `true`; a cancel or a missing device is an error; anything else is `false`.
pub(super) fn map(outcome: Outcome) -> Result<bool, HelloError> {
    if outcome == Outcome::Verified {
        Ok(true)
    } else if outcome == Outcome::Canceled {
        Err(HelloError::Cancelled)
    } else if outcome == Outcome::DeviceNotPresent
        || outcome == Outcome::NotConfiguredForUser
        || outcome == Outcome::DisabledByPolicy
    {
        Err(HelloError::Unsupported)
    } else {
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_outcome_maps_to_an_answer() {
        assert_eq!(map(Outcome::Verified), Ok(true));
        assert_eq!(map(Outcome::Canceled), Err(HelloError::Cancelled));
        assert_eq!(map(Outcome::DeviceNotPresent), Err(HelloError::Unsupported));
        assert_eq!(
            map(Outcome::NotConfiguredForUser),
            Err(HelloError::Unsupported)
        );
        assert_eq!(map(Outcome::DisabledByPolicy), Err(HelloError::Unsupported));
        assert_eq!(map(Outcome::RetriesExhausted), Ok(false));
        assert_eq!(map(Outcome::DeviceBusy), Ok(false));
    }

    #[test]
    fn the_availability_check_shows_no_prompt() {
        eprintln!("hello::verify_available() = {}", available());
    }
}
