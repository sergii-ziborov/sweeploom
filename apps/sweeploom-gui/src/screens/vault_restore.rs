//! Finding the files that may hold a vault, and restoring one after a test unlock.

use std::path::Path;

/// At most this many files are listed.
const MAX_LISTED: usize = 50;

use super::api::{Candidate, Fail, FailKind, Res};

/// Files in `folder` that may hold a vault: temporary files, upgrade and key-change backups and
/// conflict copies. The live file itself is not listed. Newest first.
#[must_use]
pub(crate) fn scan(folder: &Path) -> Vec<Candidate> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut found: Vec<Candidate> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let wanted = name.starts_with("vault.slv") && name != "vault.slv.json";
            let meta = entry.metadata().ok().filter(std::fs::Metadata::is_file)?;
            if !wanted || name.ends_with(".lock") {
                return None;
            }
            let modified_ms = meta
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |elapsed| elapsed.as_millis() as i64);
            Some(Candidate {
                path: entry.path(),
                name,
                size: meta.len(),
                modified_ms,
            })
        })
        .collect();
    found.sort_by(|a, b| b.modified_ms.cmp(&a.modified_ms).then(a.name.cmp(&b.name)));
    found.truncate(MAX_LISTED);
    found
}

/// Test-unlock `file` with `pass` in memory, then make it the vault file of `folder`.
pub(crate) fn restore(folder: &Path, file: &Path, pass: &str) -> Res<()> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let probe =
        std::env::temp_dir().join(format!("sweeploom-restore-{}-{stamp}", std::process::id()));
    let io = |_: std::io::Error| Fail::other("The file could not be read.");
    std::fs::create_dir_all(&probe).map_err(io)?;
    let tried = std::fs::copy(file, sweeploom_vault::vault_file(&probe))
        .map_err(io)
        .and_then(|_| sweeploom_vault::unlock(&probe, pass).map_err(Fail::from));
    let _ = std::fs::remove_dir_all(&probe);
    tried.map(drop).map_err(|fail| {
        if fail.kind == FailKind::Passphrase {
            Fail::of(
                FailKind::Passphrase,
                "That passphrase does not open this file.",
            )
        } else {
            fail
        }
    })?;
    let target = sweeploom_vault::vault_file(folder);
    let temp = folder.join("vault.slv.json.restore.tmp");
    let write = || -> std::io::Result<()> {
        std::fs::copy(file, &temp)?;
        // FlushFileBuffers needs a handle with write access on Windows.
        std::fs::OpenOptions::new()
            .write(true)
            .open(&temp)?
            .sync_all()?;
        std::fs::rename(&temp, &target)
    };
    write().map_err(|error| {
        let _ = std::fs::remove_file(&temp);
        drop(error);
        Fail::other("The file could not be put in place.")
    })
}

/// When the vault file in `folder` is still format version 1: the upgrade backups already
/// in the folder (A.3). Backups next to a version 1 file mean an older SweepLoom wrote the
/// file back after the upgrade.
pub(crate) fn old_format(folder: &Path) -> Option<Vec<std::path::PathBuf>> {
    let bytes = std::fs::read(sweeploom_vault::vault_file(folder)).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    (value.get("version")?.as_u64()? == 1).then(|| v1_backups(folder))
}

/// `vault.slv.v1-backup*.json` in `folder`, oldest first.
pub(crate) fn v1_backups(folder: &Path) -> Vec<std::path::PathBuf> {
    let mut found: Vec<_> = scan(folder)
        .into_iter()
        .filter(|item| item.name.starts_with("vault.slv.v1-backup"))
        .collect();
    found.sort_by_key(|item| item.modified_ms);
    found.into_iter().map(|item| item.path).collect()
}

pub(super) fn size_text(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.1} MB", bytes as f64 / 1_048_576.0)
    } else {
        format!("{} KB", bytes.div_ceil(1024).max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scan_lists_stale_and_backup_files_but_not_the_live_file() {
        let dir = std::env::temp_dir().join(format!("sweeploom-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in [
            "vault.slv.json",
            "vault.slv.4120.7.tmp",
            "vault.slv.v1-backup.json",
            "vault.slv.lock",
            "notes.txt",
        ] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let names: Vec<String> = scan(&dir).into_iter().map(|item| item.name).collect();
        assert!(names.contains(&"vault.slv.4120.7.tmp".to_owned()));
        assert!(names.contains(&"vault.slv.v1-backup.json".to_owned()));
        assert!(
            !names
                .iter()
                .any(|name| name == "vault.slv.json" || name.ends_with(".lock"))
        );
        assert_eq!(names.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_that_does_not_open_is_never_put_in_place() {
        let dir = std::env::temp_dir().join(format!("sweeploom-restore-t-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let junk = dir.join("vault.slv.junk.json");
        std::fs::write(&junk, b"not a vault").unwrap();
        assert!(restore(&dir, &junk, "whatever").is_err());
        assert!(!sweeploom_vault::vault_file(&dir).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sizes_read_plainly() {
        assert_eq!(size_text(100), "1 KB");
        assert_eq!(size_text(64 * 1024), "64 KB");
        assert_eq!(size_text(3 * 1_048_576), "3.0 MB");
    }
}
