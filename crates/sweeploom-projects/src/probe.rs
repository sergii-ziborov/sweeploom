//! The I/O [`crate::observe`] needs, behind a trait so the state machine is tested without disks.

use std::io;
use std::path::{Path, PathBuf};

use crate::identity::Identity;
use crate::observation::VolumeHint;

/// Whether a stored volume is mounted where it was registered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VolumeState {
    /// The same volume is mounted at the stored mount root.
    Mounted,
    /// Nothing, or another volume, is mounted there.
    Absent,
    /// Cannot tell now (a probe timed out); the project is left as it is.
    Unknown,
}

/// File-system questions asked by [`crate::observe`] and [`crate::enrich`].
pub trait Probe {
    /// Whether `path` exists, without following a final symlink. `Err` means it could not be
    /// checked (access denied, I/O error).
    fn exists(&self, path: &Path) -> io::Result<bool>;

    /// Whether the existing directory `path` still holds a project marker. `Err` means its
    /// listing could not be read.
    fn is_project(&self, path: &Path) -> io::Result<bool>;

    /// The volume holding the existing path `existing`, or `None` when unknown.
    fn volume_of(&self, existing: &Path) -> Option<VolumeHint>;

    /// Whether the volume `hint` is mounted at its stored mount root. Callers that pre-probe
    /// volumes on a timed thread (offline network shares) override this so that no project
    /// path on an absent volume is ever touched.
    fn volume_state(&self, hint: &VolumeHint) -> VolumeState {
        match self.exists(&hint.mount_root) {
            Ok(true) => {}
            Ok(false) => return VolumeState::Absent,
            Err(_) => return VolumeState::Unknown,
        }
        match self.volume_of(&hint.mount_root) {
            Some(now) if now.same_volume(hint) => VolumeState::Mounted,
            Some(_) => VolumeState::Absent,
            None => VolumeState::Unknown,
        }
    }

    /// The identity of the git root at `path`.
    fn identity(&self, path: &Path) -> Identity {
        crate::identity_git::read_identity(path)
    }
}

/// The nearest existing ancestor of `path` (excluding `path`), or `None` when an ancestor could
/// not be checked or none exists.
pub(crate) fn nearest_existing(probe: &dyn Probe, path: &Path) -> Option<PathBuf> {
    let mut current = path.parent();
    while let Some(dir) = current {
        if dir.as_os_str().is_empty() {
            return None;
        }
        match probe.exists(dir) {
            Ok(true) => return Some(dir.to_path_buf()),
            Ok(false) => current = dir.parent(),
            Err(_) => return None,
        }
    }
    None
}

/// The real file system. Volume facts come from a caller-supplied function (the GUI passes one
/// built on its drive module); without one every volume is unknown.
#[derive(Clone, Copy, Debug)]
pub struct FsProbe {
    volume: Option<fn(&Path) -> Option<VolumeHint>>,
}

impl FsProbe {
    /// Probe with `volume` answering "which volume holds this existing path".
    #[must_use]
    pub fn new(volume: fn(&Path) -> Option<VolumeHint>) -> Self {
        Self {
            volume: Some(volume),
        }
    }

    /// Probe without volume facts.
    #[must_use]
    pub fn without_volumes() -> Self {
        Self { volume: None }
    }
}

impl Probe for FsProbe {
    fn exists(&self, path: &Path) -> io::Result<bool> {
        match std::fs::symlink_metadata(path) {
            Ok(_) => Ok(true),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }

    fn is_project(&self, path: &Path) -> io::Result<bool> {
        Ok(std::fs::read_dir(path)?.flatten().any(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(sweeploom_storage::is_project_marker_name)
        }))
    }

    fn volume_of(&self, existing: &Path) -> Option<VolumeHint> {
        self.volume.and_then(|f| f(existing))
    }
}
