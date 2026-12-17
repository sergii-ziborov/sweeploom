//! Grouping marker directories into projects: one project per repository root.
//!
//! 1. A directory with `.git` (a directory or a file: worktrees, submodules) is a project root.
//!    A nested one is a separate project whose `parent` is the enclosing project.
//! 2. Without git, the outermost marker directory is the root; nested marker directories
//!    become members up to [`crate::MEMBER_DEPTH`] below it.
//! 3. Members are capped at [`crate::MAX_MEMBERS`] (`members_truncated`).
//! 4. Grouping never crosses a boundary: only directories under the walk root are grouped, and
//!    the home folder, a volume root or a file-system root never encloses anything, so a
//!    dotfiles repository in `~` does not swallow every project in the home folder.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::kind::{Kind, tidy};
use crate::model::{LockRef, Member};
use crate::observation::Found;
use crate::paths::{comps, depth_below, is_under, key, rel_path, same_path};
use crate::probe::Probe;

/// What one walked directory showed (names only; nothing is opened).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirFacts {
    /// The directory.
    pub path: PathBuf,
    /// Kinds from its marker names.
    pub kinds: Vec<Kind>,
    /// It holds `.git` (a directory or a file).
    pub git: bool,
    /// Lockfiles directly in it, relative to it.
    pub locks: Vec<LockRef>,
}

/// Where grouping must stop.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bounds {
    /// The root of the walk; nothing outside it is grouped.
    pub walk_root: PathBuf,
    /// The home folder: never encloses other projects.
    pub home: Option<PathBuf>,
    /// Volume mount roots: never enclose other projects.
    pub volume_roots: Vec<PathBuf>,
}

impl Bounds {
    fn can_enclose(&self, path: &Path) -> bool {
        path.parent().is_some()
            && !self
                .home
                .as_deref()
                .is_some_and(|home| same_path(home, path))
            && !self.volume_roots.iter().any(|root| same_path(root, path))
    }
}

/// One project root with its members.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Grouped {
    /// The root.
    pub path: PathBuf,
    /// Kinds of the root and its members.
    pub kinds: Vec<Kind>,
    /// Nested marker directories, relative to the root.
    pub members: Vec<Member>,
    /// More members existed than were kept.
    pub members_truncated: bool,
    /// Lockfiles of the root and its members, relative to the root.
    pub locks: Vec<LockRef>,
    /// The root is a git repository root.
    pub git: bool,
    /// The enclosing project's root, for a nested repository.
    pub parent: Option<PathBuf>,
}

/// Group walked directories into projects (see the module docs).
#[must_use]
pub fn group(bounds: &Bounds, dirs: &[DirFacts]) -> Vec<Grouped> {
    let mut merged: HashMap<String, DirFacts> = HashMap::new();
    for dir in dirs.iter().filter(|d| is_under(&d.path, &bounds.walk_root)) {
        let slot = merged.entry(key(&dir.path)).or_insert_with(|| DirFacts {
            path: dir.path.clone(),
            ..DirFacts::default()
        });
        slot.kinds.extend(dir.kinds.iter().copied());
        slot.git |= dir.git || dir.kinds.contains(&Kind::Git);
        slot.locks.extend(dir.locks.iter().cloned());
    }
    let mut dirs: Vec<DirFacts> = merged.into_values().collect();
    dirs.sort_by_cached_key(|d| (comps(&d.path).len(), key(&d.path)));
    let mut out: Vec<Grouped> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for dir in dirs {
        if dir.kinds.is_empty() && !dir.git {
            continue;
        }
        let enclosing = dir
            .path
            .ancestors()
            .skip(1)
            .take_while(|a| is_under(a, &bounds.walk_root))
            .filter(|a| bounds.can_enclose(a))
            .find_map(|a| index.get(&key(a)).copied());
        match (dir.git, enclosing) {
            (false, Some(at)) => add_member(&mut out[at], dir),
            (git, parent) => {
                let parent = parent.map(|at| out[at].path.clone());
                index.insert(key(&dir.path), out.len());
                out.push(root_of(dir, git, parent));
            }
        }
    }
    out
}

fn root_of(dir: DirFacts, git: bool, parent: Option<PathBuf>) -> Grouped {
    let mut kinds = dir.kinds;
    if git {
        kinds.push(Kind::Git);
    }
    tidy(&mut kinds);
    Grouped {
        path: dir.path,
        kinds,
        members: Vec::new(),
        members_truncated: false,
        locks: dir.locks,
        git,
        parent,
    }
}

fn add_member(project: &mut Grouped, dir: DirFacts) {
    let Some(rel) = rel_path(&dir.path, &project.path) else {
        return;
    };
    let too_deep = !project.git && depth_below(&dir.path, &project.path) > crate::MEMBER_DEPTH;
    if too_deep || project.members.len() >= crate::MAX_MEMBERS {
        project.members_truncated = true;
        return;
    }
    let mut kinds = dir.kinds;
    tidy(&mut kinds);
    project.kinds.extend(kinds.iter().copied());
    tidy(&mut project.kinds);
    project
        .locks
        .extend(dir.locks.into_iter().map(|lock| LockRef {
            rel: rel.join(&lock.rel),
            ..lock
        }));
    project.members.push(Member { rel, kinds });
}

/// Turn grouped roots into [`Found`] projects: reads the identity of git roots (lazy root
/// commit only without a remote), the volume of each root, and the manifest fingerprint.
#[must_use]
pub fn enrich(groups: Vec<Grouped>, probe: &dyn Probe) -> Vec<Found> {
    groups
        .into_iter()
        .map(|g| {
            let name = folder_name(&g.path);
            let mut identity = if g.git {
                probe.identity(&g.path)
            } else {
                crate::identity::Identity::default()
            };
            identity.manifest_fp = Some(crate::identity::manifest_fp(
                &name, &g.kinds, &g.members, &g.locks,
            ));
            Found {
                volume: probe.volume_of(&g.path),
                name: Some(name),
                identity: Some(identity),
                path: g.path,
                kinds: g.kinds,
                members: g.members,
                members_truncated: g.members_truncated,
                locks: g.locks,
                parent: g.parent,
                seed: false,
            }
        })
        .collect()
}

pub(crate) fn folder_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.to_string_lossy().into_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}
