//! Files touched (A.9 of the spec). `extra` runs on the files thread before `keep` drops what the
//! file rules do not need; it keeps counts and mount roots, never a file name.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, SystemTime};

use sweeploom_procio::OpenFile;

use super::super::places::{Places, under};
use super::Touched;

/// Batches are remembered this long.
pub(super) const WINDOW: Duration = Duration::from_secs(600);
/// Roots per batch.
const MAX_ROOTS: usize = 4;
/// Unix folders removable volumes are mounted under.
pub(super) const UNIX_MOUNTS: &[&str] = &["/media/", "/run/media/", "/mnt/", "/volumes/"];

/// The mount root of a canonical path, worked out from the text alone: `e:` on Windows, a
/// `\\server\share` share, or the first folder under a Unix mount point. `None` for the system
/// disk on Unix (everything outside those mount points).
pub(super) fn root_of(canon: &str, windows: bool) -> Option<String> {
    if windows {
        if let Some(rest) = canon.strip_prefix(r"\\") {
            let mut parts = rest.splitn(3, '\\');
            let (server, share) = (parts.next()?, parts.next()?);
            return Some(format!(r"\\{server}\{share}"));
        }
        let bytes = canon.as_bytes();
        return (bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic())
            .then(|| canon[..2].to_owned());
    }
    // Case is kept on Unix: the drive thread needs the real path.
    let lower = canon.to_ascii_lowercase();
    UNIX_MOUNTS.iter().find_map(|base| {
        lower.starts_with(base).then_some(())?;
        let (base, rest) = canon.split_at(base.len());
        // `/run/media/<user>/<label>` has one more level.
        let depth = if base.eq_ignore_ascii_case("/run/media/") {
            2
        } else {
            1
        };
        let parts: Vec<&str> = rest.split('/').take(depth).collect();
        (parts.len() == depth && parts.iter().all(|p| !p.is_empty()))
            .then(|| format!("{base}{}", parts.join("/")))
    })
}

/// A root that may be removable: not the system drive (Windows), under a mount point (Unix).
pub(super) fn candidate(root: &str, places: &Places) -> bool {
    if !places.windows {
        return true;
    }
    let system = places
        .system_root
        .as_deref()
        .and_then(|sys| root_of(sys, true))
        .unwrap_or_else(|| "c:".to_owned());
    root != system && !root.starts_with(r"\\")
}

/// Counts and candidate roots of one listing.
pub(crate) fn extra(items: &[OpenFile], places: &Places) -> Touched {
    let mut read = HashSet::new();
    let mut write = HashSet::new();
    let mut roots: Vec<(String, u16)> = Vec::new();
    for item in items {
        if !matches!(item.kind, sweeploom_procio::OpenKind::File) {
            continue;
        }
        let canon = places.canon(&item.path);
        if places.in_docs(&canon) {
            if item.write {
                write.insert(canon.clone());
            } else if item.read {
                read.insert(canon.clone());
            }
        }
        let text = if places.windows {
            canon.clone()
        } else {
            item.path.to_string_lossy().into_owned()
        };
        let Some(root) = root_of(&text, places.windows).filter(|r| candidate(r, places)) else {
            continue;
        };
        if let Some(slot) = roots.iter_mut().find(|(known, _)| *known == root) {
            slot.1 = slot.1.saturating_add(1);
        } else if roots.len() < MAX_ROOTS {
            roots.push((root, 1));
        }
    }
    let count = |set: &HashSet<String>| u16::try_from(set.len()).unwrap_or(u16::MAX);
    Touched {
        docs_read: count(&read),
        docs_write: count(&write),
        removable: roots,
    }
}

/// What batches said per app over the last 10 minutes.
#[derive(Debug, Default)]
pub(super) struct Seen {
    map: HashMap<String, VecDeque<(SystemTime, Touched)>>,
}

impl Seen {
    /// Remember one batch of one app.
    pub(super) fn add(&mut self, actor: &str, touched: Touched, now: SystemTime) {
        let ring = self.map.entry(actor.to_owned()).or_default();
        ring.push_back((now, touched));
        while ring.len() > 32 {
            ring.pop_front();
        }
    }

    /// Drop batches older than the window.
    pub(super) fn prune(&mut self, now: SystemTime) {
        for ring in self.map.values_mut() {
            while ring.front().is_some_and(|(at, _)| old(now, *at, WINDOW)) {
                ring.pop_front();
            }
        }
        self.map.retain(|_, ring| !ring.is_empty());
    }

    fn recent(
        &self,
        actor: &str,
        now: SystemTime,
        window: Duration,
    ) -> impl Iterator<Item = &Touched> {
        self.map
            .get(actor)
            .into_iter()
            .flatten()
            .filter(move |(at, _)| !old(now, *at, window))
            .map(|(_, touched)| touched)
    }

    /// Most document files one batch saw open for reading in 10 minutes.
    pub(super) fn docs_read(&self, actor: &str, now: SystemTime) -> u16 {
        self.recent(actor, now, WINDOW)
            .map(|t| t.docs_read)
            .max()
            .unwrap_or(0)
    }

    /// Most document files one batch saw open for writing in 10 minutes.
    pub(super) fn docs_write(&self, actor: &str, now: SystemTime) -> u16 {
        self.recent(actor, now, WINDOW)
            .map(|t| t.docs_write)
            .max()
            .unwrap_or(0)
    }

    /// Removable roots the app held files on in the last 2 minutes, with how many.
    pub(super) fn roots(&self, actor: &str, now: SystemTime) -> Vec<(String, u16)> {
        let mut out: Vec<(String, u16)> = Vec::new();
        for touched in self.recent(actor, now, Duration::from_secs(120)) {
            for (root, n) in &touched.removable {
                match out.iter_mut().find(|(known, _)| known == root) {
                    Some(slot) => slot.1 = slot.1.max(*n),
                    None => out.push((root.clone(), *n)),
                }
            }
        }
        out
    }

    /// Every root any batch mentioned, for classification.
    pub(super) fn all_roots(&self) -> impl Iterator<Item = &str> {
        self.map
            .values()
            .flatten()
            .flat_map(|(_, t)| t.removable.iter().map(|(r, _)| r.as_str()))
    }

    /// Forget everything.
    pub(super) fn clear(&mut self) {
        self.map.clear();
    }
}

/// `then` is more than `window` before `now`.
pub(super) fn old(now: SystemTime, then: SystemTime, window: Duration) -> bool {
    now.duration_since(then).is_ok_and(|age| age > window)
}

/// `path` sits on one of `roots`.
pub(super) fn on_any(path: &str, roots: &[String], sep: char) -> Option<String> {
    roots
        .iter()
        .find(|root| under(path, root, sep) || path == root.as_str())
        .cloned()
}

#[cfg(test)]
#[path = "tests_files.rs"]
mod tests;
