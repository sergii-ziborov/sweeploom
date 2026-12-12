//! The file system the worker writes to and the paths of a job on a drive.
//!
//! **Interim:** `target_fs` is where the engine's `StdFs` (B1), wrapped by `fs_win` (B2) for
//! `ReplaceFileW`, plugs in. Until then every operation answers `Unsupported`, so nothing can be
//! written to a drive by accident.

use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use sweeploom_drivesync::{Entry, Meta, TargetFs, TargetFsKind, WriteSync};

use super::Target;

/// Refuses every operation.
struct UnwiredFs;

fn no<T>() -> io::Result<T> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "the drive file system is not wired in yet",
    ))
}

impl TargetFs for UnwiredFs {
    fn create_part(&self, _: &Path) -> io::Result<Box<dyn WriteSync>> {
        no()
    }
    fn rename(&self, _: &Path, _: &Path) -> io::Result<()> {
        no()
    }
    fn replace_with_backup(&self, _: &Path, _: &Path, _: &Path) -> io::Result<()> {
        no()
    }
    fn remove_file(&self, _: &Path) -> io::Result<()> {
        no()
    }
    fn create_dir_all(&self, _: &Path) -> io::Result<()> {
        no()
    }
    fn metadata(&self, _: &Path) -> io::Result<Meta> {
        no()
    }
    fn read_dir(&self, _: &Path) -> io::Result<Vec<Entry>> {
        no()
    }
    fn free_space(&self, _: &Path) -> io::Result<u64> {
        no()
    }
    fn set_mtime(&self, _: &Path, _: SystemTime) -> io::Result<()> {
        no()
    }
}

/// The file system every worker command uses.
pub(super) fn target_fs() -> Arc<dyn TargetFs> {
    Arc::new(UnwiredFs)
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
    fn the_interim_file_system_writes_nothing() {
        let fs = target_fs();
        let path = Path::new("x");
        assert_eq!(
            fs.create_dir_all(path).unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
        assert!(fs.create_part(path).is_err() && fs.remove_file(path).is_err());
    }
}
