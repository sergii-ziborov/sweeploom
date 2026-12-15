//! The removal half of the guard: debounce, vault clear, the lock decision and the lock (C.1, C.3).

use std::time::{Duration, Instant};

use super::VaultSignal;
use super::guard::{DEBOUNCE, Guard, Out};
use super::lock_rule::{LockDecision, LockInputs, decide};
use super::state::KeyDrive;

impl Guard {
    /// A removal (interface, broadcast, handle or media): debounce, clear the vault if its
    /// volume went, then decide whether a key drive locks the PC.
    pub(super) fn removed(&mut self, guid: &str, now: Instant) {
        if self
            .last_removal
            .get(guid)
            .is_some_and(|at| now.saturating_duration_since(*at) < DEBOUNCE)
        {
            return;
        }
        self.last_removal
            .retain(|_, at| now.saturating_duration_since(*at) < Duration::from_secs(60));
        self.last_removal.insert(guid.to_owned(), now);
        let asked_at = self.query_remove.remove(guid);
        if self.vault_volume.as_deref() == Some(guid) {
            self.clear_vault("the vault drive was removed");
        }
        self.push(Out::Vault(VaultSignal::VolumeRemoved(guid.to_owned())));
        self.vols.remove(guid);
        self.declined.retain(|(_, volume)| volume != guid);
        if let Some(index) = self
            .states
            .iter()
            .position(|s| s.guid.as_deref() == Some(guid))
        {
            self.key_removed(index, asked_at, now);
        }
        self.rearm();
        self.push(Out::Changed);
    }

    fn key_removed(&mut self, index: usize, asked_at: Option<Instant>, now: Instant) {
        let key = self.cfg.drives[index].clone();
        let settings = self.cfg.settings;
        let armed = self.states[index].armed;
        let decision = decide(&LockInputs {
            master: settings.master,
            armed,
            test_mode: settings.test_mode,
            skip_safe_remove: settings.skip_safe_remove,
            query_remove_at: asked_at,
            resumed_at: self.resumed_at,
            display_on_at: self.display_on_at,
            session_locked: self.session_locked,
            now,
        });
        if armed {
            self.act_on(decision, &key);
        }
        self.queue.retain(|q| q.drive != key.id);
        self.states[index].clear_volume();
        self.states[index].removed_at = Some(now);
    }

    fn act_on(&mut self, decision: LockDecision, key: &KeyDrive) {
        match decision {
            LockDecision::Lock => {
                let result = self.locker.lock();
                let real = self.locker.real();
                let line = match &result {
                    Ok(()) if real => format!("{}: lock", key.name),
                    Ok(()) => format!("{}: would-lock", key.name),
                    Err(error) => format!("{}: lock failed: {error}", key.name),
                };
                self.log(line);
                if !real {
                    let text = format!(
                        "SweepLoom would have locked this PC now ({} removed)",
                        key.name
                    );
                    self.push(Out::Notice(text));
                }
            }
            LockDecision::Notice => {
                self.log(format!("{}: would-lock", key.name));
                let text = format!(
                    "Test mode: SweepLoom would have locked this PC now ({} removed)",
                    key.name
                );
                self.push(Out::Notice(text));
            }
            LockDecision::Skip(reason) => self.log(format!("{}: skip({reason})", key.name)),
        }
        if key.lock_vault && matches!(decision, LockDecision::Lock | LockDecision::Notice) {
            self.clear_vault("a key drive was removed");
            self.push(Out::Vault(VaultSignal::KeyRemoved));
        }
    }
}
