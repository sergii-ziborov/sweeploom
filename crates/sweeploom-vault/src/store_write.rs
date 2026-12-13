//! Every write: in-process mutex, cross-process lock file, revision compare-and-swap,
//! a one-time ciphertext backup before the first version 2 write, atomic replace.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use super::body::{self, FileBody, VERSION};
use super::body_v2::{self, Entry, Parsed};
use super::lock;
use super::{Dek, vault_file};
use crate::crypto;
use crate::files;
use crate::{Error, Result};

/// One writer at a time inside this process: the GUI has several workers.
static BUSY: Mutex<()> = Mutex::new(());

/// Decrypt and parse the body of `file`.
pub(crate) fn open_body(file: &FileBody, dek: &Dek) -> Result<Parsed> {
    let plain = crypto::open(
        dek.as_bytes(),
        &crypto::hex_decode(&file.body_nonce)?,
        &crypto::hex_decode(&file.body)?,
    )
    .map_err(|_| Error::Bad("vault body".to_owned()))?;
    body_v2::parse(&plain, files::now_ms())
}

/// Every stored item, trashed ones included.
pub(crate) fn load(folder: &Path, dek: &Dek) -> Result<Vec<Entry>> {
    Ok(open_body(&body::read_file(folder)?, dek)?.entries)
}

/// A trashed item does not hold on to its name: `vault rm x` then `vault put-token x`
/// replaces it, as before items went to the trash. The trashed copy is dropped. True when
/// no live item has the name.
pub(crate) fn free_trashed_name(entries: &mut Vec<Entry>, name: &str) -> bool {
    entries.retain(|one| one.item.name != name || one.item.trashed_ms.is_none());
    !entries.iter().any(|one| one.item.name == name)
}

/// Load, change, and write back. Returns the version 1 backup when this write upgraded the file.
pub(crate) fn mutate(
    folder: &Path,
    dek: &Dek,
    change: impl FnOnce(&mut Vec<Entry>) -> Result<()>,
) -> Result<Option<PathBuf>> {
    let _guard = BUSY.lock().unwrap_or_else(PoisonError::into_inner);
    mutate_shared(folder, dek, change)
}

/// [`mutate`] without the in-process mutex: what two processes do.
pub(crate) fn mutate_shared(
    folder: &Path,
    dek: &Dek,
    change: impl FnOnce(&mut Vec<Entry>) -> Result<()>,
) -> Result<Option<PathBuf>> {
    let _lock = lock::acquire(folder)?;
    let mut file = body::read_file(folder)?;
    let base = file.revision;
    let parsed = open_body(&file, dek)?;
    let mut entries = parsed.entries;
    let before = body_v2::encode(&entries)?;
    change(&mut entries)?;
    let plain = body_v2::encode(&entries)?;
    if plain == before {
        // Nothing changed: no new revision, no rewrite of a synced file, and no silent
        // format upgrade on a read-mostly path such as the purge after unlock.
        return Ok(None);
    }
    let (nonce, sealed) = crypto::seal(dek.as_bytes(), &plain)?;
    let backup = if file.version < VERSION || parsed.schema < body_v2::SCHEMA {
        Some(backup_v1(folder)?)
    } else {
        None
    };
    file.body_nonce = crypto::hex_encode(&nonce);
    file.body = crypto::hex_encode(&sealed);
    file.version = VERSION;
    commit(folder, base, &mut file)?;
    Ok(backup)
}

/// Change only the header (unlock slots, id) under the same lock and revision check.
pub(crate) fn update_header(
    folder: &Path,
    change: impl FnOnce(&mut FileBody) -> Result<()>,
) -> Result<()> {
    let _guard = BUSY.lock().unwrap_or_else(PoisonError::into_inner);
    let _lock = lock::acquire(folder)?;
    let mut file = body::read_file(folder)?;
    let base = file.revision;
    change(&mut file)?;
    commit(folder, base, &mut file)
}

/// Run `job` while holding both locks (key rotation).
pub(crate) fn exclusive<T>(folder: &Path, job: impl FnOnce() -> Result<T>) -> Result<T> {
    let _guard = BUSY.lock().unwrap_or_else(PoisonError::into_inner);
    let _lock = lock::acquire(folder)?;
    job()
}

/// Write `file` with `revision = base + 1` unless someone else wrote since `base`.
pub(crate) fn commit(folder: &Path, base: u64, file: &mut FileBody) -> Result<()> {
    if body::read_file(folder)?.revision != base {
        return Err(Error::Changed);
    }
    if file.id.is_none() {
        file.id = Some(body::new_id());
    }
    file.revision = base.wrapping_add(1);
    body::write_file(&vault_file(folder), file)
}

/// Byte copy of the current file before its first version 2 write.
pub(crate) fn backup_v1(folder: &Path) -> Result<PathBuf> {
    let first = folder.join("vault.slv.v1-backup.json");
    let target = if first.exists() {
        let stamp = files::stamp(files::now_ms());
        free_name(folder, &format!("vault.slv.v1-backup-{stamp}"))
    } else {
        first
    };
    copy_private(&vault_file(folder), &target)?;
    Ok(target)
}

/// `<stem>.json`, or `<stem>-2.json`, `-3` … when taken.
pub(crate) fn free_name(folder: &Path, stem: &str) -> PathBuf {
    let mut path = folder.join(format!("{stem}.json"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{stem}-{n}.json"));
        n += 1;
    }
    path
}

/// Copy a ciphertext file through temp + rename.
pub(crate) fn copy_private(from: &Path, to: &Path) -> Result<()> {
    files::replace(to, &std::fs::read(from)?)
}

/// Remove `vault.slv.*.tmp` left by a crash, once the vault opened, if older than 10 minutes.
pub(crate) fn sweep_tmp(folder: &Path) {
    let Ok(listing) = std::fs::read_dir(folder) else {
        return;
    };
    let limit = std::time::Duration::from_secs(600);
    for entry in listing.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !(name.starts_with("vault.slv.") && name.ends_with(".tmp")) {
            continue;
        }
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|time| time.elapsed().ok())
            .is_some_and(|age| age > limit);
        if old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}
