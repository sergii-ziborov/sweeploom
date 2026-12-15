//! The arrival half of the guard: settle, identify, match, arm (B.5 and C.1).

use std::time::{Duration, Instant};

use sweeploom_devices::Ident;

use super::autostart_rule::START_GRACE;
use super::guard::{Backend, Config, Guard, Out, SessionClear, Vol};
use super::lock_rule::ArmSignal;
use super::locker::Locker;
use super::state::{Identity, Phase, Run, locked_may_be, match_drive};
use super::{Ask, VaultSignal};

/// The volume interface arrives before its mount point.
const SETTLE: Duration = Duration::from_secs(3);
/// Identification retries this often while the mount point is missing.
const RETRY: Duration = Duration::from_millis(300);
/// ... for this long after the arrival.
const SETTLE_MAX: Duration = Duration::from_secs(10);
/// A BitLocker-locked drive is checked this often ...
const LOCK_RECHECK: Duration = Duration::from_secs(5);
/// ... for this long, and then left alone.
const LOCK_GIVE_UP: Duration = Duration::from_secs(10 * 60);

impl Guard {
    /// Start: the volumes present now count as arrivals (armed at once, auto-start after the
    /// grace).
    pub(crate) fn new(
        backend: Box<dyn Backend>,
        locker: Box<dyn Locker>,
        clear: SessionClear,
        cfg: Config,
        now: Instant,
    ) -> Self {
        let mut guard = Self::blank(backend, locker, clear, cfg, now);
        guard.vault_volume = guard.vault_guid();
        for guid in guard.backend.present() {
            guard.initial.insert(guid.clone());
            guard.vols.insert(
                guid,
                Vol::Settling {
                    arrived: now,
                    next: now,
                },
            );
        }
        guard.timer(now);
        guard
    }

    pub(super) fn vault_guid(&self) -> Option<String> {
        let folder = self.cfg.vault_folder.as_ref()?;
        self.backend.guid_of(folder)
    }

    /// Find the vault folder's volume again: the vault drive may have arrived after start,
    /// or under a letter another stick held then. A failed lookup keeps the last answer, so
    /// removing that drive still clears the session.
    pub(super) fn refresh_vault_volume(&mut self) {
        if let Some(guid) = self.vault_guid() {
            self.vault_volume = Some(guid);
        }
    }

    /// A volume appeared.
    pub(super) fn arrived(&mut self, guid: String, now: Instant) {
        self.refresh_vault_volume();
        self.push(Out::Vault(VaultSignal::VolumeArrived(guid.clone())));
        self.vols.entry(guid).or_insert(Vol::Settling {
            arrived: now,
            next: now + SETTLE,
        });
    }

    /// Run whatever is due: identification attempts, then the queue.
    pub(crate) fn timer(&mut self, now: Instant) {
        let mut due: Vec<(String, Instant)> = self
            .vols
            .iter()
            .filter_map(|(guid, vol)| match vol {
                Vol::Settling { arrived, next } if *next <= now => Some((guid.clone(), *arrived)),
                Vol::Locked {
                    since,
                    next: Some(next),
                } if *next <= now => Some((guid.clone(), *since)),
                _ => None,
            })
            .collect();
        // Arrival order decides the queue order.
        due.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        for (guid, arrived) in due {
            self.attempt(&guid, arrived, now);
        }
        self.try_start(now);
    }

    /// The next moment `timer` has work, if any. `None` means block until an event.
    pub(crate) fn next_deadline(&self, now: Instant) -> Option<Instant> {
        let vols = self.vols.values().filter_map(|vol| match vol {
            Vol::Settling { next, .. } => Some(*next),
            Vol::Locked { next, .. } => *next,
            Vol::Known { .. } => None,
        });
        let grace = self
            .states
            .iter()
            .filter(|s| s.run == Run::Queued)
            .filter_map(|s| s.not_before)
            .filter(|at| *at > now);
        vols.chain(grace).min()
    }

    fn retry(&mut self, guid: &str, arrived: Instant, at: Instant) {
        let slot = self.vols.get_mut(guid);
        match slot {
            Some(Vol::Settling { next, .. }) => *next = at,
            Some(Vol::Locked { next, since }) => {
                *since = arrived;
                *next = Some(at);
            }
            _ => {}
        }
    }

