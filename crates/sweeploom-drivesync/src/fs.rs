//! The file system the engine writes to. Real: `StdFs` (package B1); tests: a flaky double.

use std::io::{self, Write};
use std::path::Path;
use std::time::SystemTime;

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
    /// Metadata of one path.
    fn metadata(&self, path: &Path) -> io::Result<Meta>;
    /// List one folder.
    fn read_dir(&self, path: &Path) -> io::Result<Vec<Entry>>;
    /// Free bytes on the volume that holds `path`.
    fn free_space(&self, path: &Path) -> io::Result<u64>;
    /// Set a file's modification time.
    fn set_mtime(&self, path: &Path, mtime: SystemTime) -> io::Result<()>;
}
