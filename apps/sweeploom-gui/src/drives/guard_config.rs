//! The configuration half of the guard: new drives and settings, "use this drive", arming and
//! the auto-run queue entry (B.5, C.1).

use std::time::Instant;

use sweeploom_devices::Ident;

use super::autostart_rule::REINSERT_WINDOW;
use super::guard::{Config, Guard, Out, Vol};
use super::state::{DriveState, Identity, Run, size_changed};
use super::{Ask, DriveId};

impl Guard {
    /// New drives or settings from the GUI: keep each drive's state, match what is present.
    pub(crate) fn configure(&mut self, cfg: Config, now: Instant) {
        let mut old: Vec<(DriveId, DriveState)> = std::mem::take(&mut self.states)
            .into_iter()
            .enumerate()
            .map(|(i, state)| (self.cfg.drives[i].id.clone(), state))
            .collect();
        self.states = cfg
            .drives
            .iter()
            .map(|key| {
                old.iter()
                    .position(|(id, _)| *id == key.id)
                    .map_or_else(DriveState::new, |at| old.swap_remove(at).1)
            })
            .collect();
        self.cfg = cfg;
        self.vault_volume = self.vault_guid();
        self.bind_unbound(now);
        self.rearm();
        self.push(Out::Changed);
    }

    /// Match the readable volumes no drive holds yet: after new settings, or after "Not this
    /// drive" freed a drive that another present stick (the real one) may be.
    fn bind_unbound(&mut self, now: Instant) {
        let mut known: Vec<(String, Ident, Option<String>)> = self
            .vols
            .iter()
            .filter_map(|(guid, vol)| match vol {
                Vol::Known { ident, marker } => Some((guid.clone(), ident.clone(), marker.clone())),
                _ => None,
            })
            .collect();
        // Same order every time, whatever the map's order.
        known.sort_by(|a, b| a.0.cmp(&b.0));
        for (guid, ident, marker) in known {
            if !self.states.iter().any(|s| s.guid.as_deref() == Some(&guid)) {
                // A drive added just now may need the marker nobody read before.
                let marker = marker.or_else(|| self.backend.marker(&guid));
                self.bind(&guid, &ident, marker.as_deref(), now);
            }
        }
    }

    /// The user said "use this drive" (marker missing) or "use it" (a copy with a new serial).
    pub(crate) fn confirm(&mut self, id: &DriveId, now: Instant) {
        self.confirmed.insert(id.0.clone());
        let Some(i) = self.cfg.drives.iter().position(|k| k.id == *id) else {
            return;
        };
        let Some(ask) = self.states[i].identity.and_then(Identity::ask) else {
            return;
        };
        if ask == Ask::SerialChanged {
            self.adopt_serial(i);
        }
        self.states[i].identity = Some(Identity::Exact);
        self.states[i].note = None;
        self.rearm();
        self.strip_on_arrival(i);
        self.queue_auto(i, now);
        self.push(Out::Changed);
    }

    /// Remember the present volume's serial number as this drive's own; the GUI saves it.
    fn adopt_serial(&mut self, i: usize) {
        let Some(new) = self.states[i].ident.as_ref().and_then(|ident| ident.serial) else {
            return;
        };
        self.cfg.drives[i].adopt_serial(new);
        let id = self.cfg.drives[i].id.clone();
        self.push(Out::Adopt(id, new));
    }

    /// The user said "Not this drive": it is not this drive until it is plugged in again. The
    /// drive is free again, so another present stick (the real one) is matched to it now.
    pub(crate) fn decline(&mut self, id: &DriveId, now: Instant) {
        let Some(i) = self.cfg.drives.iter().position(|k| k.id == *id) else {
            return;
        };
        let asked = self.states[i].identity.and_then(Identity::ask).is_some();
        let Some(guid) = self.states[i].guid.clone().filter(|_| asked) else {
            return;
        };
        self.declined.insert((id.0.clone(), guid));
        self.states[i].clear_volume();
        self.bind_unbound(now);
        self.rearm();
        self.push(Out::Changed);
    }

    /// Recompute which drives are armed and register handles for exactly those volumes.
    pub(super) fn rearm(&mut self) {
        let master = self.cfg.settings.master;
        let mut want = Vec::new();
        for i in 0..self.states.len() {
            let on = master && self.cfg.drives[i].lock_on_removal && self.states[i].identified();
            self.states[i].armed = on;
            want.extend(self.states[i].guid.clone().filter(|_| on));
        }
        want.sort();
        if want != self.armed_set {
            self.armed_set.clone_from(&want);
            self.backend.watch_handles(want);
        }
    }

    /// Queue the auto run of a drive that just became identified.
    pub(super) fn queue_auto(&mut self, i: usize, now: Instant) {
        let key = &self.cfg.drives[i];
        let state = &self.states[i];
        let reinsert = state
            .removed_at
            .is_some_and(|at| now.saturating_duration_since(at) < REINSERT_WINDOW)
            && state.last_done;
        let wanted = self.cfg.settings.auto_start && key.auto_start && key.has_jobs;
        if !state.identified() || !wanted || reinsert || state.ran_this_arrival {
            return;
        }
        if self.queue.iter().any(|q| q.drive == key.id) {
            return;
        }
        let id = key.id.clone();
        self.states[i].run = Run::Queued;
        self.queue.push_back(super::guard_run::Queued {
            drive: id,
            auto: true,
        });
        self.try_start(now);
    }
}

/// The question for a drive that carries the mark of `name` but has another serial number.
pub(super) fn copy_prompt(name: &str) -> String {
    format!(
        "This drive looks like a copy of \u{201c}{name}\u{201d}. Its serial number is different. Use it as \u{201c}{name}\u{201d}?"
    )
}

pub(super) fn note_for(
    key: &super::state::KeyDrive,
    ident: &Ident,
    identity: Identity,
) -> Option<String> {
    match identity {
        Identity::SerialOnly => Some(
            "Identified by serial number only. Another drive with the same serial would also count as this key."
                .to_owned(),
        ),
        Identity::NeedsConfirm(Ask::MarkerMissing) => {
            Some(format!("Use this drive for '{}'?", key.name))
        }
        Identity::NeedsConfirm(Ask::SerialChanged) => Some(copy_prompt(&key.name)),
        _ if size_changed(key, ident) => Some("The drive size differs from when it was added".to_owned()),
        _ => None,
    }
}
