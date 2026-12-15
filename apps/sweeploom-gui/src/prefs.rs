//! Persisted appearance, power and tray preferences.

use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::time::Duration;

pub use crate::prefs_vault::{RotateOffer, TrayStyle, VaultPrefs};

/// Color theme selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    /// Follow the OS light/dark setting.
    Auto,
    /// Dark palette.
    Dark,
    /// Light palette.
    Light,
    /// Night City: near-black canvas and the red 2077 accent.
    Cyberpunk,
}

impl ThemeMode {
    /// Short label for settings.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Dark => "Dark",
            Self::Light => "Light",
            Self::Cyberpunk => "Cyberpunk",
        }
    }
}

/// How hard SweepLoom works while the window is open.
///
/// Balanced is the default. A missing or unknown value stays Balanced, so an
/// older `prefs.json` does not reset the theme or the tray.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerMode {
    /// Slow samples, and project folders only while Projects is open.
    Low,
    /// Sample every second and measure project folders on any screen.
    High,
    /// A few samples a minute. Project folders only while Projects is open.
    ///
    /// Last, so an unknown saved value lands here instead of wiping prefs.
    #[default]
    #[serde(other)]
    Balanced,
}

impl PowerMode {
    /// Short label for settings.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Balanced => "Balanced",
            Self::High => "High",
        }
    }

    /// How often the process table is refreshed.
    #[must_use]
    pub const fn sample_interval(self) -> Duration {
        match self {
            Self::Low => Duration::from_secs(8),
            Self::Balanced => Duration::from_secs(3),
            Self::High => Duration::from_secs(1),
        }
    }

    /// How often the open window redraws when nothing is scanning.
    #[must_use]
    pub const fn repaint_interval(self) -> Duration {
        match self {
            Self::Low => Duration::from_secs(2),
            Self::Balanced => Duration::from_secs(1),
            Self::High => Duration::from_millis(200),
        }
    }

    /// Project folders measured at once.
    #[must_use]
    pub const fn measure_batch(self) -> usize {
        match self {
            Self::Low | Self::Balanced => 1,
            Self::High => 8,
        }
    }

    /// Low and Balanced walk project folders only on the Projects screen.
    #[must_use]
    pub const fn measures_on_projects_only(self) -> bool {
        !matches!(self, Self::High)
    }

    /// One line under the Settings control.
    #[must_use]
    pub const fn summary(self) -> &'static str {
        match self {
            Self::Low => {
                "Samples every 8 seconds. Project folders are measured one at a time, and only while Projects is open."
            }
            Self::Balanced => {
                "Samples every 3 seconds. Project folders are measured one at a time, and only while Projects is open."
            }
            Self::High => {
                "Samples every second and redraws quickly. Project folders are measured in batches on any screen."
            }
        }
    }
}

/// User-tunable GUI preferences.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Prefs {
    /// Theme.
    pub theme: ThemeMode,
    /// `egui` pixels-per-point. `1.0` is the default size.
    pub ui_scale: f32,
    /// Close hides to the tray instead of quitting.
    pub tray_enabled: bool,
    /// CPU and disk-walk cap. Missing in older files, so it defaults.
    #[serde(default)]
    pub power: PowerMode,
    /// Global hotkey that types a vault login into the window in front.
    #[serde(default = "yes")]
    pub quick_fill: bool,
    /// Hotkey text such as `Ctrl+Alt+P`.
    #[serde(default = "default_hotkey")]
    pub quick_fill_hotkey: String,
    /// Skip the picker when exactly one login matches the window.
    #[serde(default = "yes")]
    pub fill_single_directly: bool,
    /// Keep sampling CPU and RAM for the tray label while hidden.
    #[serde(default = "default_meter")]
    pub tray_meter: bool,
    /// Watch checks traffic, apps and files while the window is open.
    #[serde(default = "yes")]
    pub watch_live: bool,
    /// Watch keeps looking from the tray (light check every 30 s, no file checks).
    #[serde(default)]
    pub watch_background: bool,
    /// Keep CPU, memory, disk and network history while hidden (one reading a minute).
    #[serde(default = "yes")]
    pub metrics_background: bool,
    /// File format version. A missing value means 1; every save writes 2.
    #[serde(default = "v1")]
    pub version: u32,
    /// Vault, Drive Sync and tray-style settings, each read leniently.
    #[serde(flatten, default)]
    pub vault: VaultPrefs,
    /// How Watch lists a trusted agent session's own activity.
    #[serde(default)]
    pub watch_agents: AgentMode,
    /// The rewind timeline.
    #[serde(default)]
    pub rewind: crate::prefs_rewind::RewindPrefs,
}

