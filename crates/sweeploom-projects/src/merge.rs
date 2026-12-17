//! [`observe`]: the only way a scan changes the registry.

use std::collections::HashSet;
use std::path::PathBuf;

use crate::group::folder_name;
use crate::merge_presence::{confirm_deleted, examine_all};
use crate::model::{EventKind, Project, ProjectKey, Registry, State};
use crate::observation::{Covered, Found, Observation};
use crate::paths::{rel_path, same_path};
use crate::probe::Probe;

/// One event raised by an observation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// The project.
    pub key: ProjectKey,
    /// What happened.
    pub kind: EventKind,
}

/// What an observation changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Events raised, in order.
    pub changes: Vec<Change>,
    /// Entries removed because a found project lists their folder as one of its members.
    pub absorbed: Vec<ProjectKey>,
    /// Deleted entries pruned after retention.
    pub pruned: Vec<ProjectKey>,
}

/// Book-keeping for one [`observe`] pass.
pub(crate) struct Pass {
    pub now: u64,
    pub touched: HashSet<ProjectKey>,
    pub parents: Vec<(ProjectKey, Option<PathBuf>)>,
    pub out: Outcome,
}

impl Pass {
    pub fn event(&mut self, p: &mut Project, kind: EventKind) {
        p.push_event(self.now, kind.clone());
        self.out.changes.push(Change { key: p.key, kind });
    }
}

/// Apply one observation (see the crate docs for the rules), then prune old Deleted entries.
pub fn observe(reg: &mut Registry, mut obs: Observation, probe: &dyn Probe) -> Outcome {
    let mut pass = Pass {
        now: obs.now,
        touched: HashSet::new(),
        parents: Vec::new(),
        out: Outcome::default(),
    };
    let found = admit(reg, std::mem::take(&mut obs.found));
    absorb(reg, &found, &mut pass);
    let mut fresh = Vec::new();
    for f in found {
        match reg
            .projects
            .iter()
            .position(|p| same_path(&p.path, &f.path))
        {
            Some(at) => update(&mut reg.projects[at], f, &mut pass),
            None => fresh.push(f),
        }
    }
    let confirmed = examine_all(reg, &obs.subtrees, obs.recheck_all, probe, &mut pass);
    let fresh = crate::merge_moves::relabel(reg, fresh, probe, &mut pass);
    let fresh = crate::merge_moves::moves(reg, fresh, &obs.policy, &mut pass);
    for f in fresh {
        insert(reg, f, &mut pass);
    }
    resolve_parents(reg, &pass.parents);
    crate::merge_moves::suggest(reg);
    confirm_deleted(reg, &obs, &confirmed, &mut pass);
    remember(reg, &obs.subtrees);
    pass.out.pruned = crate::actions::prune(reg, obs.now, &obs.policy);
    pass.out
}

/// Dedupe by path (last wins); drop ignored paths and folders that are members of a known
/// project (a member is never a separate project unless it is a git root).
fn admit(reg: &Registry, found: Vec<Found>) -> Vec<Found> {
    let mut seen = HashSet::new();
    let mut out: Vec<Found> = found
        .into_iter()
        .rev()
        .filter(|f| seen.insert(crate::paths::key(&f.path)))
        .filter(|f| !crate::actions::is_ignored(reg, &f.path))
        .filter(|f| is_git(f) || !is_member_of_known(reg, f))
        .collect();
    out.reverse();
    out
}

fn is_git(f: &Found) -> bool {
    f.identity.as_ref().is_some_and(|i| i.git) || f.kinds.contains(&crate::Kind::Git)
}

fn is_member_of_known(reg: &Registry, f: &Found) -> bool {
    reg.projects.iter().any(|p| {
        p.state != State::Deleted
            && !same_path(&p.path, &f.path)
            && rel_path(&f.path, &p.path).is_some_and(|rel| p.members.iter().any(|m| m.rel == rel))
    })
}

