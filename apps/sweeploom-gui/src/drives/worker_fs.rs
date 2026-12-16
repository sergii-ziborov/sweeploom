//! The file system the worker writes to and the paths of a job on a drive: the engine's
//! `StdFs` (B1) wrapped by `fs_win::WinFs` (B2) for `ReplaceFileW` and the real free space.

use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use sweeploom_drivesync::{StdFs, StripReport, StripScope, TargetFs, TargetFsKind};

use super::super::fs_win::WinFs;
use super::Target;

/// The file system every worker command uses.
pub(super) fn target_fs() -> Arc<dyn TargetFs> {
    Arc::new(WinFs::new(StdFs))
}

/// The engine's file system family for a name such as "exFAT".
pub(super) fn kind_of(name: &str) -> TargetFsKind {
    match name.to_ascii_uppercase().as_str() {
        "NTFS" => TargetFsKind::Ntfs,
        "EXFAT" => TargetFsKind::ExFat,
        "FAT32" | "FAT" => TargetFsKind::Fat32,
        _ => TargetFsKind::Other,
    }
}

/// Prune the archive of a drive: older than `keep_days`, but the newest five runs stay.
pub(super) fn clean(target: &Target, keep_days: u32) -> Result<usize, String> {
    let meta = Path::new(&target.guid).join(".sweeploom-sync");
    sweeploom_drivesync::prune_archive(&meta, &*target_fs(), keep_days, 5, SystemTime::now())
        .map_err(|error| error.to_string())
}

/// The vault file as a drive copy: the same bytes without the Windows Hello slots. Every run
/// sets this on its hooks, encrypted drive or not.
pub(in crate::drives) fn prepare_vault(bytes: &[u8]) -> Result<Vec<u8>, String> {
    sweeploom_vault::drive_copy(bytes).map_err(|error| error.to_string())
}

/// Rewrite the vault files a drive already holds that still carry Hello slots: the Vault job's
/// copies, the archive, and the whole sync folder (an older version copied vault files into job
/// folders byte for byte, also of jobs since deleted or renamed). The live vault folder of this
/// PC (`target.vault` names its file) is never touched. Every other folder with a vault file is
/// worked on only while the strip holds that folder's vault lock, taken as the vault takes it, so
/// no vault commit lands between its read and its rename; a folder whose lock is held elsewhere is
/// left for the next arrival. A folder whose vault files are all recorded clean takes no lock. A
/// lock file the strip created is removed when it can be; an empty `vault.slv.lock` may be left
/// behind after an interrupted strip, harmlessly (the vault treats an unheld lock file as free). Everything is walked on every call, names only; a vault file a
/// complete walk found clean is not read again while its size and mtime stay the same.
pub(in crate::drives) fn strip_copies(
    target: &Target,
    cancel: &AtomicBool,
) -> io::Result<StripReport> {
    let guid = Path::new(&target.guid);
    let folders: Vec<PathBuf> = sweeploom_drivesync::check_rel_dir(&target.root_dir)
        .map(|()| guid.join(&target.root_dir))
        .into_iter()
        .collect();
    let live = live_folders(target);
    let scope = StripScope {
        folders: &folders,
        live: &live,
        cancel,
    };
    let meta = guid.join(".sweeploom-sync");
    sweeploom_drivesync::strip_vault_copies(&meta, &scope, &*target_fs(), &prepare_vault)
}

/// The live vault folder as configured and, when it is on this drive, through the drive's GUID
/// path, which is how the strip walks it.
fn live_folders(target: &Target) -> Vec<PathBuf> {
    let Some(folder) = target.vault.as_deref().and_then(Path::parent) else {
        return Vec::new();
    };
    let mut out = vec![folder.to_path_buf()];
    let same = |guid: String| {
        guid.trim_end_matches('\\')
            .eq_ignore_ascii_case(target.guid.trim_end_matches('\\'))
    };
    if sweeploom_devices::guid_of(folder).is_ok_and(same) {
        let rest: PathBuf = folder
            .components()
            .skip_while(|c| matches!(c, Component::Prefix(_) | Component::RootDir))
            .collect();
        out.push(Path::new(&target.guid).join(rest));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_system_names_map_to_families() {
        assert_eq!(kind_of("exFAT"), TargetFsKind::ExFat);
        assert_eq!(kind_of("NTFS"), TargetFsKind::Ntfs);
        assert_eq!(kind_of("FAT32"), TargetFsKind::Fat32);
        assert_eq!(kind_of("ext4"), TargetFsKind::Other);
    }

    #[test]
    fn the_file_system_lists_a_folder_and_knows_its_free_space() {
        let dir = std::env::temp_dir().join(format!("sl-target-fs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), b"x").unwrap();
        let fs = target_fs();
        let names: Vec<String> = fs
            .read_dir(&dir)
            .unwrap()
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert_eq!(names, ["a.txt"]);
        let free = fs.free_space(&dir.join("not-made-yet")).unwrap();
        assert!(free > 0);
        if cfg!(windows) {
            assert!(free < u64::MAX, "the real number, not unknown");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
