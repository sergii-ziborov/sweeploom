//! Windows Hello for the real API: the oskit binding, and setting up or removing this PC's Hello
//! slot of the vault.

use sweeploom_oskit::hello::{HelloError, Verifier};

use super::more::random;
use super::{Fail, HelloApi, RealApi, Res};

/// Windows Hello through oskit.
pub(super) struct OskitHello;

impl HelloApi for OskitHello {
    fn supported(&self) -> bool {
        sweeploom_oskit::hello::supported()
    }

    fn create(&self, key: &str) -> Result<(), HelloError> {
        sweeploom_oskit::hello::create(key)
    }

    fn sign(&self, key: &str, challenge: &[u8; 32]) -> Result<Vec<u8>, HelloError> {
        sweeploom_oskit::hello::sign(key, challenge)
    }

    fn delete(&self, key: &str) -> Result<(), HelloError> {
        sweeploom_oskit::hello::delete(key)
    }

    fn verify(&self, message: &str) -> Result<bool, HelloError> {
        sweeploom_oskit::hello::verify(message, None)
    }

    fn verifier(&self) -> Verifier {
        sweeploom_oskit::hello::verifier()
    }
}

impl RealApi {
    /// Set Hello up for the open vault on this PC: a key whose signature is the same twice.
    pub(super) fn bind_hello_here(&self) -> Res<()> {
        let (folder, dek) = self.open()?;
        let device = self.device()?;
        let key = format!(
            "SweepLoom Vault {} {device}",
            sweeploom_vault::vault_id(&folder)?
        );
        let mut challenge = [0_u8; 32];
        challenge.copy_from_slice(&random(32));
        let _ = self.hello.delete(&key);
        self.hello.create(&key)?;
        let first = self.hello.sign(&key, &challenge)?;
        let second = self.hello.sign(&key, &challenge)?;
        if first != second {
            let _ = self.hello.delete(&key);
            return Err(Fail::other(
                "Windows Hello on this PC cannot unlock the vault. Use the passphrase.",
            ));
        }
        Ok(sweeploom_vault::bind_hello(
            &folder, &dek, &device, &key, &challenge, &first,
        )?)
    }

    /// Remove this PC's Hello slot and its key.
    pub(super) fn remove_hello_here(&self) -> Res<()> {
        let (folder, dek) = self.open()?;
        let device = self.device()?;
        if let Some(view) = sweeploom_vault::hello_slot(&folder, &device)? {
            let _ = self.hello.delete(&view.key_name);
            sweeploom_vault::unbind_hello(&folder, &dek, &device)?;
        }
        Ok(())
    }
}
