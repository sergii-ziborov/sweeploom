//! Change the passphrase; with `rotate_key`, also replace the data key and re-seal the body
//! and every pins file, with ciphertext backups first and a restore on any failure.

use std::path::{Path, PathBuf};

use super::Rotated;
use crate::crypto::{self, KdfParams};
use crate::files;
use crate::snap;
use crate::store::body::{self, FileBody};
use crate::store::body_v2::{self, Parsed};
use crate::store::{Dek, vault_file, write};
use crate::{Error, Result};

#[cfg(test)]
pub(crate) use hook::{FAIL_AFTER, OUTBOX_ROOT};

pub(super) fn change(
    folder: &Path,
    dek: &Dek,
    new: &str,
    params: KdfParams,
    rotate: bool,
) -> Result<Rotated> {
    body::check_passphrase(new)?;
    write::exclusive(folder, || {
        let file = body::read_file(folder)?;
        let parsed = write::open_body(&file, dek)?;
        let stamp = files::stamp(files::now_ms());
        let backup = write::free_name(folder, &format!("vault.slv.pre-rekey-{stamp}"));
        write::copy_private(&vault_file(folder), &backup)?;
        if rotate {
            let new_dek = rotate_key(folder, file, parsed, dek, new, params, &backup, &stamp)?;
            Ok(Rotated {
                new_dek: Some(new_dek),
                backup,
            })
        } else {
            let base = file.revision;
            let mut file = file;
            wrap(&mut file, dek, new, params)?;
            write::commit(folder, base, &mut file)?;
            Ok(Rotated {
                new_dek: None,
                backup,
            })
        }
    })
}

/// Seal `dek` under a fresh salt and `passphrase`.
fn wrap(file: &mut FileBody, dek: &Dek, passphrase: &str, params: KdfParams) -> Result<()> {
    let salt = crypto::random(16);
    let wrapping = zeroize::Zeroizing::new(crypto::derive(passphrase, &salt, params)?);
    let (nonce, wrapped) = crypto::seal(&wrapping, dek.as_bytes())?;
    file.memory_kib = params.memory_kib;
    file.iterations = params.iterations;
    file.lanes = params.lanes;
    file.salt = crypto::hex_encode(&salt);
    file.dek_nonce = crypto::hex_encode(&nonce);
    file.dek = crypto::hex_encode(&wrapped);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn rotate_key(
    folder: &Path,
    mut file: FileBody,
    parsed: Parsed,
    old: &Dek,
    passphrase: &str,
    params: KdfParams,
    backup: &Path,
    stamp: &str,
) -> Result<Dek> {
    let saved = folder.join(format!("pre-rekey-{stamp}"));
    let pins = sealed_files(folder, old, &saved, stamp)?;
    for one in &pins {
        write::copy_private(&one.path, &one.copy)?;
    }
    let new = Dek::from_bytes(body::random_key());
    let result = rewrite(
        folder, &mut file, &parsed, old, &new, passphrase, params, &pins,
    );
    match result.and_then(|()| verify(folder, &new, &pins)) {
        Ok(()) => {
            // The outbox copies are local content sealed with the key being retired: they go
            // now. The copies of the folder's own pins files stay with the vault backup.
            for one in pins.iter().filter(|one| one.outbox) {
                let _ = std::fs::remove_file(&one.copy);
                if let Some(dir) = one.copy.parent() {
                    let _ = std::fs::remove_dir(dir);
                }
            }
            Ok(new)
        }
        Err(error) => {
            restore(folder, backup, &pins)?;
            Err(error)
        }
    }
}

/// A file sealed with the data key, and where its pre-rekey copy goes.
struct Sealed {
    path: PathBuf,
    copy: PathBuf,
    /// A pins outbox: its files are sealed inside it too.
    outbox: bool,
}

/// The pins index and blobs in the vault folder, plus the pins outboxes in app data
/// (snapshots waiting for the folder) that the old key opens. Outbox copies stay in app
/// data next to their originals, never in the (synced, removable) vault folder.
fn sealed_files(folder: &Path, old: &Dek, saved: &Path, stamp: &str) -> Result<Vec<Sealed>> {
    let mut out: Vec<Sealed> = pins_files(folder)?
        .into_iter()
        .map(|path| Sealed {
            copy: saved.join(path.strip_prefix(folder).unwrap_or(&path)),
            path,
            outbox: false,
        })
        .collect();
    for path in outbox_files(old) {
        let name = path.file_name().unwrap_or_default().to_owned();
        let dir = path
            .parent()
            .unwrap_or(saved)
            .join(format!("pre-rekey-{stamp}"));
        out.push(Sealed {
            copy: dir.join(name),
            path,
            outbox: true,
        });
    }
    Ok(out)
}

/// `<app data>/vault-outbox/*.bin` that `old` opens; outboxes of another vault stay as they are.
fn outbox_files(old: &Dek) -> Vec<PathBuf> {
    let Some(root) = app_root() else {
        return Vec::new();
    };
    let Ok(listing) = std::fs::read_dir(root.join("vault-outbox")) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = listing
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension().is_some_and(|ext| ext == "bin")
                && path.is_file()
                && snap::outbox_opens(path, old).is_ok()
        })
        .collect();
    out.sort();
    out
}

