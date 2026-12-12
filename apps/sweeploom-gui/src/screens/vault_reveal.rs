//! Secrets on screen. A revealed value lives here, in `Zeroizing`, until its timer runs out, the
//! selection changes, the screen changes, the window loses focus or the vault locks. While any
//! secret is on screen the main window is excluded from screen capture (A.8).

use std::time::{Duration, Instant};

use zeroize::Zeroizing;

/// Turns capture exclusion on or off for a window; false when it could not be changed.
pub(crate) type CaptureHook = fn(isize, bool) -> bool;

struct Shown {
    name: String,
    field: String,
    value: Zeroizing<String>,
    until: Instant,
}

/// The revealed fields and the capture state.
pub(crate) struct Revealed {
    shown: Vec<Shown>,
    capture_on: bool,
    hook: CaptureHook,
}

impl Default for Revealed {
    fn default() -> Self {
        Self {
            shown: Vec::new(),
            capture_on: false,
            hook: sweeploom_oskit::capture::exclude,
        }
    }
}

impl Revealed {
    /// With another capture function, for tests.
    #[cfg(test)]
    pub(crate) fn with_hook(hook: CaptureHook) -> Self {
        Self {
            hook,
            ..Self::default()
        }
    }

    /// Show `value` for `secs` seconds from `now`. A second reveal of the same field renews it.
    pub(crate) fn show(
        &mut self,
        (name, field): (&str, &str),
        value: Zeroizing<String>,
        secs: u32,
        now: Instant,
    ) {
        self.hide(name, field);
        self.shown.push(Shown {
            name: name.to_owned(),
            field: field.to_owned(),
            value,
            until: now + Duration::from_secs(u64::from(secs)),
        });
    }

    /// The revealed value of a field.
    #[must_use]
    pub(crate) fn get(&self, name: &str, field: &str) -> Option<&str> {
        self.shown
            .iter()
            .find(|item| item.name == name && item.field == field)
            .map(|item| item.value.as_str())
    }

    /// Hide one field.
    pub(crate) fn hide(&mut self, name: &str, field: &str) {
        self.shown
            .retain(|item| !(item.name == name && item.field == field));
    }

    /// Hide everything (selection change, tab change, focus loss, lock).
    pub(crate) fn clear(&mut self) {
        self.shown.clear();
    }

    /// Hide what ran out of time. True when something was hidden.
    pub(crate) fn expire(&mut self, now: Instant) -> bool {
        let before = self.shown.len();
        self.shown.retain(|item| item.until > now);
        self.shown.len() != before
    }

    /// Time until the next field hides itself.
    #[must_use]
    pub(crate) fn next_due(&self, now: Instant) -> Option<Duration> {
        self.shown
            .iter()
            .map(|item| item.until.saturating_duration_since(now))
            .min()
    }

    /// How many fields are revealed.
    #[must_use]
    pub(crate) fn count(&self) -> usize {
        self.shown.len()
    }

    /// Follow the counter of secrets on screen: capture exclusion is on exactly while `secrets > 0`
    /// and the setting allows it. Returns true when the state changed.
    pub(crate) fn sync_capture(
        &mut self,
        hwnd: Option<isize>,
        allowed: bool,
        secrets: usize,
    ) -> bool {
        let want = allowed && secrets > 0;
        if want == self.capture_on {
            return false;
        }
        let Some(hwnd) = hwnd else {
            return false;
        };
        (self.hook)(hwnd, want);
        self.capture_on = want;
        true
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    static CALLS: Mutex<Vec<(isize, bool)>> = Mutex::new(Vec::new());

    fn record(hwnd: isize, on: bool) -> bool {
        CALLS.lock().unwrap().push((hwnd, on));
        true
    }

    #[test]
    fn a_revealed_value_hides_when_its_time_is_up() {
        let mut shown = Revealed::default();
        let t0 = Instant::now();
        shown.show(("a", "password"), Zeroizing::new("pw".into()), 20, t0);
        assert_eq!(shown.get("a", "password"), Some("pw"));
        assert!(!shown.expire(t0 + Duration::from_secs(19)));
        assert_eq!(shown.next_due(t0), Some(Duration::from_secs(20)));
        assert!(shown.expire(t0 + Duration::from_secs(20)));
        assert_eq!(shown.get("a", "password"), None);
    }

    #[test]
    fn clear_hides_every_field_at_once() {
        let mut shown = Revealed::default();
        let now = Instant::now();
        shown.show(("a", "x"), Zeroizing::new("1".into()), 20, now);
        shown.show(("b", "y"), Zeroizing::new("2".into()), 20, now);
        assert_eq!(shown.count(), 2);
        shown.clear();
        assert_eq!(shown.count(), 0);
    }

    #[test]
    fn capture_follows_the_counter_and_the_setting() {
        CALLS.lock().unwrap().clear();
        let mut shown = Revealed::with_hook(record);
        assert!(!shown.sync_capture(Some(7), true, 0), "nothing on screen");
        assert!(shown.sync_capture(Some(7), true, 2));
        assert!(
            !shown.sync_capture(Some(7), true, 1),
            "still on, no new call"
        );
        assert!(shown.sync_capture(Some(7), true, 0));
        assert!(
            !shown.sync_capture(Some(7), false, 3),
            "setting off, never on"
        );
        assert!(!shown.sync_capture(None, true, 3), "no window yet");
        assert_eq!(*CALLS.lock().unwrap(), vec![(7, true), (7, false)]);
    }
}