const fn v1() -> u32 {
    1
}

/// How the Alerts list shows Info alerts of trusted agent sessions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentMode {
    /// One row per alert, under an Info heading.
    Show,
    /// One collapsible row per session.
    #[default]
    Group,
    /// Kept in the history but not listed.
    Quiet,
}

/// Default hotkey text.
pub const DEFAULT_HOTKEY: &str = "Ctrl+Alt+P";

const fn yes() -> bool {
    true
}

fn default_hotkey() -> String {
    DEFAULT_HOTKEY.to_owned()
}

/// The meter is the macOS menu-bar label. Elsewhere it only costs wakeups.
const fn default_meter() -> bool {
    cfg!(target_os = "macos")
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Auto,
            ui_scale: 1.0,
            tray_enabled: true,
            power: PowerMode::Balanced,
            quick_fill: true,
            quick_fill_hotkey: default_hotkey(),
            fill_single_directly: true,
            tray_meter: default_meter(),
            watch_live: true,
            watch_background: false,
            metrics_background: true,
            version: 2,
            vault: VaultPrefs::default(),
            watch_agents: AgentMode::Group,
            rewind: Default::default(),
        }
    }
}

impl Prefs {
    /// Clamp scale to a supported range.
    pub fn sanitize(&mut self) {
        if !self.ui_scale.is_finite() {
            self.ui_scale = 1.0;
        }
        self.ui_scale = self.ui_scale.clamp(0.8, 1.6);
        self.ui_scale = (self.ui_scale * 20.0).round() / 20.0;
        self.vault.sanitize();
    }

    /// Load JSON. Missing or invalid files become defaults.
    #[must_use]
    pub fn load(path: &Path) -> Self {
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut prefs: Prefs = serde_json::from_str(&text).unwrap_or_default();
        prefs.sanitize();
        prefs
    }

    /// Write JSON (format version 2), creating parent directories. The file is replaced
    /// atomically: a crash mid-write leaves the old file, never a truncated one.
    pub fn save(&self, path: &Path) {
        let _ = self.save_with(path, |file, bytes| file.write_all(bytes));
    }

    /// [save](Self::save) through write, which tests use to fail halfway.
    fn save_with(
        &self,
        path: &Path,
        write: impl FnOnce(&mut fs::File, &[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut prefs = self.clone();
        prefs.sanitize();
        prefs.version = 2;
        let text = serde_json::to_string_pretty(&prefs).map_err(io::Error::other)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temp = path.with_extension("json.tmp");
        let result = fs::File::create(&temp)
            .and_then(|mut file| {
                write(&mut file, text.as_bytes())?;
                file.sync_all()
            })
            .and_then(|()| fs::rename(&temp, path));
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    }
}

/// Supported UI scale choices.
pub const SCALE_CHOICES: &[(&str, f32)] = &[
    ("Small", 0.85),
    ("Default", 1.0),
    ("Large", 1.15),
    ("Larger", 1.3),
    ("Huge", 1.5),
];

#[cfg(test)]
#[path = "prefs_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "prefs_vault_tests.rs"]
mod vault_tests;
