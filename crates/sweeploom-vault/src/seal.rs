//! How the session key is sealed on disk. The vault crate has no FFI: Windows passes
//! DPAPI in through this trait (an adapter over `sweeploom_oskit::dpapi` in the GUI and CLI).

use zeroize::Zeroizing;

use crate::Result;

/// Seals the data key before it is written to the session file.
pub trait SessionSeal: Send + Sync {
    /// Seal `dek`.
    fn seal(&self, dek: &[u8]) -> Result<Vec<u8>>;
    /// Open bytes produced by `seal`.
    fn open(&self, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>>;
    /// `"dpapi"` or `"plain"`, written to the session file.
    fn kind(&self) -> &'static str;
}

/// No sealing: the key is stored as given (mode `0600` on Unix). The default off Windows.
pub struct PlainSeal;

impl SessionSeal for PlainSeal {
    fn seal(&self, dek: &[u8]) -> Result<Vec<u8>> {
        Ok(dek.to_vec())
    }

    fn open(&self, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        Ok(Zeroizing::new(sealed.to_vec()))
    }

    fn kind(&self) -> &'static str {
        "plain"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plain_seal_round_trips_and_names_itself() {
        let seal = PlainSeal;
        let sealed = seal.seal(&[1, 2, 3]).unwrap();
        assert_eq!(seal.open(&sealed).unwrap().as_slice(), &[1, 2, 3]);
        assert_eq!(seal.kind(), "plain");
        let boxed: Box<dyn SessionSeal> = Box::new(PlainSeal);
        assert_eq!(boxed.kind(), "plain");
    }
}
