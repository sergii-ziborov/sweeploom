//! Per-entry metadata helpers for the inventory walk.

use std::fs::DirEntry;
use std::time::SystemTime;

/// One entry's worth of file facts.
pub(super) struct FileMeta {
    pub bytes: u64,
    pub allocated: Option<u64>,
    pub mtime: Option<SystemTime>,
}

/// Size, allocated blocks and mtime of a listed file, without following links.
///
/// On Windows the facts come from the directory listing itself (`FindNextFileW` data), so a
/// file costs no extra system call and is never opened. That is most of a scan's time on a
/// large NTFS volume. NTFS can report a stale size in the listing for a file another program
/// is writing right now; the next scan sees the final size. On Unix this is one `lstat`.
pub(super) fn file_meta(entry: &DirEntry) -> Option<FileMeta> {
    let meta = entry.metadata().ok()?;
    #[cfg(unix)]
    let allocated = {
        use std::os::unix::fs::MetadataExt;
        Some(meta.blocks().saturating_mul(512))
    };
    #[cfg(not(unix))]
    let allocated = None;
    Some(FileMeta {
        bytes: meta.len(),
        allocated,
        mtime: meta.modified().ok(),
    })
}
