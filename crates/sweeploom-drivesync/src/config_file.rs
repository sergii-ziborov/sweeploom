//! Reading and writing the settings files (B.3): versioned, atomic (temp, `sync_all`, rename), a
//! damaged or unknown-version file renamed to `*.bad`. A file that only fails validation is kept
//! as it is; its drives are reported and not run.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::SyncError;
use crate::config::{DriveSyncConfig, LocalConfig, VERSION};
use crate::config_check::{Problem, check_config};

/// Why `drive-sync.json` could not be used.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    /// Not valid JSON, or not the expected shape. Line and column only: no values.
    #[error("the drive sync settings are damaged (line {line}, column {column})")]
    Damaged {
        /// 1-based line.
        line: usize,
        /// 1-based column.
        column: usize,
    },
    /// Written by a newer SweepLoom.
    #[error("the drive sync settings have an unknown version ({0})")]
    Version(u32),
}

/// Parse `drive-sync.json` text.
pub fn parse_config(text: &str) -> Result<DriveSyncConfig, ConfigError> {
    #[derive(Deserialize)]
    struct Head {
        version: u32,
    }
    let damaged = |e: serde_json::Error| ConfigError::Damaged {
        line: e.line(),
        column: e.column(),
    };
    let head: Head = serde_json::from_str(text).map_err(damaged)?;
    if head.version != VERSION {
        return Err(ConfigError::Version(head.version));
    }
    serde_json::from_str(text).map_err(damaged)
}

/// What [`load_config`] found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedConfig {
    /// The settings (empty when the file was missing or damaged).
    pub config: DriveSyncConfig,
    /// Where a damaged file was moved (`drive-sync.json.bad`): show "Drive settings were damaged
    /// and reset".
    pub damaged: Option<PathBuf>,
    /// Validation problems; a drive with any is not run ("Fix the settings of this drive").
    pub problems: Vec<Problem>,
}

/// Load `drive-sync.json`. Missing → empty. Damaged or unknown version → renamed to `.bad`,
/// empty.
pub fn load_config(path: &Path) -> io::Result<LoadedConfig> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Ok(LoadedConfig {
                config: DriveSyncConfig::default(),
                damaged: None,
                problems: Vec::new(),
            });
        }
        Err(e) if e.kind() == io::ErrorKind::InvalidData => String::new(),
        Err(e) => return Err(e),
    };
    match parse_config(&text) {
        Ok(config) => {
            let problems = check_config(&config);
            Ok(LoadedConfig {
                config,
                damaged: None,
                problems,
            })
        }
        Err(_) => {
            let bad = bad_path(path);
            fs::rename(path, &bad)?;
            Ok(LoadedConfig {
                config: DriveSyncConfig::default(),
                damaged: Some(bad),
                problems: Vec::new(),
            })
        }
    }
}

/// `drive-sync.json` → `drive-sync.json.bad`.
#[must_use]
pub fn bad_path(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".bad");
    path.with_file_name(name)
}

/// Validate and save `drive-sync.json` atomically. Refuses settings with problems.
pub fn save_config(path: &Path, config: &DriveSyncConfig) -> Result<(), SyncError> {
    if let Some(p) = check_config(config).into_iter().next() {
        return Err(SyncError::InvalidConfig(p.text));
    }
    let text = serde_json::to_vec_pretty(config).map_err(|e| SyncError::Io(io::Error::other(e)))?;
    write_atomic(path, &text)?;
    Ok(())
}

/// Load `drive-sync.local.json`; missing or unreadable → empty (losing it only costs a
/// re-identification).
#[must_use]
pub fn load_local(path: &Path) -> LocalConfig {
    let parsed = fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice::<LocalConfig>(&b).ok());
    match parsed {
        Some(local) if local.version == VERSION => local,
        _ => LocalConfig {
            version: VERSION,
            ..LocalConfig::default()
        },
    }
}

/// Save `drive-sync.local.json` atomically.
pub fn save_local(path: &Path, local: &LocalConfig) -> io::Result<()> {
    write_atomic(
        path,
        &serde_json::to_vec_pretty(local).map_err(io::Error::other)?,
    )
}

/// Temp file next to `path`, `sync_all`, rename over `path`.
fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".tmp");
    let tmp = path.with_file_name(name);
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir)?;
    }
    let mut f = File::create(&tmp)?;
    let wrote = f.write_all(bytes).and_then(|()| f.sync_all());
    drop(f);
    if let Err(e) = wrote.and_then(|()| fs::rename(&tmp, path)) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}
