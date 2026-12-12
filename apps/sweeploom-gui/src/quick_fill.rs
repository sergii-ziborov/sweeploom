//! Quick fill state. A hotkey press captures the window in front, ranks the
//! vault logins against it and either types at once or opens the picker.
//! The picker never holds a password. Secrets live only in worker threads.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use eframe::egui;
use sweeploom_autofill::{Target, Window, elevated_mismatch};
use sweeploom_vault::Layout;

use crate::prefs::Prefs;
use crate::quick_fill_hotkey::Hotkey;
use crate::quick_fill_job::Finished;
use crate::quick_fill_match::{Ranked, Resolved, rank, remember_rule};
use crate::screens::ClipHold;

/// The rule of the last window the picker captured, and when.
static LAST_CAPTURE: Mutex<Option<(Instant, String)>> = Mutex::new(None);
/// 0 unknown, 1 Windows Hello can be used, 2 it cannot (set by the Vault screen).
static HELLO: AtomicU8 = AtomicU8::new(0);

/// The rule for the window captured at most `max_age` ago, for "Use last window" in the Vault.
#[must_use]
pub(crate) fn last_rule(max_age: Duration) -> Option<String> {
    let last = LAST_CAPTURE.lock().unwrap_or_else(PoisonError::into_inner);
    last.as_ref()
        .filter(|(at, _)| at.elapsed() <= max_age)
        .map(|(_, rule)| rule.clone())
}

/// The Vault screen tells Quick fill whether Windows Hello works on this PC.
pub(crate) fn set_hello_supported(yes: bool) {
    HELLO.store(if yes { 1 } else { 2 }, Ordering::Relaxed);
}

fn hello_supported() -> bool {
    HELLO.load(Ordering::Relaxed) == 1
}

/// Whether this build and OS can offer Quick fill at all.
#[must_use]
pub(crate) const fn available() -> bool {
    !crate::edition::STORE && crate::tray::is_supported()
}

/// What the picker shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// The vault is locked: ask for the passphrase.
    Unlock,
    /// List logins.
    List,
}

/// One open or suspended picker. No passwords in here.
pub(crate) struct Picker {
    pub window: Option<Window>,
    pub target: Option<Target>,
    /// True when the target is certain enough to type into without asking.
    pub trusted: bool,
    pub elevated: bool,
    /// Rule offered by "Remember for ...".
    pub rule: Option<String>,
    pub mode: Mode,
    pub items: Vec<Ranked>,
    pub search: String,
    pub selected: usize,
    /// The user's own choice of the remember box, for one login.
    pub remember: Option<(String, bool)>,
    pub passphrase: String,
    /// Windows Hello can open the vault: it works here and this PC has a slot.
    pub hello: bool,
    pub error: Option<String>,
    pub working: bool,
    /// False while a fill job types, so focus can return to the target.
    pub open: bool,
    pub focused: bool,
    /// Focus requests sent since the picker (re)opened. Windows may refuse one.
    pub focus_tries: u8,
    /// The picker held the keyboard at least once since it (re)opened.
    pub had_focus: bool,
}

impl Picker {
    pub(crate) fn new(window: Option<Window>, resolved: Option<Resolved>) -> Self {
        let trusted = resolved.as_ref().is_some_and(|resolved| resolved.direct);
        let target = resolved.map(|resolved| resolved.target);
        let elevated = window
            .as_ref()
            .is_some_and(|window| elevated_mismatch(window.pid));
        let rule = target.as_ref().and_then(remember_rule);
        if let Some(rule) = &rule {
            *LAST_CAPTURE.lock().unwrap_or_else(PoisonError::into_inner) =
                Some((Instant::now(), rule.clone()));
        }
        Self {
            rule,
            window,
            target,
            trusted,
            elevated,
            mode: Mode::List,
            items: Vec::new(),
            search: String::new(),
            selected: 0,
            remember: None,
            passphrase: String::new(),
            hello: false,
            error: None,
            working: false,
            open: true,
            focused: false,
            focus_tries: 0,
            had_focus: false,
        }
    }

