//! Re-linking during [`crate::observe`]: volume relabels, automatic moves, suggestions.
//!
//! Automatic re-link rules:
//! - Only a project new to the registry in this observation can take over a Missing or Deleted
//!   entry; a project already registered as Present never does (two live clones never merge).
//! - Only a strong identity match counts (same remote, or no remote on either side and the same
//!   root commit); a fork has another remote and never matches; a manifest fingerprint only
//!   suggests.
//! - The match must be 1:1: exactly one eligible entry for the new project and exactly one new
//!   project for that entry. Otherwise both stay as they are and the entry gets suggestions.
//! - The new project must appear within `move_window_days` of the entry going Missing (and not
//!   before it was last seen), so a fresh clone made weeks later never adopts it.

use crate::merge::{Pass, apply_facts, set_state};
use crate::model::{EventKind, Registry, State};
use crate::observation::{Found, Policy};
use crate::paths::{rel_path, same_path};
use crate::probe::{Probe, VolumeState};

/// Found projects whose volume serial and path below the mount root match an entry registered
/// under another mount root (`E:\x` is now `F:\x`): the entry follows, with a Relabeled event.
pub(crate) fn relabel(
    reg: &mut Registry,
    fresh: Vec<Found>,
    probe: &dyn Probe,
    pass: &mut Pass,
) -> Vec<Found> {
    let mut rest = Vec::new();
    for f in fresh {
        let Some(at) = relabel_target(reg, &f, probe, pass) else {
            rest.push(f);
            continue;
        };
        let p = &mut reg.projects[at];
        let from = p.path.clone();
        let to = f.path.clone();
        p.push_past(from.clone(), pass.now);
        p.path = to.clone();
        pass.parents.push((p.key, f.parent.clone()));
        apply_facts(p, f);
        set_state(p, State::Present, pass.now);
        pass.event(p, EventKind::Relabeled { from, to });
        pass.touched.insert(p.key);
    }
    rest
}

fn relabel_target(reg: &Registry, f: &Found, probe: &dyn Probe, pass: &Pass) -> Option<usize> {
    let fv = f.volume.as_ref()?;
    let serial = fv.serial?;
    let rel = rel_path(&f.path, &fv.mount_root)?;
    let mut hits = reg.projects.iter().enumerate().filter(|(_, p)| {
        let Some(pv) = &p.volume else { return false };
        !pass.touched.contains(&p.key)
            && p.state != State::Deleted
            && pv.serial == Some(serial)
            && !same_path(&pv.mount_root, &fv.mount_root)
            && rel_path(&p.path, &pv.mount_root).is_some_and(|old| same_path(&old, &rel))
            && probe.volume_state(pv) != VolumeState::Mounted
    });
    let (at, _) = hits.next()?;
    hits.next().is_none().then_some(at)
}

/// Unique strong identity matches between new found projects and eligible Missing or Deleted
/// entries: the entry keeps its key and moves to the new path. Returns the unmatched projects.
pub(crate) fn moves(
    reg: &mut Registry,
    fresh: Vec<Found>,
    policy: &Policy,
    pass: &mut Pass,
) -> Vec<Found> {
    let window = policy.move_window_days * crate::DAY;
    let now = pass.now;
    let eligible: Vec<usize> = reg
        .projects
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            !pass.touched.contains(&p.key)
                && matches!(p.state, State::Missing(_) | State::Deleted)
                && now >= p.last_seen
                && p.missing_since
                    .is_some_and(|t| now <= t.saturating_add(window))
        })
        .map(|(at, _)| at)
        .collect();
    let matches: Vec<Vec<usize>> = fresh
        .iter()
        .map(|f| match &f.identity {
            Some(id) => eligible
                .iter()
                .copied()
                .filter(|&at| reg.projects[at].identity.strong_match(id))
                .collect(),
            None => Vec::new(),
        })
        .collect();
    let mut rest = Vec::new();
    for (i, f) in fresh.into_iter().enumerate() {
        let unique = matches[i].len() == 1
            && matches
                .iter()
                .filter(|m| m.contains(&matches[i][0]))
                .count()
                == 1;
        if !unique {
            rest.push(f);
            continue;
        }
        let p = &mut reg.projects[matches[i][0]];
        let from = p.path.clone();
        p.push_past(from.clone(), now);
        p.path = f.path.clone();
        pass.parents.push((p.key, f.parent.clone()));
        apply_facts(p, f);
        set_state(p, State::Present, now);
        pass.event(p, EventKind::Moved { from });
        pass.touched.insert(p.key);
    }
    rest
}

/// For every Missing entry, the Present projects that may be it: a strong identity match (left
/// for the user when ambiguous or outside the window) or a manifest fingerprint match, first
/// seen no earlier than the entry was last seen.
pub(crate) fn suggest(reg: &mut Registry) {
    let picks: Vec<(usize, Vec<u64>)> = reg
        .projects
        .iter()
        .enumerate()
        .filter(|(_, m)| matches!(m.state, State::Missing(_)))
        .map(|(at, m)| {
            let keys = reg
                .projects
                .iter()
                .filter(|c| {
                    c.key != m.key
                        && c.state == State::Present
                        && c.first_seen >= m.last_seen
                        && (c.identity.strong_match(&m.identity)
                            || c.identity.weak_match(&m.identity))
                })
                .map(|c| c.key)
                .take(crate::MAX_SUGGEST)
                .collect();
            (at, keys)
        })
        .collect();
    for (at, keys) in picks {
        reg.projects[at].suggest = keys;
    }
}
