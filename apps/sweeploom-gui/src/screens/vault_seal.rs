//! How this build seals the session key: DPAPI on Windows (an adapter over `oskit::dpapi`, so the
//! vault crate needs no FFI), plain with mode 0600 elsewhere.

use sweeploom_vault::SessionSeal;

/// DPAPI for the current Windows user.
#[cfg(windows)]
pub(crate) struct DpapiSeal;

#[cfg(windows)]
impl SessionSeal for DpapiSeal {
    fn seal(&self, dek: &[u8]) -> sweeploom_vault::Result<Vec<u8>> {
        sweeploom_oskit::dpapi::protect(dek).map_err(sweeploom_vault::Error::Io)
    }

    fn open(&self, sealed: &[u8]) -> sweeploom_vault::Result<zeroize::Zeroizing<Vec<u8>>> {
        sweeploom_oskit::dpapi::unprotect(sealed).map_err(sweeploom_vault::Error::Io)
    }

    fn kind(&self) -> &'static str {
        "dpapi"
    }
}

/// The seal of this build.
#[must_use]
pub(crate) fn seal() -> Box<dyn SessionSeal> {
    #[cfg(windows)]
    {
        Box::new(DpapiSeal)
    }
    #[cfg(not(windows))]
    {
        Box::new(sweeploom_vault::PlainSeal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_seal_of_this_build_names_itself() {
        let kind = seal().kind();
        assert_eq!(kind, if cfg!(windows) { "dpapi" } else { "plain" });
    }

    #[cfg(windows)]
    #[test]
    fn a_sealed_key_opens_again_and_is_not_the_plain_key() {
        let key = [7_u8; 32];
        let sealed = DpapiSeal.seal(&key).unwrap();
        assert_ne!(sealed, key);
        assert_eq!(DpapiSeal.open(&sealed).unwrap().as_slice(), &key);
    }
}
