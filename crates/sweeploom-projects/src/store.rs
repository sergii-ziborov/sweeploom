//! `projects.json`: versioned, written atomically, kept in the per-PC local directory.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::model::{Registry, VERSION};

/// The registry file name.
pub const FILE: &str = "projects.json";
/// Extra reads when the file is held by another program.
const RETRIES: u32 = 2;
const RETRY_AFTER: Duration = Duration::from_millis(200);

/// Why [`load`] returned an empty registry for an existing file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadNote {
    /// The file was corrupt or of another version; it was renamed to `projects.json.bad`.
    Bad,
    /// The file exists but could not be read (another program holds it). The caller must not
    /// save, so the real file is never replaced by an empty registry.
    Locked,
}

/// The result of [`load`].
#[derive(Clone, Debug, PartialEq)]
pub struct Loaded {
    /// The registry (empty when the file is missing, bad or locked).
    pub registry: Registry,
    /// Set when an existing file could not be used.
    pub note: Option<LoadNote>,
}

/// The per-PC directory for the registry: `%LOCALAPPDATA%\sweeploom` on Windows (machine paths
/// must not roam to another PC, where every project would look Missing), `app_data` elsewhere.
#[must_use]
pub fn local_dir(app_data: &Path) -> PathBuf {
    let local = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        None
    };
    local_dir_from(app_data, local.as_deref())
}

/// [`local_dir`] with the local application-data directory given (`None` keeps `app_data`).
#[must_use]
pub fn local_dir_from(app_data: &Path, local_app_data: Option<&Path>) -> PathBuf {
    match local_app_data {
        Some(local) if !local.as_os_str().is_empty() => local.join("sweeploom"),
        _ => app_data.to_path_buf(),
    }
}

fn read_retrying(path: &Path) -> io::Result<Vec<u8>> {
    let mut read = std::fs::read(path);
    for _ in 0..RETRIES {
        if read
            .as_ref()
            .err()
            .is_none_or(|e| e.kind() == io::ErrorKind::NotFound)
        {
            break;
        }
        std::thread::sleep(RETRY_AFTER);
        read = std::fs::read(path);
    }
    read
}

/// Load `dir/projects.json`. A missing file is an empty registry. A corrupt or other-version
/// file is renamed to `projects.json.bad` ([`LoadNote::Bad`]); an unreadable one gives
/// [`LoadNote::Locked`].
#[must_use]
pub fn load(dir: &Path) -> Loaded {
    let path = dir.join(FILE);
    let bytes = match read_retrying(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return loaded(None),
        Err(_) => return loaded(Some(LoadNote::Locked)),
    };
    match serde_json::from_slice::<Registry>(&bytes) {
        Ok(registry) if registry.version == VERSION => Loaded {
            registry,
            note: None,
        },
        _ => {
            let bad = dir.join(format!("{FILE}.bad"));
            let _ = std::fs::remove_file(&bad);
            let _ = std::fs::rename(&path, &bad);
            loaded(Some(LoadNote::Bad))
        }
    }
}

fn loaded(note: Option<LoadNote>) -> Loaded {
    Loaded {
        registry: Registry::default(),
        note,
    }
}

/// Write `dir/projects.json` atomically: a temp file, flushed to disk, then a rename.
pub fn save(dir: &Path, reg: &Registry) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut reg_bytes = serde_json::to_vec(reg).map_err(io::Error::other)?;
    reg_bytes.push(b'\n');
    let tmp = dir.join(format!("{FILE}.tmp"));
    {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(&reg_bytes)?;
        file.sync_all()?;
    }
    std::fs::rename(&tmp, dir.join(FILE))
}
