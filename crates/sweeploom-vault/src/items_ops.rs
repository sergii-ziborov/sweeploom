//! Operations on version 2 items. Owner: A1.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::crypto::KdfParams;
use crate::items::{Category, Health, Item, ItemDraft, ItemSummary, Saved};
use crate::store::body_v2::Entry;
use crate::store::{self, Dek, body, write};
use crate::strength::strength;
use crate::{Error, Result};

#[path = "items_rekey.rs"]
pub(crate) mod rekey;
#[path = "items_save.rs"]
mod save;
#[path = "items_util.rs"]
pub(crate) mod util;
#[path = "items_view.rs"]
mod view;

/// What a passphrase change produced.
pub struct Rotated {
    /// The new data key when the key was replaced.
    pub new_dek: Option<Dek>,
    /// The backup of the old file.
    pub backup: PathBuf,
}

const DAY_MS: i64 = 86_400_000;

/// Summaries of every item (trashed ones flagged), with health, without secrets.
pub fn summaries(folder: &Path, dek: &Dek, now_ms: i64, old_days: u32) -> Result<Vec<ItemSummary>> {
    let entries = store::load(folder, dek)?;
    let hashes: Vec<Option<[u8; 32]>> = entries
        .iter()
        .map(|entry| {
            util::main_secret(&entry.item).map(|secret| Sha256::digest(secret.as_bytes()).into())
        })
        .collect();
    Ok(entries
        .iter()
        .enumerate()
        .map(|(at, entry)| {
            let item = &entry.item;
            let reused = hashes[at].map_or(0, |mine| {
                entries
                    .iter()
                    .zip(&hashes)
                    .enumerate()
                    .filter(|(other, (them, hash))| {
                        *other != at && them.item.trashed_ms.is_none() && **hash == Some(mine)
                    })
                    .count()
            });
            let health = Health {
                weak: matches!(item.category, Category::Login | Category::Password)
                    && util::main_secret(item).is_some_and(|secret| strength(&secret).score <= 1),
                reused: u16::try_from(reused).unwrap_or(u16::MAX),
                old: old_days > 0
                    && item.secret_changed_ms.is_some_and(|changed| {
                        now_ms.saturating_sub(changed) > i64::from(old_days).saturating_mul(DAY_MS)
                    }),
            };
            view::summary(item, health)
        })
        .collect())
}

/// One full item, trashed or not.
pub fn item(folder: &Path, dek: &Dek, name: &str) -> Result<Item> {
    Ok(find(store::load(folder, dek)?, name)?.item)
}

/// The value of one field.
pub fn field_secret(
    folder: &Path,
    dek: &Dek,
    name: &str,
    field_id: &str,
) -> Result<Zeroizing<String>> {
    let entry = find(store::load(folder, dek)?, name)?;
    util::value(&entry.item, field_id)
        .map(|text| Zeroizing::new(text.to_owned()))
        .ok_or_else(|| Error::Bad(format!("item {name} has no field {field_id}")))
}

fn find(entries: Vec<Entry>, name: &str) -> Result<Entry> {
    entries
        .into_iter()
        .find(|entry| entry.item.name == name)
        .ok_or_else(|| Error::Unknown(name.to_owned()))
}

/// Create or change an item. `Error::Changed` when it changed elsewhere.
pub fn save_item(folder: &Path, dek: &Dek, draft: &ItemDraft, now_ms: i64) -> Result<Saved> {
    save::save(folder, dek, draft, now_ms)
}

fn change_one(
    folder: &Path,
    dek: &Dek,
    name: &str,
    change: impl FnOnce(&mut Item) -> Result<()>,
) -> Result<()> {
    store::mutate(folder, dek, |entries| {
        let entry = entries
            .iter_mut()
            .find(|entry| entry.item.name == name)
            .ok_or_else(|| Error::Unknown(name.to_owned()))?;
        change(&mut entry.item)
    })
    .map(|_| ())
}

/// Mark or unmark a favorite.
pub fn set_favorite(folder: &Path, dek: &Dek, name: &str, on: bool) -> Result<()> {
    change_one(folder, dek, name, |item| {
        item.favorite = on;
        Ok(())
    })
}

/// Move an item to the trash.
pub fn trash_item(folder: &Path, dek: &Dek, name: &str, now_ms: i64) -> Result<()> {
    change_one(folder, dek, name, |item| {
        item.trashed_ms.get_or_insert(now_ms);
        Ok(())
    })
}

/// Take an item out of the trash.
pub fn restore_item(folder: &Path, dek: &Dek, name: &str) -> Result<()> {
    change_one(folder, dek, name, |item| {
        item.trashed_ms = None;
        Ok(())
    })
}

/// Delete a trashed item for good. Items that are not in the trash are refused.
pub fn purge_item(folder: &Path, dek: &Dek, name: &str) -> Result<()> {
    store::mutate(folder, dek, |entries| {
        let at = entries
            .iter()
            .position(|entry| entry.item.name == name)
            .ok_or_else(|| Error::Unknown(name.to_owned()))?;
        if entries[at].item.trashed_ms.is_none() {
            return Err(Error::Bad(format!(
                "item {name} is not in the trash; move it there first"
            )));
        }
        entries.remove(at);
        Ok(())
    })
    .map(|_| ())
}

/// Delete trashed items that have been in the trash longer than `older_than_ms`.
/// Returns how many.
pub fn purge_trash(folder: &Path, dek: &Dek, older_than_ms: i64) -> Result<usize> {
    let now = crate::files::now_ms();
    let mut gone = 0;
    store::mutate(folder, dek, |entries| {
        let before = entries.len();
        entries.retain(|entry| {
            entry
                .item
                .trashed_ms
                .is_none_or(|at| now.saturating_sub(at) < older_than_ms)
        });
        gone = before - entries.len();
        Ok(())
    })?;
    Ok(gone)
}

/// Change the passphrase, and the data key when `rotate_key` is set.
pub fn change_passphrase(
    folder: &Path,
    dek: &Dek,
    new: &str,
    params: KdfParams,
    rotate_key: bool,
) -> Result<Rotated> {
    rekey::change(folder, dek, new, params, rotate_key)
}

/// Check that `file` (the bytes of a vault file) opens with `dek` and its body parses.
pub fn verify_opens_bytes(file: &[u8], dek: &Dek) -> Result<()> {
    let header = body::parse(file)?;
    body::check_lengths(&header)?;
    write::open_body(&header, dek).map(|_| ())
}

/// Check that `file` has the structure of a vault file, without a key.
pub fn check_structure(file: &[u8]) -> Result<()> {
    body::check_lengths(&body::parse(file)?)
}

/// The vault's id from its header. A file without one gets an id now.
pub fn vault_id(folder: &Path) -> Result<String> {
    if let Some(id) = body::read_file(folder)?.id {
        return Ok(id);
    }
    write::update_header(folder, |_| Ok(()))?;
    body::read_file(folder)?
        .id
        .ok_or_else(|| Error::Bad("vault id".to_owned()))
}

#[cfg(test)]
#[path = "migrate_tests.rs"]
mod migrate_tests;
#[cfg(test)]
#[path = "rekey_tests.rs"]
mod rekey_tests;
#[cfg(test)]
#[path = "items_ops_tests.rs"]
mod tests;
