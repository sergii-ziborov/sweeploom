//! Windows: Authenticode through `WinVerifyTrust`, with no revocation check, cached URLs only and
//! no UI, so it never touches the network and never shows a window.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows_sys::Win32::Foundation as f;
use windows_sys::Win32::Security::WinTrust as t;

use super::Signature;

/// What a `WinVerifyTrust` result means.
pub(crate) const fn signature_of(code: i32) -> Signature {
    match code {
        0 => Signature::Valid,
        f::TRUST_E_NOSIGNATURE | f::TRUST_E_SUBJECT_FORM_UNKNOWN | f::TRUST_E_PROVIDER_UNKNOWN => {
            Signature::Unsigned
        }
        // Tampered or distrusted on purpose. An expired certificate or a root this PC does not
        // trust is common on honest software and says nothing about tampering: Unknown.
        f::TRUST_E_BAD_DIGEST | f::TRUST_E_EXPLICIT_DISTRUST | f::TRUST_E_SUBJECT_NOT_TRUSTED => {
            Signature::Invalid
        }
        _ => Signature::Unknown,
    }
}

/// Check one file.
pub(crate) fn check(path: &Path) -> Signature {
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut file = t::WINTRUST_FILE_INFO {
        cbStruct: size_of::<t::WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: wide.as_ptr(),
        ..Default::default()
    };
    let mut data = t::WINTRUST_DATA {
        cbStruct: size_of::<t::WINTRUST_DATA>() as u32,
        dwUIChoice: t::WTD_UI_NONE,
        fdwRevocationChecks: t::WTD_REVOKE_NONE,
        dwUnionChoice: t::WTD_CHOICE_FILE,
        dwStateAction: t::WTD_STATEACTION_VERIFY,
        dwProvFlags: t::WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..Default::default()
    };
    data.Anonymous.pFile = &raw mut file;
    let mut action = t::WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let window = f::INVALID_HANDLE_VALUE.cast();
    // SAFETY: `data` and `file` are fully set up and outlive the call; `wide` is NUL-terminated.
    // The window value INVALID_HANDLE_VALUE means "no interactive user", so no UI.
    let code = unsafe { t::WinVerifyTrust(window, &raw mut action, (&raw mut data).cast()) };
    data.dwStateAction = t::WTD_STATEACTION_CLOSE;
    // SAFETY: the same structures, to free the state the verify call left.
    unsafe { t::WinVerifyTrust(window, &raw mut action, (&raw mut data).cast()) };
    signature_of(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_map_and_plain_files_are_unsigned() {
        assert_eq!(signature_of(0), Signature::Valid);
        assert_eq!(signature_of(f::TRUST_E_NOSIGNATURE), Signature::Unsigned);
        assert_eq!(signature_of(f::TRUST_E_BAD_DIGEST), Signature::Invalid);
        assert_eq!(signature_of(f::CERT_E_CHAINING), Signature::Unknown);
        assert_eq!(signature_of(f::CERT_E_EXPIRED), Signature::Unknown);
        let dir = std::env::temp_dir().join(format!("sl-sign-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let plain = dir.join("plain.exe");
        std::fs::write(&plain, b"MZ not really a program").expect("write");
        assert_ne!(check(&plain), Signature::Valid);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(check(Path::new(r"Z:\no\such\file.exe")), Signature::Unknown);
    }
}
