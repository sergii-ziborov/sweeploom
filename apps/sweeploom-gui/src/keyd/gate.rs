//! Whether a release build may serve the control pipe, and the banner when it may not.
//!
//! Two refusals, because only one of them is something the person can change: an app started on
//! another data folder (environment variables) is started again without them; a Roaming `AppData`
//! that Windows itself redirects away from the profile (folder redirection by policy, common on
//! managed PCs, or a registry change) stays so, and approvals stay off on that PC.
#![cfg_attr(not(windows), allow(dead_code))]

use std::path::Path;

/// The banner when the data folder was moved by the environment the app was started with.
pub(crate) const ISOLATED: &str = "SweepLoom runs on another data folder (moved by \
     SWEEPLOOM_APP_DATA, APPDATA or USERPROFILE), so it takes no MCP approvals. Start it \
     without those changes to approve requests.";

/// The banner when Windows' Roaming `AppData` is not the profile's own `AppData\Roaming`.
pub(crate) const REDIRECTED: &str = "Roaming AppData on this PC is redirected (for example by \
     your organisation's policy), so SweepLoom cannot confirm it is answering for your own vault. \
     AI approvals are off on this PC; use the vault in the app directly.";

/// `None`: the pipe may be served, in a debug build (tests, tours) or when the data folder is the
/// default one Windows gives this user plus the app's folder. Otherwise the banner to show.
///
/// `known` is the Roaming `AppData` known folder and `profile` the profile folder, both read from
/// the shell and not from the environment. The shell follows `HKCU` User Shell Folders (which
/// folder redirection by policy also sets, and which any process of this user can write), so
/// `known` must be the profile's own `AppData\Roaming`: a redirected one gets [`REDIRECTED`],
/// whatever the data folder is, since starting the app again cannot change it. A data folder
/// that is not `known` plus the app folder was moved by `SWEEPLOOM_APP_DATA`, `APPDATA` or
/// `USERPROFILE` and gets [`ISOLATED`]. Either folder unknown: [`ISOLATED`], nothing is served.
///
/// This gate is defense in depth. The control that matters is the per-request vault binding: an
/// app on another vault cannot approve a request bound to yours.
pub(crate) fn refusal(
    root: &Path,
    known: Option<&Path>,
    profile: Option<&Path>,
    debug: bool,
) -> Option<&'static str> {
    if debug {
        return None;
    }
    let (Some(known), Some(profile)) = (known, profile) else {
        return Some(ISOLATED);
    };
    if !same_folder(known, &profile.join("AppData").join("Roaming")) {
        return Some(REDIRECTED);
    }
    if !same_folder(root, &known.join(sweeploom_platform::APP_DIR)) {
        return Some(ISOLATED);
    }
    None
}

/// The same folder by name: canonical when the folder exists, separators and trailing ones
/// ignored, case ignored (Windows).
fn same_folder(a: &Path, b: &Path) -> bool {
    fn parts(path: &Path) -> Vec<String> {
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        path.to_string_lossy()
            .trim_start_matches(r"\\?\")
            .to_lowercase()
            .split(['\\', '/'])
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect()
    }
    parts(a) == parts(b)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn a_release_build_serves_only_the_default_known_folder_plus_the_app_folder() {
        let profile = Path::new("C:\\Users\\Ann");
        let known = Path::new("C:\\Users\\Ann\\AppData\\Roaming");
        let own = known.join("sweeploom");
        assert_eq!(refusal(&own, Some(known), Some(profile), false), None);
        assert_eq!(
            refusal(
                Path::new("c:\\users\\ann\\appdata\\roaming\\SweepLoom\\"),
                Some(Path::new("c:/USERS/ann/AppData/Roaming/")),
                Some(Path::new("C:\\Users\\Ann\\")),
                false
            ),
            None,
            "case, slashes and a trailing separator do not matter"
        );
        // APPDATA / USERPROFILE / SWEEPLOOM_APP_DATA moved the folder: the shell says otherwise.
        for moved in [
            "C:\\Temp\\evil\\sweeploom",
            "C:\\Users\\Ann\\AppData\\Roaming",
            "C:\\Users\\Ann\\AppData\\Roaming\\sweeploom\\inner",
            "C:\\Users\\Ann\\AppData\\Roaming\\sweeploom-x",
        ] {
            let moved = Path::new(moved);
            let got = refusal(moved, Some(known), Some(profile), false);
            assert_eq!(got, Some(ISOLATED), "{moved:?}");
        }
        assert_eq!(refusal(&own, None, Some(profile), false), Some(ISOLATED));
        assert_eq!(refusal(&own, Some(known), None, false), Some(ISOLATED));
        assert_eq!(refusal(&own, None, None, false), Some(ISOLATED));
        assert_eq!(refusal(Path::new("C:\\x"), Some(known), None, true), None);
        assert_eq!(refusal(Path::new("C:\\x"), None, None, true), None, "debug");
        for name in ["SWEEPLOOM_APP_DATA", "APPDATA", "USERPROFILE", "Start it"] {
            assert!(ISOLATED.contains(name), "{name}");
        }
    }

    #[test]
    fn a_redirected_roaming_folder_gets_its_own_banner_whatever_the_data_folder() {
        // Folder redirection (policy or `HKCU\...\User Shell Folders`) moved Roaming AppData: the
        // shell answers with the new place, so only the profile comparison catches it. Starting
        // the app again changes nothing, so the banner must not advise it.
        let profile = Path::new("C:\\Users\\Ann");
        for redirected in [
            "\\\\server\\share\\Ann\\AppData\\Roaming",
            "D:\\Redirect\\Roaming",
            "C:\\Users\\Ann\\AppData\\Local",
            "C:\\Users\\Bob\\AppData\\Roaming",
        ] {
            let known = Path::new(redirected);
            for root in [known.join("sweeploom"), Path::new("C:\\Temp\\x").into()] {
                let got = refusal(&root, Some(known), Some(profile), false);
                assert_eq!(got, Some(REDIRECTED), "{redirected} {root:?}");
            }
        }
        assert!(REDIRECTED.contains("redirected") && REDIRECTED.contains("in the app directly"));
        assert!(!REDIRECTED.contains("Start it"));
        assert_ne!(ISOLATED, REDIRECTED);
    }
}
