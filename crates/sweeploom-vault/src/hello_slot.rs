//! The Windows Hello unlock slot in the vault header. Pure: the OS call lives in
//! `sweeploom-oskit`. Owner: A1.
//!
//! The wrapping key is `SHA-256("sweeploom-hello-v1" || challenge || signature)`.
//! **Stub.** The signatures are final.

use std::path::Path;

use crate::store::Dek;
use crate::{Error, Result};

/// What the GUI needs to ask Hello to sign.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelloView {
    /// Name of the Hello key: `SweepLoom Vault {vault_id} {device}`.
    pub key_name: String,
    /// The 32-byte challenge stored with the slot.
    pub challenge: [u8; 32],
}

/// The slot of `device`, if the vault has one.
pub fn hello_slot(_folder: &Path, _device: &str) -> Result<Option<HelloView>> {
    Ok(None)
}

/// Store a slot after Hello signed `challenge` twice with the same result.
pub fn bind_hello(
    _folder: &Path,
    _dek: &Dek,
    _device: &str,
    _key_name: &str,
    _challenge: &[u8; 32],
    _signature: &[u8],
) -> Result<()> {
    Err(Error::Bad("not built yet".to_owned()))
}

/// Open the vault with a signature from Hello.
pub fn unlock_hello(_folder: &Path, _device: &str, _signature: &[u8]) -> Result<Dek> {
    Err(Error::Bad("not built yet".to_owned()))
}

/// Remove the slot of `device`.
pub fn unbind_hello(_folder: &Path, _dek: &Dek, _device: &str) -> Result<()> {
    Err(Error::Bad("not built yet".to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_slot_until_a1_lands() {
        assert_eq!(hello_slot(Path::new("x"), "d").unwrap(), None);
        assert!(unlock_hello(Path::new("x"), "d", &[]).is_err());
    }
}
