//! Loading and saving `watch.json`: atomic writes, debounced, off the UI thread.

use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::{StoredFile, VERSION};

/// Saves at most this often while dirty.
const DEBOUNCE: Duration = Duration::from_secs(30);
/// Shown on Rules after a corrupt file was set aside.
pub(crate) const BAD_NOTE: &str =
    "watch.json could not be read; it was renamed to watch.json.bad and Watch started empty";

/// Read the file. A corrupt or unknown-version file is renamed to
/// `watch.json.bad` and an empty state is returned with a note.
pub(crate) fn load(path: &Path) -> (StoredFile, Option<&'static str>) {
    let Ok(bytes) = std::fs::read(path) else {
        return (StoredFile::default(), None);
    };
    match serde_json::from_slice::<StoredFile>(&bytes) {
        Ok(file) if file.version == VERSION => (file, None),
        _ => {
            let _ = std::fs::rename(path, path.with_extension("json.bad"));
            (StoredFile::default(), Some(BAD_NOTE))
        }
    }
}

/// Write `bytes` to `path` atomically: a temp file, then a rename.
fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// The save side.
pub(crate) struct Store {
    path: PathBuf,
    last: Option<Instant>,
    writer: Option<JoinHandle<()>>,
}

impl Store {
    /// Saves go to `path`.
    pub(crate) fn new(path: PathBuf) -> Self {
        Self {
            path,
            last: None,
            writer: None,
        }
    }

    /// A debounced save is due.
    pub(crate) fn due(&self, now: Instant) -> bool {
        self.last
            .is_none_or(|last| now.duration_since(last) >= DEBOUNCE)
            && self.writer.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Serialize and write on a "sweeploom-watch-save" thread.
    pub(crate) fn save_async(&mut self, file: StoredFile, now: Instant) {
        self.last = Some(now);
        let path = self.path.clone();
        self.writer = std::thread::Builder::new()
            .name("sweeploom-watch-save".to_owned())
            .spawn(move || {
                if let Ok(bytes) = serde_json::to_vec(&file) {
                    let _ = write(&path, &bytes);
                }
            })
            .ok();
    }

    /// Write now, on this thread, after any pending write.
    pub(crate) fn save_now(&mut self, file: &StoredFile) {
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
        if let Ok(bytes) = serde_json::to_vec(file) {
            let _ = write(&self.path, &bytes);
            self.last = Some(Instant::now());
        }
    }
}
