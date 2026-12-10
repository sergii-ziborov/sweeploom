//! One-time codes (RFC 6238). Owner: A1.
//!
//! **Stub.** The types and signatures are final.

use std::path::Path;

use zeroize::Zeroizing;

use crate::store::Dek;
use crate::{Error, Result};

/// Hash used for the code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TotpAlgo {
    /// HMAC-SHA1 (the usual one).
    Sha1,
    /// HMAC-SHA256.
    Sha256,
    /// HMAC-SHA512.
    Sha512,
}

/// A parsed one-time code seed.
pub struct TotpSpec {
    /// The shared secret bytes.
    pub secret: Zeroizing<Vec<u8>>,
    /// Digits: 6 to 8.
    pub digits: u8,
    /// Period in seconds: 15 to 120.
    pub period: u32,
    /// Hash.
    pub algo: TotpAlgo,
}

/// Parse an `otpauth://totp/...` URI or a bare Base32 secret.
pub fn parse_totp(_text: &str) -> Result<TotpSpec> {
    Err(Error::Bad("not built yet".to_owned()))
}

/// The code for `spec` at `unix_s`.
#[must_use]
pub fn totp_code(_spec: &TotpSpec, _unix_s: u64) -> String {
    String::new()
}

/// The code of the item `name` now, and the seconds left in its period.
pub fn totp_now(_folder: &Path, _dek: &Dek, _name: &str, _unix_s: u64) -> Result<(String, u32)> {
    Err(Error::Bad("not built yet".to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stub_refuses_and_returns_no_code() {
        assert!(parse_totp("JBSWY3DPEHPK3PXP").is_err());
        let spec = TotpSpec {
            secret: Zeroizing::new(vec![1, 2, 3]),
            digits: 6,
            period: 30,
            algo: TotpAlgo::Sha1,
        };
        assert!(totp_code(&spec, 59).is_empty());
    }
}