    fn attempt(&mut self, guid: &str, arrived: Instant, now: Instant) {
        let age = now.saturating_duration_since(arrived);
        let locked_before = matches!(self.vols.get(guid), Some(Vol::Locked { .. }));
        if locked_before && age > LOCK_GIVE_UP {
            if let Some(Vol::Locked { next, .. }) = self.vols.get_mut(guid) {
                *next = None;
            }
            return;
        }
        let ident = match self.backend.identify(guid) {
            Ok(ident) => {
                self.refresh_vault_volume();
                ident
            }
            Err(_) if locked_before => return self.retry(guid, arrived, now + LOCK_RECHECK),
            Err(_) if age < SETTLE_MAX => return self.retry(guid, arrived, now + RETRY),
            Err(_) => {
                self.vols.remove(guid);
                return;
            }
        };
        if ident.locked {
            self.vols.insert(
                guid.to_owned(),
                Vol::Locked {
                    since: arrived,
                    next: Some(now + LOCK_RECHECK),
                },
            );
            self.bind_locked(guid, &ident);
        } else if ident.mounts.is_empty() && age < SETTLE_MAX {
            self.retry(guid, arrived, now + RETRY);
        } else {
            let marker = self
                .cfg
                .drives
                .iter()
                .any(|d| !d.serial_only)
                .then(|| self.backend.marker(guid))
                .flatten();
            self.vols.insert(
                guid.to_owned(),
                Vol::Known {
                    ident: ident.clone(),
                    marker: marker.clone(),
                },
            );
            self.bind(guid, &ident, marker.as_deref(), now);
        }
        self.push(Out::Changed);
    }

    /// A locked volume can only be guessed by size: show that drive as Locked.
    fn bind_locked(&mut self, guid: &str, ident: &Ident) {
        if self.states.iter().any(|s| s.guid.as_deref() == Some(guid)) {
            return;
        }
        let at = (0..self.states.len()).find(|&i| {
            self.states[i].phase == Phase::Absent && locked_may_be(&self.cfg.drives[i], ident)
        });
        if let Some(i) = at {
            self.states[i].phase = Phase::Locked;
            self.states[i].guid = Some(guid.to_owned());
        }
    }

    /// Match a readable volume against the drives that are not present yet.
    pub(super) fn bind(&mut self, guid: &str, ident: &Ident, marker: Option<&str>, now: Instant) {
        for state in &mut self.states {
            if state.guid.as_deref() == Some(guid) && state.phase == Phase::Locked {
                state.clear_volume();
            }
        }
        let initial = self.initial.remove(guid);
        let mut bound = None;
        for i in 0..self.states.len() {
            if self.states[i].phase != Phase::Absent {
                continue;
            }
            let key = &self.cfg.drives[i];
            if self.declined.contains(&(key.id.0.clone(), guid.to_owned())) {
                continue;
            }
            let mut identity = match_drive(key, ident, marker);
            // A yes to "use this drive" (no mark) stays for the session. A new serial number is
            // asked about every time, until it is saved as the drive's own.
            if identity == Identity::NeedsConfirm(Ask::MarkerMissing)
                && self.confirmed.contains(&key.id.0)
            {
                identity = Identity::Exact;
            }
            if identity == Identity::NoMatch {
                continue;
            }
            let note = super::guard_config::note_for(key, ident, identity);
            let state = &mut self.states[i];
            state.guid = Some(guid.to_owned());
            state.phase = Phase::Present;
            state.ident = Some(ident.clone());
            state.identity = Some(identity);
            state.signal = if ident.removable_media {
                ArmSignal::Media
            } else {
                ArmSignal::Interface
            };
            state.note = note;
            (state.run, state.ran_this_arrival) = (Run::Idle, false);
            state.not_before = initial.then_some(self.started + START_GRACE);
            bound = Some(i);
            break;
        }
        self.rearm();
        if let Some(i) = bound {
            self.strip_on_arrival(i);
            self.queue_auto(i, now);
        }
    }

    /// A drive just became sure (an arrival, or a yes to the question): its old vault copies lose
    /// their Hello slots now, jobs or not. Never for a drive that still waits for a person.
    pub(super) fn strip_on_arrival(&mut self, i: usize) {
        let state = &self.states[i];
        if let (true, Some(guid)) = (state.identified(), state.guid.clone()) {
            self.push(Out::Strip(self.cfg.drives[i].id.clone(), guid));
        }
    }
}
