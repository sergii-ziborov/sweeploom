//! Global hotkey for Quick fill. Windows and macOS only.
//!
//! The OS delivers the key on the UI thread's message loop. The handler grabs
//! the foreground window before SweepLoom can take focus, then queues it.

use sweeploom_autofill::Window;

/// One hotkey press: the window that was in front, when it could be read.
pub(crate) struct Press(pub Option<Window>);

/// Turn the typed hotkey into the syntax the OS crate accepts.
///
/// `Win`, `Windows` and `Cmd` become `Super`. At least one modifier is needed,
/// so a plain letter never steals typing from every program.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
pub(crate) fn normalize(text: &str) -> Result<String, String> {
    let tokens: Vec<&str> = text.split('+').map(str::trim).collect();
    if tokens.iter().any(|token| token.is_empty()) {
        return Err("Type a hotkey such as Ctrl+Alt+P.".to_owned());
    }
    if tokens.len() < 2 {
        return Err("Add a modifier: Ctrl, Alt, Shift or Win.".to_owned());
    }
    let mapped: Vec<String> = tokens
        .iter()
        .map(|token| match token.to_ascii_lowercase().as_str() {
            "win" | "windows" | "cmd" | "command" | "super" => "super".to_owned(),
            "return" => "enter".to_owned(),
            _ => (*token).to_owned(),
        })
        .collect();
    Ok(mapped.join("+"))
}

#[cfg(any(windows, target_os = "macos"))]
mod native {
    use std::collections::VecDeque;
    use std::sync::{Mutex, Once, OnceLock};

    use eframe::egui;
    use global_hotkey::hotkey::HotKey;
    use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

    use super::{Press, normalize};

    struct Bridge {
        presses: Mutex<VecDeque<Press>>,
        wake: OnceLock<egui::Context>,
    }

    fn bridge() -> &'static Bridge {
        static BRIDGE: OnceLock<Bridge> = OnceLock::new();
        BRIDGE.get_or_init(|| Bridge {
            presses: Mutex::new(VecDeque::new()),
            wake: OnceLock::new(),
        })
    }

    fn push(window: Option<sweeploom_autofill::Window>) {
        if let Ok(mut queue) = bridge().presses.lock() {
            // A held key must not pile up requests.
            if queue.len() < 4 {
                queue.push_back(Press(window));
            }
        }
        if let Some(ctx) = bridge().wake.get() {
            ctx.request_repaint();
        }
    }

    /// Parse the user-facing text, for example `Ctrl+Alt+P` or `Win+Shift+F12`.
    pub(super) fn parse(text: &str) -> Result<HotKey, String> {
        let normal = normalize(text)?;
        normal.parse::<HotKey>().map_err(|_| {
            "Unrecognized hotkey. Use modifiers and one key, for example Ctrl+Alt+P.".to_owned()
        })
    }

    /// The registered hotkey. Lives on the UI thread, which owns the message loop.
    #[derive(Default)]
    pub struct Hotkey {
        manager: Option<GlobalHotKeyManager>,
        active: Option<(HotKey, String)>,
        error: Option<String>,
    }

    impl Hotkey {
        /// Text of the registered hotkey.
        pub fn label(&self) -> Option<&str> {
            self.active.as_ref().map(|(_, label)| label.as_str())
        }

        /// Why the last register attempt failed.
        pub fn error(&self) -> Option<&str> {
            self.error.as_deref()
        }

        /// Register `text`. A failure keeps the previous hotkey.
        pub fn set(&mut self, ctx: &egui::Context, text: &str) -> Result<(), String> {
            let result = self.register(ctx, text);
            self.error = result.as_ref().err().cloned();
            result
        }

        /// Release the hotkey.
        pub fn clear(&mut self) {
            if let (Some(manager), Some((key, _))) = (&self.manager, self.active.take()) {
                let _ = manager.unregister(key);
            }
            self.error = None;
        }

        fn register(&mut self, ctx: &egui::Context, text: &str) -> Result<(), String> {
            let key = parse(text)?;
            if self.active.as_ref().is_some_and(|(old, _)| *old == key) {
                return Ok(());
            }
            install(ctx);
            if self.manager.is_none() {
                self.manager = Some(GlobalHotKeyManager::new().map_err(|error| error.to_string())?);
            }
            let Some(manager) = &self.manager else {
                return Err("Global hotkeys are not available.".to_owned());
            };
            manager.register(key).map_err(|error| {
                format!(
                    "Could not register {}: {error}. Another program may use it.",
                    text.trim()
                )
            })?;
            if let Some((old, _)) = self.active.take() {
                let _ = manager.unregister(old);
            }
            self.active = Some((key, text.trim().to_owned()));
            Ok(())
        }
    }

    /// Take the oldest queued press.
    pub fn poll() -> Option<Press> {
        bridge().presses.lock().ok()?.pop_front()
    }

    fn install(ctx: &egui::Context) {
        static ONCE: Once = Once::new();
        let _ = bridge().wake.set(ctx.clone());
        ONCE.call_once(|| {
            GlobalHotKeyEvent::set_event_handler(Some(|event: GlobalHotKeyEvent| {
                if event.state() == HotKeyState::Pressed {
                    push(sweeploom_autofill::foreground());
                }
            }));
        });
    }

    #[cfg(test)]
    mod tests {
        use super::parse;

        #[test]
        fn accepted_forms() {
            for text in [
                "Ctrl+Alt+P",
                "ctrl + shift + f24",
                "Win+Shift+F12",
                "Cmd+1",
                "Alt+Space",
            ] {
                assert!(parse(text).is_ok(), "{text}");
            }
        }

        #[test]
        fn rejected_forms() {
            for text in ["P", "", "Ctrl+", "Ctrl+Alt+Nope", "Ctrl+P+Alt"] {
                assert!(parse(text).is_err(), "{text}");
            }
        }
    }
}

#[cfg(any(windows, target_os = "macos"))]
pub use native::{Hotkey, poll};

/// Placeholder when the OS has no hotkey backend.
#[cfg(not(any(windows, target_os = "macos")))]
#[derive(Default)]
pub struct Hotkey {}

#[cfg(not(any(windows, target_os = "macos")))]
impl Hotkey {
    /// Never registered here.
    pub fn label(&self) -> Option<&str> {
        None
    }

    /// No error to show.
    pub fn error(&self) -> Option<&str> {
        None
    }

    /// Always refused.
    pub fn set(&mut self, _ctx: &eframe::egui::Context, _text: &str) -> Result<(), String> {
        Err("Global hotkeys are available on Windows and macOS.".to_owned())
    }

    /// Nothing to release.
    pub fn clear(&mut self) {}
}

/// No presses on this OS.
#[cfg(not(any(windows, target_os = "macos")))]
pub fn poll() -> Option<Press> {
    None
}

#[cfg(test)]
mod tests {
    use super::normalize;

    #[test]
    fn windows_key_aliases_become_super() {
        assert_eq!(normalize("Win + Shift+K").unwrap(), "super+Shift+K");
        assert_eq!(normalize("Cmd+1").unwrap(), "super+1");
    }

    #[test]
    fn needs_a_modifier_and_a_key() {
        assert!(normalize("P").is_err());
        assert!(normalize("Ctrl+").is_err());
        assert!(normalize("").is_err());
        assert_eq!(normalize("Ctrl+Alt+P").unwrap(), "Ctrl+Alt+P");
    }
}
