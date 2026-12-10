//! The Windows Hello unlock slot in the vault header. Pure: the OS call lives in
//! `sweeploom-oskit`. Owner: A1.
//!
//! The wrapping key is `SHA-256("sweeploom-hello-v1" || challenge || signature)`.

use std::path::Path;

use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::crypto;
use crate::files;
use crate::store::body::{self, HelloSlot};
use crate::store::{Dek, write};
use crate::{Error, Result};

/// What the GUI needs to ask Hello to sign.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelloView {
    /// Name of the Hello key: `SweepLoom Vault {vault_id} {device}`.
    pub key_name: String,
    /// The 32-byte challenge stored with the slot.
    pub challenge: [u8; 32],
}

fn wrapping_key(challenge: &[u8; 32], signature: &[u8]) -> Zeroizing<[u8; 32]> {
    let mut hash = Sha256::new();
    hash.update(b"sweeploom-hello-v1");
    hash.update(challenge);
    hash.update(signature);
    Zeroizing::new(hash.finalize().into())
}

fn check_device(device: &str) -> Result<()> {
    let ok = !device.is_empty()
        && device.len() <= 64
        && device.chars().all(|ch| ch.is_ascii_alphanumeric());
    if ok {
        Ok(())
    } else {
        Err(Error::Bad(
            "device id must be 1-64 letters or digits".to_owned(),
        ))
    }
}

/// The slot of `device`, if the vault has one.
pub fn hello_slot(folder: &Path, device: &str) -> Result<Option<HelloView>> {
    let file = body::read_file(folder)?;
    let Some(slot) = file.hello.into_iter().find(|slot| slot.device == device) else {
        return Ok(None);
    };
    let challenge: [u8; 32] = crypto::hex_decode(&slot.challenge)?
        .try_into()
        .map_err(|_| Error::Bad("Windows Hello slot is damaged".to_owned()))?;
    Ok(Some(HelloView {
        key_name: slot.key_name,
        challenge,
    }))
}

/// Store a slot after Hello signed `challenge` twice with the same result. Replaces the
/// slot this device had.
pub fn bind_hello(
    folder: &Path,
    dek: &Dek,
    device: &str,
    key_name: &str,
    challenge: &[u8; 32],
    signature: &[u8],
) -> Result<()> {
    check_device(device)?;
    if signature.is_empty() || signature.len() > 4096 {
        return Err(Error::Bad("Windows Hello signature".to_owned()));
    }
    if key_name.is_empty() || key_name.len() > 256 {
        return Err(Error::Bad("Windows Hello key name".to_owned()));
    }
    write::open_body(&body::read_file(folder)?, dek)?;
    let key = wrapping_key(challenge, signature);
    let (nonce, wrapped) = crypto::seal(&key, dek.as_bytes())?;
    let slot = HelloSlot {
        device: device.to_owned(),
        key_name: key_name.to_owned(),
        challenge: crypto::hex_encode(challenge),
        dek_nonce: crypto::hex_encode(&nonce),
        dek: crypto::hex_encode(&wrapped),
        created_ms: files::now_ms(),
    };
    write::update_header(folder, |file| {
        file.hello.retain(|old| old.device != device);
        file.hello.push(slot);
        Ok(())
    })
}

/// Open the vault with a signature from Hello. A wrong signature is refused like a
/// wrong passphrase.
pub fn unlock_hello(folder: &Path, device: &str, signature: &[u8]) -> Result<Dek> {
    let file = body::read_file(folder)?;
    let slot = file
        .hello
        .iter()
        .find(|slot| slot.device == device)
        .ok_or_else(|| Error::Bad("Windows Hello is not set up for this PC".to_owned()))?;
    let challenge: [u8; 32] = crypto::hex_decode(&slot.challenge)?
        .try_into()
        .map_err(|_| Error::Bad("Windows Hello slot is damaged".to_owned()))?;
    let key = wrapping_key(&challenge, signature);
    let plain = crypto::open(
        &key,
        &crypto::hex_decode(&slot.dek_nonce)?,
        &crypto::hex_decode(&slot.dek)?,
    )?;
    let bytes: [u8; 32] = plain.as_slice().try_into().map_err(|_| Error::Passphrase)?;
    write::sweep_tmp(folder);
    Ok(Dek::from_bytes(bytes))
}

/// Remove the slot of `device`. Nothing to remove is fine.
pub fn unbind_hello(folder: &Path, dek: &Dek, device: &str) -> Result<()> {
    write::open_body(&body::read_file(folder)?, dek)?;
    write::update_header(folder, |file| {
        file.hello.retain(|old| old.device != device);
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::KdfParams;
    use crate::store::{create_with, put_token, token, unlock};

    #[test]
    fn a_signature_opens_the_slot_of_its_device_only() {
        let root = std::env::temp_dir().join(format!("sweeploom-hello-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let folder = root.join("vault");
        create_with(&folder, "test-pass-ok", KdfParams::FAST).unwrap();
        let dek = unlock(&folder, "test-pass-ok").unwrap();
        put_token(&folder, &dek, "openai", "hello-token-secret").unwrap();
        assert_eq!(hello_slot(&folder, "a1b2c3d4e5f60718").unwrap(), None);
        let challenge = [5_u8; 32];
        let signature = vec![9_u8; 256];
        let pc1 = "a1b2c3d4e5f60718";
        bind_hello(
            &folder,
            &dek,
            pc1,
            "SweepLoom Vault x a1",
            &challenge,
            &signature,
        )
        .unwrap();
        bind_hello(
            &folder,
            &dek,
            "pc2",
            "SweepLoom Vault x pc2",
            &[6; 32],
            &signature,
        )
        .unwrap();
        bind_hello(
            &folder,
            &dek,
            pc1,
            "SweepLoom Vault x a1",
            &challenge,
            &signature,
        )
        .unwrap();
        let raw = std::fs::read_to_string(crate::store::vault_file(&folder)).unwrap();
        assert_eq!(raw.matches("\"device\"").count(), 2, "one slot per device");
        assert!(!raw.contains("hello-token-secret"));
        let view = hello_slot(&folder, pc1).unwrap().unwrap();
        assert_eq!(view.challenge, challenge);
        assert_eq!(view.key_name, "SweepLoom Vault x a1");
        let opened = unlock_hello(&folder, pc1, &signature).unwrap();
        assert_eq!(
            token(&folder, &opened, "openai").unwrap(),
            "hello-token-secret"
        );
        assert!(matches!(
            unlock_hello(&folder, pc1, &[8_u8; 256]),
            Err(Error::Passphrase)
        ));
        assert!(unlock_hello(&folder, "pc3", &signature).is_err());
        unbind_hello(&folder, &dek, pc1).unwrap();
        assert!(unlock_hello(&folder, pc1, &signature).is_err());
        assert!(unlock_hello(&folder, "pc2", &signature).is_ok());
        let wrong = Dek::from_bytes([1; 32]);
        assert!(bind_hello(&folder, &wrong, "pc4", "k", &challenge, &signature).is_err());
        assert!(bind_hello(&folder, &dek, "bad id!", "k", &challenge, &signature).is_err());
        let _ = std::fs::remove_dir_all(root);
    }
}
