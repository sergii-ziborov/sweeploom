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

/// Shown on Rules when the file exists but could not be read (a virus scan,
/// a backup tool or a sync client holds it). Nothing is saved then, so the
/// real file is never replaced by an empty state.
pub(crate) const LOCKED_NOTE: &str =
    "watch.json could not be opened (another program may hold it); Watch runs without saving";
/// Extra reads when the file is held.
const RETRIES: u32 = 2;
const RETRY_AFTER: Duration = Duration::from_millis(200);

fn read_retrying(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut read = std::fs::read(path);
    for _ in 0..RETRIES {
        if read
            .as_ref()
            .err()
            .is_none_or(|e| e.kind() == std::io::ErrorKind::NotFound)
        {
            break;
        }
        std::thread::sleep(RETRY_AFTER);
        read = std::fs::read(path);
    }
    read
}

/// Read the file. A missing file is an empty state. A file that cannot be read
/// gives an empty state with [`LOCKED_NOTE`]; the caller must not save over it.
/// A corrupt or unknown-version file is renamed to `watch.json.bad` and an
/// empty state is returned with a note.
pub(crate) fn load(path: &Path) -> (StoredFile, Option<&'static str>) {
    let bytes = match read_retrying(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return (StoredFile::default(), None);
        }
        Err(_) => return (StoredFile::default(), Some(LOCKED_NOTE)),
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
