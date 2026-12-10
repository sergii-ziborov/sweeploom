//! Bounded directory sizing. Does not follow symlinks.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use sweeploom_core::SizeMeasurement;

const MAX_FILES: u32 = 12_000;

/// Entries [`newest_mtime`] looks at before it gives up proving a folder quiet.
pub(crate) const MAX_QUIET_ENTRIES: usize = 400_000;

/// Sum of `metadata.len()` under `root`. Stops after 12_000 files.
#[must_use]
pub fn dir_logical_bytes(root: &Path) -> u64 {
    dir_size(root).bytes
}

/// Logical size with coverage. A cap or read error is never reported as Exact.
#[must_use]
pub fn dir_size(root: &Path) -> SizeMeasurement {
    dir_extent(root).size
}

/// Size plus the newest write seen while measuring.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Extent {
    /// Logical size with coverage.
    pub size: SizeMeasurement,
    /// Newest file or folder modification time seen. Folders are read
    /// shallow-first, so a capped walk still sees the top of the tree.
    pub newest: Option<SystemTime>,
}

/// [`dir_size`] that also reports the newest modification time it passed.
pub(crate) fn dir_extent(root: &Path) -> Extent {
    let mut walk = Walk::default();
    let mut queue = VecDeque::from([root.to_path_buf()]);
    let mut complete = true;
    while let Some(dir) = queue.pop_front() {
        if walk.files >= MAX_FILES {
            complete = false;
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            walk.errors = walk.errors.saturating_add(1);
            complete = false;
            continue;
        };
        for entry in entries {
            let Ok(entry) = entry else {
                walk.errors = walk.errors.saturating_add(1);
                complete = false;
                continue;
            };
            walk.visit(&mut queue, &entry.path());
            if walk.files >= MAX_FILES {
                complete = false;
                break;
            }
        }
    }
    let size = if complete && walk.errors == 0 {
        SizeMeasurement::exact(walk.total, walk.files)
    } else {
        SizeMeasurement::lower_bound(walk.total, walk.files, walk.errors)
    };
    Extent {
        size,
        newest: walk.newest,
    }
}

#[derive(Default)]
struct Walk {
    total: u64,
    files: u32,
    errors: u32,
    newest: Option<SystemTime>,
}

impl Walk {
    fn visit(&mut self, queue: &mut VecDeque<PathBuf>, path: &Path) {
        let Ok(meta) = fs::symlink_metadata(path) else {
            self.errors = self.errors.saturating_add(1);
            return;
        };
        if meta.file_type().is_symlink() {
            return;
        }
        if let Ok(modified) = meta.modified() {
            self.newest = self.newest.max(Some(modified));
        }
        if meta.is_dir() {
            queue.push_back(path.to_path_buf());
        } else {
            self.total = self.total.saturating_add(meta.len());
            self.files = self.files.saturating_add(1);
        }
    }
}

/// Newest modification time under `root` and whether every entry was read.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Newest {
    /// Newest time seen, `None` for an empty or unreadable folder.
    pub at: Option<SystemTime>,
    /// False when a read error or the entry cap left part of the tree unseen.
    pub complete: bool,
}

/// Newest write under `root`, stopping early once something at or after `since` is found.
///
/// Symlinks are not followed. A folder with more than [`MAX_QUIET_ENTRIES`]
/// entries comes back incomplete rather than being called quiet.
pub(crate) fn newest_mtime(root: &Path, since: Option<SystemTime>) -> Newest {
    let mut newest = fs::metadata(root)
        .ok()
        .and_then(|meta| meta.modified().ok());
    let mut complete = newest.is_some();
    let mut seen = 0_usize;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            complete = false;
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > MAX_QUIET_ENTRIES {
                return Newest {
                    at: newest,
                    complete: false,
                };
            }
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                complete = false;
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if let Ok(modified) = meta.modified() {
                newest = newest.max(Some(modified));
            }
            if since.is_some_and(|limit| newest >= Some(limit)) {
                return Newest {
                    at: newest,
                    complete,
                };
            }
            if meta.is_dir() {
                stack.push(path);
            }
        }
    }
    Newest {
        at: newest,
        complete,
    }
}

/// Directory or file mtime. `None` when the path cannot be read.
#[must_use]
pub fn path_mtime(path: &Path) -> Option<SystemTime> {
    fs::metadata(path)
        .ok()
        .and_then(|meta| meta.modified().ok())
}
