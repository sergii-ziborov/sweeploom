//! Timeline preferences. Missing or unknown values fall back to the defaults, so
//! an older `prefs.json` neither loses its theme nor turns the timeline off.

// The labels and choices are for the Settings pane (package R2).
#![allow(dead_code)]

use std::time::Duration;

/// How far back the timeline reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RewindWindow {
    /// One minute.
    Min1,
    /// Five minutes.
    Min5,
    /// Thirty minutes.
    Min30,
    /// Ten minutes. Last, so an unknown saved value lands here.
    #[serde(other)]
    Min10,
}

impl RewindWindow {
    /// Choices in display order.
    pub const ALL: [Self; 4] = [Self::Min1, Self::Min5, Self::Min10, Self::Min30];

    /// The window as a duration.
    #[must_use]
    pub const fn duration(self) -> Duration {
        Duration::from_secs(match self {
            Self::Min1 => 60,
            Self::Min5 => 300,
            Self::Min10 => 600,
            Self::Min30 => 1800,
        })
    }

    /// Label for the chip and Settings.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Min1 => "1 min",
            Self::Min5 => "5 min",
            Self::Min10 => "10 min",
            Self::Min30 => "30 min",
        }
    }
}

/// Hard cap on the timeline's memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RewindCap {
    /// 16 MB.
    Mb16,
    /// 64 MB.
    Mb64,
    /// 32 MB. Last, so an unknown saved value lands here.
    #[serde(other)]
    Mb32,
}

impl RewindCap {
    /// Choices in display order.
    pub const ALL: [Self; 3] = [Self::Mb16, Self::Mb32, Self::Mb64];

    /// The cap in bytes.
    #[must_use]
    pub const fn bytes(self) -> usize {
        (match self {
            Self::Mb16 => 16,
            Self::Mb32 => 32,
            Self::Mb64 => 64,
        }) << 20
    }

    /// Label for Settings.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Mb16 => "16 MB",
            Self::Mb32 => "32 MB",
            Self::Mb64 => "64 MB",
        }
    }
}

/// What the timeline does when the window hides to the tray.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrayMode {
    /// Keep history and keep recording in the tray: one light sample every 30 s.
    /// Lock and sleep notifications on Windows still clear it (`rewind::on_power`).
    Keep,
    /// Drop everything recorded so far. Last, so an unknown saved value lands
    /// here, the choice that never keeps data.
    #[serde(other)]
    Clear,
}

/// The "Timeline" settings.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct RewindPrefs {
    /// Record and offer the timeline.
    pub enabled: bool,
    /// How far back.
    pub window: RewindWindow,
    /// Memory cap.
    pub cap: RewindCap,
    /// Draw the bar on timeline screens.
    pub show_bar: bool,
    /// Keep or clear when the window hides to the tray.
    pub tray: TrayMode,
}

impl Default for RewindPrefs {
    fn default() -> Self {
        Self {
            enabled: true,
            window: RewindWindow::Min10,
            cap: RewindCap::Mb32,
            show_bar: true,
            tray: if cfg!(windows) {
                TrayMode::Keep
            } else {
                TrayMode::Clear
            },
        }
    }
}

impl RewindPrefs {
    /// True when the timeline is on and keeps recording while the window is in
    /// the tray (In the tray = Keep). Then the tray is sampled for the timeline
    /// alone, whatever Watch's settings say.
    #[must_use]
    pub fn records_in_tray(&self) -> bool {
        self.enabled && self.tray == TrayMode::Keep
    }

    /// Window as a duration.
    #[must_use]
    pub const fn duration(&self) -> Duration {
        self.window.duration()
    }

    /// Cap in bytes.
    #[must_use]
    pub const fn bytes(&self) -> usize {
        self.cap.bytes()
    }

    /// Window label.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        self.window.label()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_and_unknown_values_take_the_defaults() {
        let none: RewindPrefs = serde_json::from_str("{}").expect("empty");
        assert_eq!(none, RewindPrefs::default());
        let odd: RewindPrefs =
            serde_json::from_str(r#"{"window":"week","cap":"huge","tray":"nap"}"#).expect("odd");
        assert_eq!(
            odd,
            RewindPrefs {
                tray: TrayMode::Clear,
                ..RewindPrefs::default()
            }
        );
        let set: RewindPrefs = serde_json::from_str(
            r#"{"window":"min30","cap":"mb64","tray":"keep","enabled":false}"#,
        )
        .expect("set");
        assert_eq!(
            (set.window, set.cap, set.tray),
            (RewindWindow::Min30, RewindCap::Mb64, TrayMode::Keep)
        );
        assert!(!set.enabled && set.show_bar);
        assert_eq!(set.duration(), Duration::from_secs(1800));
        assert_eq!(set.bytes(), 64 << 20);
    }

    #[test]
    fn old_prefs_files_without_the_field_still_load() {
        let prefs: crate::prefs::Prefs =
            serde_json::from_str(r#"{"theme":"dark","ui_scale":1.0,"tray_enabled":true}"#)
                .expect("old");
        assert_eq!(prefs.rewind, RewindPrefs::default());
    }
}
