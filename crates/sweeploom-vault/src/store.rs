//! One JSON file in the chosen folder. Header is KDF data. Body is ciphertext.

use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Serialize;
use zeroize::Zeroize;

use crate::crypto::{self, KdfParams};
use crate::files;
use crate::items::{Category, FieldKind};
use crate::passkey;
use crate::{Error, Result};

use body::FileBody;
use body_v1::StoredPasskey;
use body_v2::{Entry, blank, field};

/// Data key. Debug output does not print the bytes.
pub struct Dek([u8; 32]);

impl Drop for Dek {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl Dek {
    pub(crate) fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub(crate) fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

/// Public row. No secret and no private key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ItemView {
    /// Stable name inside this vault.
    pub name: String,
    /// `token`, `login`, `passkey`, `password`, `note`, `card` or `identity`.
    pub kind: String,
    /// Passkey relying party, when this row is a passkey.
    pub rp_id: Option<String>,
    /// Passkey account name.
    pub user_name: Option<String>,
    /// Passkey credential id, base64url.
    pub credential_id: Option<String>,
    /// COSE public key, base64url.
    pub public_cose: Option<String>,
    /// Title. MCP tools leave it out unless the person allowed titles.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Category.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<Category>,
    /// Tags.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
}

/// Public half of a passkey just created.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PasskeyCreated {
    /// Vault name.
    pub name: String,
    /// Relying party id stored with the key.
    pub rp_id: String,
    /// Account label stored with the key.
    pub user_name: String,
    /// Credential id, base64url.
    pub credential_id: String,
    /// COSE_Key, base64url.
    pub public_cose: String,
}

#[path = "store_body.rs"]
pub(crate) mod body;
#[path = "body_v1.rs"]
pub(crate) mod body_v1;
#[path = "body_v2.rs"]
pub(crate) mod body_v2;
#[path = "store_lock.rs"]
pub(crate) mod lock;
#[path = "store_write.rs"]
pub(crate) mod write;

pub(crate) use write::{free_trashed_name, load, mutate};

/// Path of the vault file inside `folder`.
#[must_use]
pub fn vault_file(folder: &Path) -> PathBuf {
    folder.join("vault.slv.json")
}

/// Create a vault with [`KdfParams::PRODUCTION`].
pub fn create(folder: &Path, passphrase: &str) -> Result<()> {
    create_with(folder, passphrase, KdfParams::PRODUCTION)
}

/// Create a vault (format 2). `params` is stored in the file and used on unlock.
pub fn create_with(folder: &Path, passphrase: &str, params: KdfParams) -> Result<()> {
    body::check_passphrase(passphrase)?;
    std::fs::create_dir_all(folder)?;
    let _lock = lock::acquire(folder)?;
    let path = vault_file(folder);
    if path.exists() {
        return Err(Error::Bad("vault already exists".to_owned()));
    }
    let dek = Dek::from_bytes(body::random_key());
    let plain = body_v2::encode(&[])?;
    body::write_file(
        &path,
        &body::new_file(passphrase, params, dek.as_bytes(), &plain)?,
    )
}

/// Open the data key. Wrong passphrase and a damaged wrap share one error.
pub fn unlock(folder: &Path, passphrase: &str) -> Result<Dek> {
    let file = body::read_file(folder)?;
    let dek = unwrap_with(&file, passphrase)?;
    write::sweep_tmp(folder);
    Ok(dek)
}

pub(crate) fn unwrap_with(file: &FileBody, passphrase: &str) -> Result<Dek> {
    let params = KdfParams {
        memory_kib: file.memory_kib,
        iterations: file.iterations,
        lanes: file.lanes,
    };
    let wrapping = zeroize::Zeroizing::new(crypto::derive(
        passphrase,
        &crypto::hex_decode(&file.salt)?,
        params,
    )?);
    let plain = crypto::open(
        &wrapping,
        &crypto::hex_decode(&file.dek_nonce)?,
        &crypto::hex_decode(&file.dek)?,
    )?;
    let bytes: [u8; 32] = plain.as_slice().try_into().map_err(|_| Error::Passphrase)?;
    Ok(Dek::from_bytes(bytes))
}

/// Store a token under `name` (an API token item).
pub fn put_token(folder: &Path, dek: &Dek, name: &str, secret: &str) -> Result<()> {
    body::check_name(name)?;
    if secret.is_empty() {
        return Err(Error::Bad("token is empty".to_owned()));
    }
    let now = files::now_ms();
    let mut item = blank(name, name, Category::Token, now);
    item.fields
        .push(field("secret", "Secret", FieldKind::Secret, secret));
    item.secret_changed_ms = Some(now);
    insert(
        folder,
        dek,
        Entry {
            item,
            passkey: None,
        },
    )
}

