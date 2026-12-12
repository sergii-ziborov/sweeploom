//! The real `Backend`: `sweeploom_devices` on Windows, a 5-second mount poll elsewhere.

use std::collections::BTreeMap;
use std::io;
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crossbeam_channel::{Sender, bounded};
use sweeploom_devices::{DeviceEvent, Ident, Watcher};

use super::guard::Backend;

/// The marker file the first setup writes to a drive: `.sweeploom-sync\drive.json`. It is
/// joined in two steps, because `\\?\Volume{..}\` paths do not accept `/`.
const META_DIR: &str = ".sweeploom-sync";
const MARKER_FILE: &str = "drive.json";
/// macOS and Linux have no device events: poll this often, only while a drive wants auto-start.
const POLL: Duration = Duration::from_secs(5);

pub(crate) type Sink = Box<dyn Fn(DeviceEvent) + Send + Sync>;

type Mounts = Arc<Mutex<BTreeMap<String, Ident>>>;

/// The marker id (lower case, hyphenated) stored on the volume rooted at `root`, if any.
pub(crate) fn read_marker(root: &str) -> Option<String> {
    let path = Path::new(root).join(META_DIR).join(MARKER_FILE);
    let mut text = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(4096)
        .read_to_string(&mut text)
        .ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    Some(value.get("marker")?.as_str()?.to_ascii_lowercase())
}

/// Deletes the vault session files of this user (Layout::clear_session). Called on the guard
/// thread, so a blocked UI cannot delay it.
pub(crate) fn clear_vault_session() -> super::guard::SessionClear {
    Box::new(|| {
        sweeploom_vault::Layout::current()
            .clear_session()
            .map_err(io::Error::other)
    })
}

/// Device events and volume reads from the operating system.
pub(crate) struct SysBackend {
    #[cfg_attr(not(windows), allow(dead_code))]
    watcher: Option<Watcher>,
    mounts: Mounts,
    stop: Option<Sender<()>>,
    poller: Option<std::thread::JoinHandle<()>>,
}

impl SysBackend {
    /// Start listening. Windows: the hidden window. Elsewhere: the mount poll.
    pub(crate) fn start(sink: Sink) -> io::Result<Self> {
        let mounts = Mounts::default();
        if cfg!(windows) {
            return Ok(Self {
                watcher: Some(Watcher::start(sink)?),
                mounts,
                stop: None,
                poller: None,
            });
        }
        refresh(&mounts);
        let (stop, stopped) = bounded::<()>(1);
        let seen = Arc::clone(&mounts);
        let poller = std::thread::Builder::new()
            .name("sweeploom-mount-poll".to_owned())
            .spawn(move || {
                while stopped.recv_timeout(POLL).is_err_and(|e| e.is_timeout()) {
                    for event in refresh(&seen) {
                        sink(event);
                    }
                }
            })?;
        Ok(Self {
            watcher: None,
            mounts,
            stop: Some(stop),
            poller: Some(poller),
        })
    }
}

/// Poll the mounts, store them, and name what appeared and what went.
fn refresh(mounts: &Mounts) -> Vec<DeviceEvent> {
    let now: BTreeMap<String, Ident> = sweeploom_devices::poll_mounts()
        .unwrap_or_default()
        .into_iter()
        .map(|ident| (ident.guid_path.clone(), ident))
        .collect();
    let mut held = mounts.lock().unwrap_or_else(PoisonError::into_inner);
    let mut events: Vec<DeviceEvent> = held
        .keys()
        .filter(|guid| !now.contains_key(*guid))
        .map(|guid| DeviceEvent::Removed(guid.clone()))
        .collect();
    events.extend(
        now.keys()
            .filter(|guid| !held.contains_key(*guid))
            .map(|guid| DeviceEvent::Arrived(guid.clone())),
    );
    *held = now;
    events
}

impl Drop for SysBackend {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(poller) = self.poller.take() {
            let _ = poller.join();
        }
    }
}

impl Backend for SysBackend {
    fn identify(&self, guid: &str) -> io::Result<Ident> {
        if cfg!(windows) {
            return sweeploom_devices::identify(guid);
        }
        let held = self.mounts.lock().unwrap_or_else(PoisonError::into_inner);
        held.get(guid)
            .cloned()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no such mount"))
    }

    fn marker(&self, guid: &str) -> Option<String> {
        read_marker(guid)
    }

    fn present(&self) -> Vec<String> {
        if cfg!(windows) {
            return sweeploom_devices::present_volumes().unwrap_or_default();
        }
        let held = self.mounts.lock().unwrap_or_else(PoisonError::into_inner);
        held.keys().cloned().collect()
    }

    fn guid_of(&self, path: &Path) -> Option<String> {
        if cfg!(windows) {
            return sweeploom_devices::guid_of(path).ok();
        }
        let held = self.mounts.lock().unwrap_or_else(PoisonError::into_inner);
        held.keys()
            .filter(|mount| path.starts_with(mount))
            .max_by_key(|mount| mount.len())
            .cloned()
    }

    fn watch_handles(&self, guids: Vec<String>) {
        if let Some(watcher) = &self.watcher {
            watcher.watch_handles(guids);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marker_file_is_read_lower_cased_and_bad_files_give_none() {
        let dir = std::env::temp_dir().join(format!("sl-marker-{}", std::process::id()));
        let meta = dir.join(".sweeploom-sync");
        std::fs::create_dir_all(&meta).unwrap();
        let root = dir.to_string_lossy().into_owned();
        assert_eq!(read_marker(&root), None, "no file yet");
        std::fs::write(
            meta.join("drive.json"),
            r#"{"version":1,"marker":"5F2C41D0-7A6B-4E81-9A3D-0123456789AB","label":"X"}"#,
        )
        .unwrap();
        assert_eq!(
            read_marker(&root).as_deref(),
            Some("5f2c41d0-7a6b-4e81-9a3d-0123456789ab")
        );
        std::fs::write(meta.join("drive.json"), "not json").unwrap();
        assert_eq!(read_marker(&root), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