/// Remove non-git entries that a found project now lists as its members.
fn absorb(reg: &mut Registry, found: &[Found], pass: &mut Pass) {
    let mut gone = Vec::new();
    for f in found.iter().filter(|f| !f.seed) {
        for member in &f.members {
            let path = f.path.join(&member.rel);
            if let Some(p) = reg.projects.iter().find(|p| same_path(&p.path, &path))
                && !p.identity.git
            {
                gone.push(p.key);
            }
        }
    }
    for key in gone {
        if crate::actions::forget(reg, key).is_some() {
            pass.out.absorbed.push(key);
        }
    }
}

/// Copy a found project's facts onto an entry.
pub(crate) fn apply_facts(p: &mut Project, f: Found) {
    p.name = f.name.unwrap_or_else(|| folder_name(&f.path));
    p.kinds = f.kinds;
    p.members = f.members;
    p.members_truncated = f.members_truncated;
    p.locks = f.locks;
    if let Some(identity) = f.identity {
        p.identity = identity;
    }
    if let Some(volume) = f.volume {
        p.volume = Some(volume);
    }
}

/// Change state; returns the event this transition normally raises, or `None` when the state
/// kind did not change (a new reason is still stored).
pub(crate) fn set_state(p: &mut Project, to: State, now: u64) -> Option<EventKind> {
    if std::mem::discriminant(&p.state) == std::mem::discriminant(&to) {
        p.state = to;
        if to == State::Present {
            p.last_seen = now;
        }
        return None;
    }
    p.state = to;
    p.state_since = now;
    Some(match to {
        State::Present => {
            p.missing_since = None;
            p.suggest.clear();
            p.last_seen = now;
            EventKind::Back
        }
        State::Missing(_) => {
            p.missing_since.get_or_insert(now);
            EventKind::Missing
        }
        State::Deleted => EventKind::Deleted,
        State::Unreachable(_) => {
            p.missing_since = None;
            p.suggest.clear();
            EventKind::Unreachable
        }
    })
}

fn update(p: &mut Project, f: Found, pass: &mut Pass) {
    pass.touched.insert(p.key);
    if f.seed {
        return;
    }
    pass.parents.push((p.key, f.parent.clone()));
    apply_facts(p, f);
    if let Some(kind) = set_state(p, State::Present, pass.now) {
        pass.event(p, kind);
    }
}

fn insert(reg: &mut Registry, f: Found, pass: &mut Pass) {
    let key = reg.alloc_key();
    let now = pass.now;
    let mut p = Project {
        key,
        path: f.path.clone(),
        name: String::new(),
        kinds: Vec::new(),
        members: Vec::new(),
        members_truncated: false,
        parent: None,
        locks: Vec::new(),
        identity: crate::Identity::default(),
        volume: None,
        state: State::Present,
        state_since: now,
        missing_since: None,
        first_seen: now,
        last_seen: now,
        past_paths: Vec::new(),
        events: Vec::new(),
        pinned: false,
        suggest: Vec::new(),
    };
    pass.parents.push((key, f.parent.clone()));
    apply_facts(&mut p, f);
    pass.event(&mut p, EventKind::Found);
    reg.projects.push(p);
}

fn resolve_parents(reg: &mut Registry, parents: &[(ProjectKey, Option<PathBuf>)]) {
    for (key, parent) in parents {
        let parent_key = parent
            .as_deref()
            .and_then(|path| reg.by_path(path))
            .map(|p| p.key)
            .filter(|k| k != key);
        if let Some(at) = reg.index_of(*key) {
            reg.projects[at].parent = parent_key;
        }
    }
}

/// Keep the newest coverage record per root, capped.
fn remember(reg: &mut Registry, subtrees: &[Covered]) {
    for c in subtrees {
        reg.coverage.retain(|old| !same_path(&old.root, &c.root));
        reg.coverage.push(c.clone());
    }
    reg.coverage
        .sort_by_key(|c| std::cmp::Reverse(c.finished_at));
    reg.coverage.truncate(crate::MAX_COVERAGE);
}
