//! A fake file system and builders for the state-machine tests.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};

use crate::paths::{is_under, key};
use crate::{
    Covered, Found, Identity, Kind, Observation, Policy, Probe, Registry, Source, State,
    VolumeHint, VolumeState, observe,
};

/// Seconds in a day, for readable test times.
pub(crate) const D: u64 = crate::DAY;

/// Directories that exist, which of them are projects, mounted volumes, and identities.
#[derive(Default)]
pub(crate) struct Fake {
    dirs: HashMap<String, (PathBuf, bool)>,
    denied: HashSet<String>,
    mounts: Vec<VolumeHint>,
    unknown_volumes: bool,
    identities: HashMap<String, Identity>,
}

impl Fake {
    pub fn new() -> Self {
        Self::default()
    }

    /// A project directory (it holds a marker).
    pub fn project(mut self, path: &str) -> Self {
        self.dirs
            .insert(key(Path::new(path)), (PathBuf::from(path), true));
        self
    }

    /// A plain directory (no marker).
    pub fn plain(mut self, path: &str) -> Self {
        self.dirs
            .insert(key(Path::new(path)), (PathBuf::from(path), false));
        self
    }

    /// A path whose check fails with access denied.
    pub fn denied(mut self, path: &str) -> Self {
        self.denied.insert(key(Path::new(path)));
        self
    }

    /// A mounted volume.
    pub fn mount(mut self, root: &str, serial: u64) -> Self {
        self.mounts.push(vol(root, serial));
        self
    }

    /// Every volume question is answered "unknown" (a timed-out probe).
    pub fn volumes_unknown(mut self) -> Self {
        self.unknown_volumes = true;
        self
    }

    pub fn identity(mut self, path: &str, identity: Identity) -> Self {
        self.identities.insert(key(Path::new(path)), identity);
        self
    }
}

impl Probe for Fake {
    fn exists(&self, path: &Path) -> io::Result<bool> {
        if self.denied.contains(&key(path)) {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        Ok(self.dirs.values().any(|(dir, _)| is_under(dir, path))
            || self.mounts.iter().any(|m| is_under(&m.mount_root, path)))
    }

    fn is_project(&self, path: &Path) -> io::Result<bool> {
        Ok(self
            .dirs
            .get(&key(path))
            .is_some_and(|(_, project)| *project))
    }

    fn volume_of(&self, existing: &Path) -> Option<VolumeHint> {
        if self.unknown_volumes {
            return None;
        }
        self.mounts
            .iter()
            .filter(|m| is_under(existing, &m.mount_root))
            .max_by_key(|m| crate::paths::comps(&m.mount_root).len())
            .cloned()
    }

    fn volume_state(&self, hint: &VolumeHint) -> VolumeState {
        if self.unknown_volumes {
            return VolumeState::Unknown;
        }
        match self.volume_of(&hint.mount_root) {
            Some(v) if v.same_volume(hint) => VolumeState::Mounted,
            _ => VolumeState::Absent,
        }
    }

    fn identity(&self, path: &Path) -> Identity {
        self.identities.get(&key(path)).cloned().unwrap_or_default()
    }
}

pub(crate) fn vol(root: &str, serial: u64) -> VolumeHint {
    VolumeHint {
        mount_root: PathBuf::from(root),
        serial: Some(serial),
        ..VolumeHint::default()
    }
}

pub(crate) fn remote(url: &str) -> Identity {
    Identity {
        git: true,
        remote: crate::normalize_remote(url),
        ..Identity::default()
    }
}

pub(crate) fn rootless(commit: &str) -> Identity {
    Identity {
        git: true,
        root_commit: Some(commit.to_owned()),
        ..Identity::default()
    }
}

/// A found project with an identity, on volume `v`.
pub(crate) fn found(path: &str, identity: Identity, v: &VolumeHint) -> Found {
    Found {
        path: PathBuf::from(path),
        kinds: vec![Kind::Cargo, Kind::Git],
        identity: Some(identity),
        volume: Some(v.clone()),
        ..Found::default()
    }
}

pub(crate) fn sub(root: &str, finished_at: u64, complete: bool) -> Covered {
    Covered {
        root: PathBuf::from(root),
        finished_at,
        complete,
        source: Source::Walk,
    }
}

pub(crate) fn obs(now: u64, subtrees: Vec<Covered>, found: Vec<Found>) -> Observation {
    Observation {
        now,
        subtrees,
        found,
        recheck_all: false,
        policy: Policy::default(),
    }
}

/// A refresh of every known path.
pub(crate) fn refresh(now: u64) -> Observation {
    Observation {
        recheck_all: true,
        ..obs(now, Vec::new(), Vec::new())
    }
}

/// Register `f` at time `at` and return its key.
pub(crate) fn register(reg: &mut Registry, f: Found, at: u64, probe: &Fake) -> u64 {
    let path = f.path.clone();
    observe(reg, obs(at, Vec::new(), vec![f]), probe);
    reg.by_path(&path).expect("registered").key
}

pub(crate) fn state(reg: &Registry, key: u64) -> State {
    reg.get(key).expect("project").state
}
