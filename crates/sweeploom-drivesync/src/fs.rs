//! The file system the engine writes to. Real: [`StdFs`]; tests: a flaky double.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// File or folder metadata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Meta {
    /// A folder.
    pub is_dir: bool,
    /// Size in bytes.
    pub size: u64,
    /// Modification time.
    pub mtime: SystemTime,
}

/// One entry of a folder listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// File or folder name.
    pub name: String,
    /// Its metadata.
    pub meta: Meta,
}

/// A writable file that can be flushed to the device.
pub trait WriteSync: Write {
    /// Flush data and metadata to the device.
    fn sync_all(&mut self) -> io::Result<()>;
}

/// Target file system operations. Every path is already pinned to one volume.
///
/// The methods with a default body (reading, appending, removing an empty folder) use `std`
/// directly; a test double overrides them to inject failures.
pub trait TargetFs: Send + Sync {
    /// Create (or truncate) a `.sweeploom-part` file.
    fn create_part(&self, path: &Path) -> io::Result<Box<dyn WriteSync>>;
    /// Rename within the volume.
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    /// Put `part` in place of `final_` and move the old `final_` to `backup`, as one step.
    fn replace_with_backup(&self, final_: &Path, part: &Path, backup: &Path) -> io::Result<()>;
    /// Delete one file.
    fn remove_file(&self, path: &Path) -> io::Result<()>;
    /// Create a folder and its parents.
    fn create_dir_all(&self, path: &Path) -> io::Result<()>;
    /// Metadata of one path. Never follows a symlink.
    fn metadata(&self, path: &Path) -> io::Result<Meta>;
    /// List one folder. Symlinks and junctions are left out.
    fn read_dir(&self, path: &Path) -> io::Result<Vec<Entry>>;
    /// Free bytes on the volume that holds `path`.
    fn free_space(&self, path: &Path) -> io::Result<u64>;
    /// Set a file's modification time.
    fn set_mtime(&self, path: &Path, mtime: SystemTime) -> io::Result<()>;

    /// Open a file on the target for reading (verify read-back, hashes, manifests).
    fn open_read(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
        Ok(Box::new(File::open(path)?))
    }
    /// Read a whole (small) file.
    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        self.open_read(path)?.read_to_end(&mut out)?;
        Ok(out)
    }
    /// Open a file for appending, creating it if needed (the run journal).
    fn open_append(&self, path: &Path) -> io::Result<Box<dyn WriteSync>> {
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        Ok(Box::new(file))
    }
    /// Remove an empty folder (archive pruning).
    fn remove_dir(&self, path: &Path) -> io::Result<()> {
        fs::remove_dir(path)
    }
}

impl WriteSync for File {
    fn sync_all(&mut self) -> io::Result<()> {
        File::sync_all(self)
    }
}

/// The real file system through `std`, no FFI.
///
/// - `replace_with_backup` is the two-rename fallback (old final to the backup, then the part file
///   to the final name); the plan's recovery rule covers a yank between the two. The GUI wraps
///   `StdFs` and overrides it with `ReplaceFileW` on Windows.
/// - `free_space` answers `u64::MAX` ("unknown"): `std` has no free-space call, so the GUI wrapper
///   supplies the real number.
#[derive(Clone, Copy, Debug, Default)]
pub struct StdFs;

impl TargetFs for StdFs {
    fn create_part(&self, path: &Path) -> io::Result<Box<dyn WriteSync>> {
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)?;
        Ok(Box::new(file))
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::rename(from, to)
    }

    fn replace_with_backup(&self, final_: &Path, part: &Path, backup: &Path) -> io::Result<()> {
        fs::rename(final_, backup)?;
        fs::rename(part, final_)
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        fs::remove_file(path)
    }

    fn create_dir_all(&self, path: &Path) -> io::Result<()> {
        fs::create_dir_all(path)
    }

    fn metadata(&self, path: &Path) -> io::Result<Meta> {
        Ok(meta_of(&fs::symlink_metadata(path)?))
    }

    fn read_dir(&self, path: &Path) -> io::Result<Vec<Entry>> {
        let mut out = Vec::new();
        for item in fs::read_dir(path)? {
            let item = item?;
            let md = item.metadata()?;
            if md.file_type().is_symlink() {
                continue;
            }
            let Ok(name) = item.file_name().into_string() else {
                continue;
            };
            out.push(Entry {
                name,
                meta: meta_of(&md),
            });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    fn free_space(&self, _path: &Path) -> io::Result<u64> {
        Ok(u64::MAX)
    }

    fn set_mtime(&self, path: &Path, mtime: SystemTime) -> io::Result<()> {
        OpenOptions::new()
            .write(true)
            .open(path)?
            .set_modified(mtime)
    }
}

/// [`Meta`] of `std` metadata (a missing mtime reads as the epoch).
pub(crate) fn meta_of(md: &fs::Metadata) -> Meta {
    Meta {
        is_dir: md.is_dir(),
        size: if md.is_dir() { 0 } else { md.len() },
        mtime: md.modified().unwrap_or(UNIX_EPOCH),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn std_fs_writes_renames_and_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        let fs = StdFs;
        let part = dir.path().join(".a.sweeploom-part");
        let mut w = fs.create_part(&part).unwrap();
        w.write_all(b"hello").unwrap();
        w.sync_all().unwrap();
        drop(w);
        let when = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        fs.set_mtime(&part, when).unwrap();
        let final_ = dir.path().join("a");
        std::fs::write(&final_, b"old").unwrap();
        let backup = dir.path().join("a.old");
        fs.replace_with_backup(&final_, &part, &backup).unwrap();
        assert_eq!(fs.read(&final_).unwrap(), b"hello");
        assert_eq!(fs.read(&backup).unwrap(), b"old");
        let meta = fs.metadata(&final_).unwrap();
        assert_eq!((meta.size, meta.mtime, meta.is_dir), (5, when, false));
        let mut j = fs.open_append(&dir.path().join("j")).unwrap();
        j.write_all(b"1\n").unwrap();
        drop(j);
        let mut j = fs.open_append(&dir.path().join("j")).unwrap();
        j.write_all(b"2\n").unwrap();
        drop(j);
        assert_eq!(fs.read(&dir.path().join("j")).unwrap(), b"1\n2\n");
        let names: Vec<String> = fs
            .read_dir(dir.path())
            .unwrap()
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert_eq!(names, ["a", "a.old", "j"]);
        assert_eq!(fs.free_space(dir.path()).unwrap(), u64::MAX);
        std::fs::create_dir(dir.path().join("empty")).unwrap();
        fs.remove_dir(&dir.path().join("empty")).unwrap();
    }
}
