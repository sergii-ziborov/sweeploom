//! DPAPI: seal bytes so only the current Windows user on this PC can open them.
//!
//! Elsewhere both functions return `ErrorKind::Unsupported`.

use std::io;

use zeroize::Zeroizing;

/// Seal `data` for the current user (`CryptProtectData`, no prompt).
pub fn protect(data: &[u8]) -> io::Result<Vec<u8>> {
    imp::protect(data)
}

/// Open bytes sealed by [`protect`] (`CryptUnprotectData`, no prompt).
pub fn unprotect(data: &[u8]) -> io::Result<Zeroizing<Vec<u8>>> {
    imp::unprotect(data)
}

#[cfg(all(windows, feature = "dpapi"))]
mod imp {
    use std::io;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };
    use zeroize::Zeroizing;

    fn blob(data: &[u8]) -> io::Result<CRYPT_INTEGER_BLOB> {
        let len = u32::try_from(data.len())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "data is too long"))?;
        Ok(CRYPT_INTEGER_BLOB {
            cbData: len,
            pbData: data.as_ptr().cast_mut(),
        })
    }

    /// Copy the system-allocated output into a vector, wipe the system copy, free it.
    fn take(out: &CRYPT_INTEGER_BLOB) -> Zeroizing<Vec<u8>> {
        if out.pbData.is_null() {
            return Zeroizing::new(Vec::new());
        }
        // SAFETY: on success the API fills `pbData` with `cbData` readable bytes that it
        // allocated with `LocalAlloc`; we read them once, overwrite them, and free the block.
        unsafe {
            let slice = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
            let copy = Zeroizing::new(slice.to_vec());
            slice.fill(0);
            LocalFree(out.pbData.cast());
            copy
        }
    }

    pub(super) fn protect(data: &[u8]) -> io::Result<Vec<u8>> {
        let input = blob(data)?;
        let mut out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: null_mut(),
        };
        // SAFETY: `input` points into `data`, which outlives the call; `out` is a valid
        // blob the API fills; no prompt struct or entropy is passed.
        let ok = unsafe {
            CryptProtectData(
                &raw const input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &raw mut out,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(take(&out).to_vec())
    }

    pub(super) fn unprotect(data: &[u8]) -> io::Result<Zeroizing<Vec<u8>>> {
        let input = blob(data)?;
        let mut out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: null_mut(),
        };
        // SAFETY: as in `protect`; the description out-pointer is null, so nothing else is allocated.
        let ok = unsafe {
            CryptUnprotectData(
                &raw const input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &raw mut out,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(take(&out))
    }
}

#[cfg(not(all(windows, feature = "dpapi")))]
mod imp {
    use std::io;

    use zeroize::Zeroizing;

    fn unsupported() -> io::Error {
        io::Error::new(
            io::ErrorKind::Unsupported,
            "DPAPI is available on Windows only",
        )
    }

    pub(super) fn protect(_data: &[u8]) -> io::Result<Vec<u8>> {
        Err(unsupported())
    }

    pub(super) fn unprotect(_data: &[u8]) -> io::Result<Zeroizing<Vec<u8>>> {
        Err(unsupported())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(all(windows, feature = "dpapi"))]
    #[test]
    fn a_sealed_key_opens_again_and_differs_from_the_plain_bytes() {
        let secret = b"0123456789abcdef0123456789abcdef";
        let sealed = protect(secret).unwrap();
        assert_ne!(sealed.as_slice(), secret.as_slice());
        assert!(sealed.len() > secret.len());
        assert_eq!(unprotect(&sealed).unwrap().as_slice(), secret.as_slice());
        let empty = protect(b"").unwrap();
        assert!(unprotect(&empty).unwrap().is_empty());
    }

    #[cfg(all(windows, feature = "dpapi"))]
    #[test]
    fn bytes_that_were_not_sealed_here_are_refused() {
        assert!(unprotect(b"not a dpapi blob").is_err());
        let mut sealed = protect(b"secret").unwrap();
        let last = sealed.len() - 1;
        sealed[last] ^= 0xff;
        assert!(unprotect(&sealed).is_err());
    }

    #[cfg(not(all(windows, feature = "dpapi")))]
    #[test]
    fn other_platforms_say_unsupported() {
        assert_eq!(
            protect(b"x").unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
        assert_eq!(
            unprotect(b"x").unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
    }
}
