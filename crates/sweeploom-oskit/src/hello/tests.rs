//! Tests of the Hello wrapper. None opens a prompt.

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
    assert_eq!(verifier(), Verifier::Absent);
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
