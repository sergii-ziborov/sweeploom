//! Opening one lockfile: only a name from the allow-list, only a regular file
//! that is not a link, not cloud-only, and not too large.

use std::fs::{File, Metadata};
use std::io::Read;
use std::path::Path;

pub(super) const MAX_FILE_BYTES: u64 = 12 * 1024 * 1024;

/// Windows file attributes of a file whose contents are not on this disk:
/// RECALL_ON_DATA_ACCESS, RECALL_ON_OPEN and OFFLINE. Reading one would make
/// OneDrive (or another sync client) download it.
#[cfg(any(windows, test))]
const CLOUD_ONLY: u32 = 0x0040_0000 | 0x0004_0000 | 0x0000_1000;

pub(super) enum Opened {
    Missing,
    /// The name is not on the allow-list, so nothing was opened.
    Refused,
    Skipped(String),
    Text(String),
}

/// True when the attribute bits say the file or folder is a cloud placeholder.
#[cfg(any(windows, test))]
pub(super) fn cloud_only(attributes: u32) -> bool {
    attributes & CLOUD_ONLY != 0
}

/// True for a file or folder that is only a cloud placeholder. Always false
/// where the platform has no such attribute.
pub(super) fn is_placeholder(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        cloud_only(metadata.file_attributes())
    }
    #[cfg(not(windows))]
    {
        let _ = metadata;
        false
    }
}

/// Open `dir/name` when `name` is on the allow-list. Never follows a link.
/// `label` is how notes name the file: its path relative to the project.
pub(super) fn open(dir: &Path, name: &str, label: &str) -> Opened {
    if !super::is_listed(name) {
        return Opened::Refused;
    }
    let path = dir.join(name);
    let metadata = match std::fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Opened::Missing,
        Err(error) => return Opened::Skipped(format!("{label} was not read: {error}.")),
    };
    if metadata.file_type().is_symlink() {
        return Opened::Skipped(format!("{label} is a symbolic link and was not followed."));
    }
    if !metadata.is_file() {
        return Opened::Skipped(format!("{label} is not a regular file and was not read."));
    }
    if is_placeholder(&metadata) {
        return Opened::Skipped(format!(
            "{label} is a cloud-only file and was not downloaded."
        ));
    }
    if metadata.len() > MAX_FILE_BYTES {
        return Opened::Skipped(format!("{label} is larger than 12 MiB and was not read."));
    }
    let mut text = String::new();
    let read =
        File::open(&path).and_then(|file| file.take(MAX_FILE_BYTES + 1).read_to_string(&mut text));
    match read {
        Err(error) => Opened::Skipped(format!("{label} was not read: {error}.")),
        Ok(_) if text.len() as u64 > MAX_FILE_BYTES => {
            Opened::Skipped(format!("{label} is larger than 12 MiB and was not read."))
        }
        Ok(_) => Opened::Text(text),
    }
}
