//! The parts of the tray tooltip, one owner each (D.5). Frozen (Vault P0).
//!
//! Four writers used to overwrite each other. Each now sets its own part here and calls
//! `app_tray::publish`. P0's `publish` still writes today's text for the part that changed;
//! package C replaces it with the composer that joins all parts.

/// What the tooltip is made of.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TrayParts {
    /// CPU and memory meter text, when the meter is on.
    pub meter: Option<String>,
    /// New Watch alerts.
    pub watch_new: usize,
    /// Sync line such as "Syncing Backup-64 42%".
    pub sync: Option<String>,
    /// Vault state: `Some(true)` unlocked, `Some(false)` locked, `None` no vault.
    pub vault: Option<bool>,
    /// Quick Fill hotkey label.
    pub fill_hotkey: Option<String>,
    dirty: u8,
}

/// A part of the tooltip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    /// The meter.
    Meter,
    /// Watch alerts.
    Watch,
    /// The sync line.
    Sync,
    /// The vault state.
    Vault,
    /// The Quick Fill hotkey.
    FillHotkey,
}

impl Part {
    const fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// Tooltip text for `n` new Watch alerts.
#[must_use]
pub(crate) fn watch_text(n: usize) -> String {
    match n {
        0 => "SweepLoom".to_owned(),
        1 => "SweepLoom: 1 new Watch alert".to_owned(),
        n => format!("SweepLoom: {n} new Watch alerts"),
    }
}

impl TrayParts {
    /// Set the meter text and mark it to be written.
    pub(crate) fn set_meter(&mut self, text: Option<String>) {
        self.meter = text;
        self.dirty |= Part::Meter.bit();
    }

    /// Set the Watch count and mark it to be written.
    pub(crate) fn set_watch_new(&mut self, count: usize) {
        self.watch_new = count;
        self.dirty |= Part::Watch.bit();
    }

    /// Set the sync line and mark it to be written.
    #[allow(dead_code)] // Written by Drive Sync (package C).
    pub(crate) fn set_sync(&mut self, text: Option<String>) {
        self.sync = text;
        self.dirty |= Part::Sync.bit();
    }

    /// Set the vault state and mark it to be written.
    #[allow(dead_code)] // Written by the Vault screen (package C).
    pub(crate) fn set_vault(&mut self, unlocked: Option<bool>) {
        self.vault = unlocked;
        self.dirty |= Part::Vault.bit();
    }

    /// Set the hotkey label and mark it to be written.
    pub(crate) fn set_fill_hotkey(&mut self, label: Option<String>) {
        self.fill_hotkey = label;
        self.dirty |= Part::FillHotkey.bit();
    }

    /// The parts set since the last call, in a fixed order. Clears the marks.
    pub(crate) fn take_changed(&mut self) -> Vec<Part> {
        let all = [
            Part::Meter,
            Part::Watch,
            Part::Sync,
            Part::Vault,
            Part::FillHotkey,
        ];
        let changed = all
            .into_iter()
            .filter(|part| self.dirty & part.bit() != 0)
            .collect();
        self.dirty = 0;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_setter_marks_only_its_own_part_and_marks_clear_on_take() {
        let mut parts = TrayParts::default();
        assert!(parts.take_changed().is_empty());
        parts.set_watch_new(2);
        parts.set_fill_hotkey(Some("Ctrl+Alt+P".into()));
        assert_eq!(parts.take_changed(), vec![Part::Watch, Part::FillHotkey]);
        assert!(parts.take_changed().is_empty());
        parts.set_meter(Some("12%".into()));
        parts.set_sync(None);
        parts.set_vault(Some(true));
        assert_eq!(
            parts.take_changed(),
            vec![Part::Meter, Part::Sync, Part::Vault]
        );
        assert_eq!((parts.watch_new, parts.vault), (2, Some(true)));
    }
}
