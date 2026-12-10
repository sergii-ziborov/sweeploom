//! Operations on version 2 items. Owner: A1.
//!
//! **Stub.** Every function answers `Error::Bad("not built yet")`. The signatures are final.

use std::path::{Path, PathBuf};

use zeroize::Zeroizing;

use crate::crypto::KdfParams;
use crate::items::{Item, ItemDraft, ItemSummary, Saved};
use crate::store::Dek;
use crate::{Error, Result};

fn not_built<T>() -> Result<T> {
    Err(Error::Bad("not built yet".to_owned()))
}

/// What a passphrase change produced.
pub struct Rotated {
    /// The new data key when the key was replaced.
    pub new_dek: Option<Dek>,
    /// The backup of the old file.
    pub backup: PathBuf,
}

/// Summaries of every item, with health, without secrets.
pub fn summaries(
    _folder: &Path,
    _dek: &Dek,
    _now_ms: i64,
    _old_days: u32,
) -> Result<Vec<ItemSummary>> {
    not_built()
}

/// One full item.
pub fn item(_folder: &Path, _dek: &Dek, _name: &str) -> Result<Item> {
    not_built()
}

/// The value of one secret field.
pub fn field_secret(
    _folder: &Path,
    _dek: &Dek,
    _name: &str,
    _field_id: &str,
) -> Result<Zeroizing<String>> {
    not_built()
}

/// Create or change an item. `Error::Changed` when it changed elsewhere.
pub fn save_item(_folder: &Path, _dek: &Dek, _draft: &ItemDraft, _now_ms: i64) -> Result<Saved> {
    not_built()
}

/// Mark or unmark a favorite.
pub fn set_favorite(_folder: &Path, _dek: &Dek, _name: &str, _on: bool) -> Result<()> {
    not_built()
}

/// Move an item to the trash.
pub fn trash_item(_folder: &Path, _dek: &Dek, _name: &str, _now_ms: i64) -> Result<()> {
    not_built()
}

/// Take an item out of the trash.
pub fn restore_item(_folder: &Path, _dek: &Dek, _name: &str) -> Result<()> {
    not_built()
}

/// Delete a trashed item for good.
pub fn purge_item(_folder: &Path, _dek: &Dek, _name: &str) -> Result<()> {
    not_built()
}

/// Delete trashed items older than `older_than_ms`. Returns how many.
pub fn purge_trash(_folder: &Path, _dek: &Dek, _older_than_ms: i64) -> Result<usize> {
    not_built()
}

/// Change the passphrase, and the data key when `rotate_key` is set.
pub fn change_passphrase(
    _folder: &Path,
    _dek: &Dek,
    _new: &str,
    _params: KdfParams,
    _rotate_key: bool,
) -> Result<Rotated> {
    not_built()
}

/// Check that `file` (the bytes of a vault file) opens with `dek`.
pub fn verify_opens_bytes(_file: &[u8], _dek: &Dek) -> Result<()> {
    not_built()
}

/// Check that `file` has the structure of a vault file, without a key.
pub fn check_structure(_file: &[u8]) -> Result<()> {
    not_built()
}

/// The vault's id from its header.
pub fn vault_id(_folder: &Path) -> Result<String> {
    not_built()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stubs_refuse_without_touching_anything() {
        let dir = std::env::temp_dir().join("sweeploom-vault-stub-never-created");
        assert!(matches!(vault_id(&dir), Err(Error::Bad(text)) if text.contains("not built")));
        assert!(check_structure(b"{}").is_err());
        assert!(!dir.exists());
    }
}