/// App data of this process. Tests see only the directory they set, never the real one.
fn app_root() -> Option<PathBuf> {
    #[cfg(test)]
    return hook::OUTBOX_ROOT.with(|cell| cell.borrow().clone());
    #[cfg(not(test))]
    Some(crate::session::Layout::current().root)
}

#[allow(clippy::too_many_arguments)]
fn rewrite(
    folder: &Path,
    file: &mut FileBody,
    parsed: &Parsed,
    old: &Dek,
    new: &Dek,
    passphrase: &str,
    params: KdfParams,
    pins: &[Sealed],
) -> Result<()> {
    for (done, one) in pins.iter().enumerate() {
        #[cfg(test)]
        if FAIL_AFTER.with(std::cell::Cell::get) == Some(done) {
            return Err(Error::Bad("injected failure".to_owned()));
        }
        let _ = done;
        if one.outbox {
            snap::reseal_outbox(&one.path, old, new)?;
            continue;
        }
        let plain = open_sealed(&one.path, old)?;
        let (nonce, body) = crypto::seal(new.as_bytes(), &plain)?;
        let mut bytes = nonce;
        bytes.extend(body);
        files::replace(&one.path, &bytes)?;
    }
    let base = file.revision;
    if file.version < body::VERSION || parsed.schema < body_v2::SCHEMA {
        write::backup_v1(folder)?;
    }
    let plain = body_v2::encode(&parsed.entries)?;
    let (nonce, sealed) = crypto::seal(new.as_bytes(), &plain)?;
    wrap(file, new, passphrase, params)?;
    file.body_nonce = crypto::hex_encode(&nonce);
    file.body = crypto::hex_encode(&sealed);
    file.version = body::VERSION;
    file.prf = None;
    file.hello.clear();
    write::commit(folder, base, file)
}

fn verify(folder: &Path, new: &Dek, pins: &[Sealed]) -> Result<()> {
    write::open_body(&body::read_file(folder)?, new)?;
    for one in pins {
        if one.outbox {
            snap::outbox_opens(&one.path, new)?;
        } else {
            open_sealed(&one.path, new)?;
        }
    }
    Ok(())
}

fn restore(folder: &Path, backup: &Path, pins: &[Sealed]) -> Result<()> {
    write::copy_private(backup, &vault_file(folder))?;
    for one in pins {
        write::copy_private(&one.copy, &one.path)?;
    }
    Ok(())
}

/// The pins index and blobs (`snap.idx`, `b/*`): nonce then ciphertext, sealed with the key.
fn pins_files(folder: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let index = folder.join("snap.idx");
    if index.is_file() {
        out.push(index);
    }
    let blobs = folder.join("b");
    if blobs.is_dir() {
        for entry in std::fs::read_dir(blobs)? {
            let path = entry?.path();
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            if path.is_file() && name.len() == 32 && name.chars().all(|ch| ch.is_ascii_hexdigit()) {
                out.push(path);
            }
        }
    }
    out.sort();
    Ok(out)
}

pub(crate) fn open_sealed(path: &Path, dek: &Dek) -> Result<zeroize::Zeroizing<Vec<u8>>> {
    let bytes = std::fs::read(path)?;
    if bytes.len() < 24 {
        return Err(Error::Bad("pins file is damaged".to_owned()));
    }
    crypto::open(dek.as_bytes(), &bytes[..24], &bytes[24..])
        .map_err(|_| Error::Bad("pins file does not open".to_owned()))
}

#[cfg(test)]
mod hook {
    #![allow(clippy::missing_const_for_thread_local)]
    use std::cell::{Cell, RefCell};
    use std::path::PathBuf;

    thread_local! {
        /// Tests: fail step 2 after re-sealing this many pins files.
        pub(crate) static FAIL_AFTER: Cell<Option<usize>> = const { Cell::new(None) };
        /// Tests: the app data whose outboxes a rotation re-seals (none by default).
        pub(crate) static OUTBOX_ROOT: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    }
}
