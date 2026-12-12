//! Code signatures of program files. Windows checks the embedded Authenticode
//! signature with `WinVerifyTrust`, offline (no revocation or URL fetches).
//! Other platforms say honestly that they do not check here.

use std::path::Path;

/// What the signature of a program file says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Signature {
    /// A valid embedded signature that chains to a trusted root; the signer's
    /// display name, such as "Microsoft Corporation".
    Valid(String),
    /// No embedded signature, or one that does not verify (tampered,
    /// untrusted root, expired without a timestamp).
    Invalid,
    /// This platform does not check signatures here.
    Unsupported,
}

impl Signature {
    /// A valid signature.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        matches!(self, Self::Valid(_))
    }
}

/// Check the embedded signature of `path`. Reads and hashes the whole file:
/// call it off the UI thread. Catalog-signed OS files report `Invalid` here;
/// callers trust those by their protected folder instead.
#[must_use]
pub fn signature(path: &Path) -> Signature {
    #[cfg(windows)]
    {
        win::verify(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Signature::Unsupported
    }
}

#[cfg(windows)]
mod win {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Security::Cryptography::{
        CERT_NAME_SIMPLE_DISPLAY_TYPE, CertGetNameStringW,
    };
    use windows_sys::Win32::Security::WinTrust::{
        WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
        WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE,
        WTD_STATEACTION_VERIFY, WTD_UI_NONE, WTHelperGetProvSignerFromChain,
        WTHelperProvDataFromStateData, WinVerifyTrust,
    };

    use super::Signature;

    pub(super) fn verify(path: &Path) -> Signature {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut file = WINTRUST_FILE_INFO {
            cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
            pcwszFilePath: wide.as_ptr(),
            hFile: null_mut(),
            pgKnownSubject: null_mut(),
        };
        let mut data = WINTRUST_DATA {
            cbStruct: size_of::<WINTRUST_DATA>() as u32,
            pPolicyCallbackData: null_mut(),
            pSIPClientData: null_mut(),
            dwUIChoice: WTD_UI_NONE,
            fdwRevocationChecks: WTD_REVOKE_NONE,
            dwUnionChoice: WTD_CHOICE_FILE,
            Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
            dwStateAction: WTD_STATEACTION_VERIFY,
            hWVTStateData: null_mut(),
            pwszURLReference: null_mut(),
            dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
            dwUIContext: 0,
            pSignatureSettings: null_mut(),
        };
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        // SAFETY: `data` and `file` are fully initialised, `wide` is a
        // NUL-terminated path that outlives both calls, and no window is passed
        // (WTD_UI_NONE). The state handle the first call opens is closed below.
        let status = unsafe {
            WinVerifyTrust(
                null_mut(),
                &mut action,
                (&raw mut data).cast::<core::ffi::c_void>(),
            )
        };
        let result = if status == 0 {
            Signature::Valid(signer(&data).unwrap_or_default())
        } else {
            Signature::Invalid
        };
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        // SAFETY: the same `data`, now asking WinVerifyTrust to free its state.
        unsafe {
            WinVerifyTrust(
                null_mut(),
                &mut action,
                (&raw mut data).cast::<core::ffi::c_void>(),
            )
        };
        result
    }

    /// The display name of the first signer's leaf certificate.
    fn signer(data: &WINTRUST_DATA) -> Option<String> {
        // SAFETY: `hWVTStateData` is the open state of a successful verify;
        // every pointer below is checked for null before it is read, and the
        // provider data stays valid until the state is closed.
        unsafe {
            let prov = WTHelperProvDataFromStateData(data.hWVTStateData);
            if prov.is_null() {
                return None;
            }
            let sgnr = WTHelperGetProvSignerFromChain(prov, 0, 0, 0);
            if sgnr.is_null() || (*sgnr).csCertChain == 0 || (*sgnr).pasCertChain.is_null() {
                return None;
            }
            let cert = (*(*sgnr).pasCertChain).pCert;
            if cert.is_null() {
                return None;
            }
            let mut buf = [0u16; 256];
            let len = CertGetNameStringW(
                cert,
                CERT_NAME_SIMPLE_DISPLAY_TYPE,
                0,
                null(),
                buf.as_mut_ptr(),
                buf.len() as u32,
            ) as usize;
            // The count includes the terminating NUL.
            let text = String::from_utf16_lossy(&buf[..len.saturating_sub(1).min(buf.len())]);
            Some(text)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unsigned_file_is_not_valid_and_a_missing_file_does_not_panic() {
        let dir = std::env::temp_dir().join(format!("sl-sign-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let fake = dir.join("claude.exe");
        std::fs::write(&fake, b"MZ not really a program").expect("write fixture");
        let got = signature(&fake);
        assert!(!got.is_valid(), "{got:?}");
        assert!(!signature(&dir.join("missing.exe")).is_valid());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn a_signed_windows_program_names_its_publisher() {
        let Some(root) = std::env::var_os("SystemRoot") else {
            return;
        };
        // Notepad is catalog-signed on most builds; WinVerifyTrust on the file
        // alone then says Invalid. Either answer must come back without a panic.
        let notepad = Path::new(&root).join("System32").join("notepad.exe");
        match signature(&notepad) {
            Signature::Valid(name) => assert!(!name.is_empty()),
            Signature::Invalid => {}
            Signature::Unsupported => panic!("Windows checks signatures"),
        }
    }
}
