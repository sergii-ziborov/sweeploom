//! Reading the source side. Real: `std`; tests swap in doubles (cloud attributes, a vault file
//! that changes after the first read).

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::fs::{Meta, meta_of};

/// What one source entry is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    File,
    Dir,
    /// A symlink or junction (a name-surrogate reparse point); never followed.
    Link,
}

/// One entry of a source folder listing.
#[derive(Clone, Debug)]
pub(crate) struct SrcEntry {
    /// The name, or `None` when it is not valid Unicode.
    pub name: Option<String>,
    /// The name for reports (lossy).
    pub shown: String,
    pub kind: Kind,
    pub size: u64,
    pub mtime: std::time::SystemTime,
    /// A cloud placeholder whose data is not on this PC.
    pub cloud: bool,
}

/// Source file system operations. Paths are absolute.
pub(crate) trait SourceFs: Sync {
    /// List one folder.
    fn list(&self, dir: &Path) -> io::Result<Vec<SrcEntry>>;
    /// Metadata, never following a symlink.
    fn stat(&self, path: &Path) -> io::Result<Meta>;
    /// Open a file for reading.
    fn open(&self, path: &Path) -> io::Result<Box<dyn Read + Send>>;
    /// The canonical form of a path (for containment checks); the path itself when that fails.
    fn canonical(&self, path: &Path) -> PathBuf;

    /// Read a whole file once.
    fn read_all(&self, path: &Path) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        self.open(path)?.read_to_end(&mut out)?;
        Ok(out)
    }
}

/// The real source through `std`.
pub(crate) struct RealSource;

impl SourceFs for RealSource {
    fn list(&self, dir: &Path) -> io::Result<Vec<SrcEntry>> {
        let mut out = Vec::new();
        for item in fs::read_dir(dir)? {
            let item = item?;
            let md = item.metadata()?;
            let os = item.file_name();
            let kind = if md.file_type().is_symlink() {
                Kind::Link
            } else if md.is_dir() {
                Kind::Dir
            } else {
                Kind::File
            };
            out.push(SrcEntry {
                name: os.to_str().map(str::to_owned),
                shown: os.to_string_lossy().into_owned(),
                kind,
                size: if kind == Kind::File { md.len() } else { 0 },
                mtime: md.modified().unwrap_or(UNIX_EPOCH),
                cloud: is_cloud(&md),
            });
        }
        out.sort_by(|a, b| a.shown.cmp(&b.shown));
        Ok(out)
    }

    fn stat(&self, path: &Path) -> io::Result<Meta> {
        Ok(meta_of(&fs::symlink_metadata(path)?))
    }

    fn open(&self, path: &Path) -> io::Result<Box<dyn Read + Send>> {
        Ok(Box::new(File::open(path)?))
    }

    fn canonical(&self, path: &Path) -> PathBuf {
        fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    }
}

/// `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS`, `…_RECALL_ON_OPEN` or `…_OFFLINE` (B.4.1).
#[cfg(windows)]
fn is_cloud(md: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    cloud_bits(md.file_attributes())
}

#[cfg(not(windows))]
fn is_cloud(_md: &fs::Metadata) -> bool {
    false
}

/// True when the attribute bits mark a file whose data is not on this PC.
#[cfg(any(windows, test))]
pub(crate) fn cloud_bits(attrs: u32) -> bool {
    const OFFLINE: u32 = 0x0000_1000;
    const RECALL_ON_OPEN: u32 = 0x0004_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
    attrs & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_attribute_bits() {
        assert!(cloud_bits(0x0040_0000));
        assert!(cloud_bits(0x0004_0000 | 0x20));
        assert!(cloud_bits(0x1000));
        assert!(!cloud_bits(0x20 | 0x400));
    }

    #[test]
    fn real_source_lists_kinds() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("b.txt"), b"12").unwrap();
        fs::create_dir(dir.path().join("a")).unwrap();
        let list = RealSource.list(dir.path()).unwrap();
        let kinds: Vec<(String, Kind, u64)> = list
            .iter()
            .map(|e| (e.shown.clone(), e.kind, e.size))
            .collect();
        assert_eq!(
            kinds,
            [("a".into(), Kind::Dir, 0), ("b.txt".into(), Kind::File, 2)]
        );
        assert!(list.iter().all(|e| !e.cloud && e.name.is_some()));
        assert_eq!(
            RealSource.read_all(&dir.path().join("b.txt")).unwrap(),
            b"12"
        );
    }
}
