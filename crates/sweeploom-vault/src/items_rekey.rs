//! Change the passphrase; with `rotate_key`, also replace the data key and re-seal the body
//! and every pins file, with ciphertext backups first and a restore on any failure.

use std::path::{Path, PathBuf};

use super::Rotated;
use crate::crypto::{self, KdfParams};
use crate::files;
use crate::store::body::{self, FileBody};
use crate::store::body_v2::{self, Parsed};
use crate::store::{Dek, vault_file, write};
use crate::{Error, Result};

#[cfg(test)]
pub(crate) use hook::FAIL_AFTER;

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
    let pins = pins_files(folder)?;
    let saved = folder.join(format!("pre-rekey-{stamp}"));
    for path in &pins {
        let to = saved.join(path.strip_prefix(folder).unwrap_or(path));
        write::copy_private(path, &to)?;
    }
    let new = Dek::from_bytes(body::random_key());
    let result = rewrite(
        folder, &mut file, &parsed, old, &new, passphrase, params, &pins,
    );
    match result.and_then(|()| verify(folder, &new, &pins)) {
        Ok(()) => Ok(new),
        Err(error) => {
            restore(folder, backup, &saved, &pins)?;
            Err(error)
        }
    }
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
    pins: &[PathBuf],
) -> Result<()> {
    for (done, path) in pins.iter().enumerate() {
        #[cfg(test)]
        if FAIL_AFTER.with(std::cell::Cell::get) == Some(done) {
            return Err(Error::Bad("injected failure".to_owned()));
        }
        let _ = done;
        let plain = open_sealed(path, old)?;
        let (nonce, body) = crypto::seal(new.as_bytes(), &plain)?;
        let mut bytes = nonce;
        bytes.extend(body);
        files::replace(path, &bytes)?;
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

fn verify(folder: &Path, new: &Dek, pins: &[PathBuf]) -> Result<()> {
    write::open_body(&body::read_file(folder)?, new)?;
    for path in pins {
        open_sealed(path, new)?;
    }
    Ok(())
}

fn restore(folder: &Path, backup: &Path, saved: &Path, pins: &[PathBuf]) -> Result<()> {
    write::copy_private(backup, &vault_file(folder))?;
    for path in pins {
        let from = saved.join(path.strip_prefix(folder).unwrap_or(path));
        write::copy_private(&from, path)?;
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
    use std::cell::Cell;

    thread_local! {
        /// Tests: fail step 2 after re-sealing this many pins files.
        pub(crate) static FAIL_AFTER: Cell<Option<usize>> = const { Cell::new(None) };
    }
}