    /// Ask for the keyboard again, as if the picker had just opened.
    pub(crate) fn refocus(&mut self) {
        self.focused = false;
        self.focus_tries = 0;
        self.had_focus = false;
    }

    /// Windows can refuse a focus request, which leaves Esc going to another
    /// window. Ask again for about a second. Once the picker had the keyboard,
    /// losing it to another window closes the list, like a menu. True = close.
    pub(crate) fn claim_focus(&mut self, ctx: &egui::Context, first: bool) -> bool {
        const TRIES: u8 = 10;
        let has_focus = ctx.input(|input| input.viewport().focused) == Some(true);
        if has_focus {
            self.had_focus = true;
        } else if self.had_focus {
            return self.mode == Mode::List && !self.working;
        }
        if first || (!has_focus && self.focus_tries < TRIES) {
            self.focused = true;
            self.focus_tries = self.focus_tries.saturating_add(1);
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        false
    }

    /// Read the session and rank the logins. A locked vault asks for the passphrase.
    pub(crate) fn load(&mut self) {
        self.error = None;
        let layout = Layout::current();
        match layout.load_session_with(crate::quick_fill_job::seal().as_ref()) {
            Ok(Some((folder, dek))) => match sweeploom_vault::logins(&folder, &dek) {
                Ok(views) => {
                    self.items = rank(views, self.target.as_ref());
                    self.mode = Mode::List;
                    self.selected = 0;
                    let _ = layout.touch();
                }
                Err(error) => self.error = Some(error.to_string()),
            },
            Ok(None) => {
                self.mode = Mode::Unlock;
                self.hello = hello_supported() && crate::quick_fill_job::hello_slot_here(&layout);
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }
}

/// Quick fill on the app: hotkey, picker, running job and clipboard timer.
pub(crate) struct QuickFill {
    pub(crate) hotkey: Hotkey,
    /// Text in the Settings hotkey box.
    pub(crate) hotkey_text: String,
    pub(crate) picker: Option<Picker>,
    pub(crate) job: Option<Receiver<Result<Finished, String>>>,
    pub(crate) unlock: Option<Receiver<Result<(), String>>>,
    pub(crate) clip: Option<ClipHold>,
    pub(crate) applied: Option<(bool, String)>,
    pub(crate) tip: Option<Option<String>>,
}

impl QuickFill {
    pub(crate) fn new(prefs: &Prefs) -> Self {
        Self {
            hotkey: Hotkey::default(),
            hotkey_text: prefs.quick_fill_hotkey.clone(),
            picker: None,
            job: None,
            unlock: None,
            clip: None,
            applied: None,
            tip: None,
        }
    }

    /// Register or release the hotkey so it matches the preferences.
    pub(crate) fn sync(&mut self, ctx: &egui::Context, prefs: &Prefs) {
        let on = available() && prefs.quick_fill;
        let same = self
            .applied
            .as_ref()
            .is_some_and(|(was, text)| *was == on && *text == prefs.quick_fill_hotkey);
        if same {
            return;
        }
        self.applied = Some((on, prefs.quick_fill_hotkey.clone()));
        if on {
            let _ = self.hotkey.set(ctx, &prefs.quick_fill_hotkey);
        } else {
            self.hotkey.clear();
        }
    }

    /// Register the text in the Settings box. True when it is now the hotkey.
    pub(crate) fn apply_hotkey(&mut self, ctx: &egui::Context, prefs: &mut Prefs) -> bool {
        let text = self.hotkey_text.trim().to_owned();
        if self.hotkey.set(ctx, &text).is_err() {
            return false;
        }
        self.applied = Some((available() && prefs.quick_fill, text.clone()));
        prefs.quick_fill_hotkey = text;
        true
    }
}

impl Drop for QuickFill {
    fn drop(&mut self) {
        if let Some(hold) = self.clip.take() {
            hold.release();
        }
    }
}

/// Viewport id of the picker window.
#[must_use]
pub(crate) fn picker_viewport() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("sweeploom-quick-fill")
}
