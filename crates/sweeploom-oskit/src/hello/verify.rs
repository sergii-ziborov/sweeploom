//! `UserConsentVerifier` through `IUserConsentVerifierInterop`: a Windows Hello check with a
//! message, owned by a window. Windows with feature `ui` only. Blocks: call it from a worker.
//!
//! Only three availability answers mean "no Hello on this PC" ([`Verifier::Absent`]): no device,
//! not set up for this user, off by policy. Every other answer, a failed check, a failed factory
//! and any device error after the prompt is a refusal of this attempt, never a fall back to a
//! plain click.

use windows::Security::Credentials::UI::{
    UserConsentVerificationResult as Outcome, UserConsentVerifier,
    UserConsentVerifierAvailability as Availability,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::IUserConsentVerifierInterop;
use windows::core::HSTRING;

use super::front;
use super::{HelloError, Verifier};

/// The text of a refusal that a retry may fix.
pub(super) const RETRY: &str = "Windows Hello could not confirm right now; try again";

/// What the availability check says, `None` when the check itself failed.
pub(super) fn classify(answer: Option<Availability>) -> Verifier {
    match answer {
        Some(found) if found == Availability::Available => Verifier::Ready,
        Some(found)
            if found == Availability::DeviceNotPresent
                || found == Availability::NotConfiguredForUser
                || found == Availability::DisabledByPolicy =>
        {
            Verifier::Absent
        }
        _ => Verifier::Unusable,
    }
}

/// The verifier's state on this PC now. Shows no prompt.
pub(super) fn state() -> Verifier {
    super::imp::init_com();
    classify(
        UserConsentVerifier::CheckAvailabilityAsync()
            .and_then(|operation| operation.get())
            .ok(),
    )
}

/// Show the prompt with `message`, owned by `hwnd` or by this process's main window.
pub(super) fn verify(message: &str, hwnd: Option<isize>) -> Result<bool, HelloError> {
    match state() {
        Verifier::Ready => {}
        Verifier::Absent => return Err(HelloError::Unsupported),
        Verifier::Unusable => return Err(HelloError::Failed(RETRY.into())),
    }
    let owner = hwnd
        .or_else(|| front::own_window().map(|found| found as isize))
        .ok_or_else(|| HelloError::Failed("no SweepLoom window to own the prompt".into()))?;
    let interop = windows::core::factory::<UserConsentVerifier, IUserConsentVerifierInterop>()
        .map_err(|_| HelloError::Failed(RETRY.into()))?;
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

/// Verified is `true`; a cancel is `Cancelled`; too many tries is `false`; anything else (a busy
/// or missing device after the prompt opened) is a refusal to retry, never "no Hello".
pub(super) fn map(outcome: Outcome) -> Result<bool, HelloError> {
    if outcome == Outcome::Verified {
        Ok(true)
    } else if outcome == Outcome::Canceled {
        Err(HelloError::Cancelled)
    } else if outcome == Outcome::RetriesExhausted {
        Ok(false)
    } else {
        Err(HelloError::Failed(RETRY.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_outcome_maps_to_an_answer_and_none_means_no_hello() {
        assert_eq!(map(Outcome::Verified), Ok(true));
        assert_eq!(map(Outcome::Canceled), Err(HelloError::Cancelled));
        assert_eq!(map(Outcome::RetriesExhausted), Ok(false));
        for after_prompt in [
            Outcome::DeviceBusy,
            Outcome::DeviceNotPresent,
            Outcome::NotConfiguredForUser,
            Outcome::DisabledByPolicy,
        ] {
            assert_eq!(
                map(after_prompt),
                Err(HelloError::Failed(RETRY.into())),
                "{after_prompt:?}"
            );
        }
    }

    #[test]
    fn only_three_availability_answers_mean_no_hello() {
        assert_eq!(classify(Some(Availability::Available)), Verifier::Ready);
        for absent in [
            Availability::DeviceNotPresent,
            Availability::NotConfiguredForUser,
            Availability::DisabledByPolicy,
        ] {
            assert_eq!(classify(Some(absent)), Verifier::Absent, "{absent:?}");
        }
        assert_eq!(classify(Some(Availability::DeviceBusy)), Verifier::Unusable);
        assert_eq!(classify(Some(Availability(99))), Verifier::Unusable);
        assert_eq!(classify(None), Verifier::Unusable, "a failed check");
    }

    #[test]
    fn the_availability_check_shows_no_prompt() {
        eprintln!("hello::verifier() = {:?}", state());
    }
}
