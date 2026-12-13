//! The file system the worker writes to and the paths of a job on a drive: the engine's
//! `StdFs` (B1) wrapped by `fs_win::WinFs` (B2) for `ReplaceFileW` and the real free space.

use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use sweeploom_drivesync::{StdFs, TargetFs, TargetFsKind};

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