/// Create a software passkey and store the private key.
pub fn create_passkey(
    folder: &Path,
    dek: &Dek,
    name: &str,
    rp_id: &str,
    user_name: &str,
) -> Result<PasskeyCreated> {
    body::check_name(name)?;
    let material = passkey::generate(rp_id, user_name)?;
    let created = PasskeyCreated {
        name: name.to_owned(),
        rp_id: material.rp_id.clone(),
        user_name: material.user_name.clone(),
        credential_id: body::b64(&material.credential_id),
        public_cose: body::b64(&material.public_cose),
    };
    let stored = StoredPasskey {
        rp_id: material.rp_id.clone(),
        user_name: material.user_name.clone(),
        user_handle: body::b64(&material.user_handle),
        credential_id: created.credential_id.clone(),
        public_cose: created.public_cose.clone(),
        private_pkcs8: body::b64(&material.private_pkcs8),
    };
    let title = format!("{} ({})", stored.rp_id, stored.user_name);
    let mut item = blank(name, &title, Category::Passkey, files::now_ms());
    item.fields = body_v2::passkey_fields(&stored);
    insert(
        folder,
        dek,
        Entry {
            item,
            passkey: Some(stored),
        },
    )?;
    Ok(created)
}

fn insert(folder: &Path, dek: &Dek, entry: Entry) -> Result<()> {
    mutate(folder, dek, |entries| {
        if !free_trashed_name(entries, &entry.item.name) {
            return Err(Error::Exists);
        }
        entries.push(entry);
        Ok(())
    })?;
    Ok(())
}

/// Names, kinds, titles, tags and public passkey fields. Trashed items are left out.
pub fn items(folder: &Path, dek: &Dek) -> Result<Vec<ItemView>> {
    Ok(load(folder, dek)?
        .into_iter()
        .filter(|entry| entry.item.trashed_ms.is_none())
        .map(|entry| {
            let key = entry.passkey.as_ref();
            let item = &entry.item;
            ItemView {
                name: item.name.clone(),
                kind: kind_name(item.category).to_owned(),
                rp_id: key.map(|row| row.rp_id.clone()),
                user_name: key.map(|row| row.user_name.clone()),
                credential_id: key.map(|row| row.credential_id.clone()),
                public_cose: key.map(|row| row.public_cose.clone()),
                title: Some(item.title.clone()),
                category: Some(item.category),
                tags: Some(item.tags.clone()),
            }
        })
        .collect())
}

pub(crate) fn kind_name(category: Category) -> &'static str {
    match category {
        Category::Login => "login",
        Category::Password => "password",
        Category::Token => "token",
        Category::Passkey => "passkey",
        Category::Note => "note",
        Category::Card => "card",
        Category::Identity => "identity",
    }
}

/// The live (not trashed) entry `name`.
pub(crate) fn live(entries: Vec<Entry>, name: &str) -> Result<Entry> {
    entries
        .into_iter()
        .find(|entry| entry.item.name == name && entry.item.trashed_ms.is_none())
        .ok_or_else(|| Error::Unknown(name.to_owned()))
}

/// Token bytes for one name.
pub fn token(folder: &Path, dek: &Dek, name: &str) -> Result<String> {
    let entry = live(load(folder, dek)?, name)?;
    if entry.item.category != Category::Token {
        return Err(Error::NotToken(name.to_owned()));
    }
    entry
        .item
        .fields
        .iter()
        .find(|one| one.id == "secret")
        .map(|one| one.value.to_string())
        .ok_or_else(|| Error::NotToken(name.to_owned()))
}

/// Sign `message` with the named passkey. Returns a DER ECDSA signature.
pub fn sign_passkey(folder: &Path, dek: &Dek, name: &str, message: &[u8]) -> Result<Vec<u8>> {
    let entry = live(load(folder, dek)?, name)?;
    let passkey = entry
        .passkey
        .as_ref()
        .ok_or_else(|| Error::NotPasskey(name.to_owned()))?;
    let pkcs8 = zeroize::Zeroizing::new(
        URL_SAFE_NO_PAD
            .decode(&passkey.private_pkcs8)
            .map_err(|_| Error::Bad("passkey key".to_owned()))?,
    );
    passkey::sign(&pkcs8, message)
}

#[path = "prf.rs"]
mod prf;

pub use prf::{PrfView, UNLOCK_RP, bind_prf, new_prf_salt, prf_view, unlock_prf};

#[cfg(test)]
#[path = "store_tests.rs"]
mod store_tests;
