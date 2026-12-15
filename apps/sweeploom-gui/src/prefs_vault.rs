//! Vault, Drive Sync and tray-style preferences (Vault P0, frozen).
//!
//! `Prefs::load` resets every preference when the file fails to parse, and serde's `default`
//! does not help with a wrong type. So these fields are read one at a time: a value of the
//! wrong type, a negative number or `null` costs only that field, never the theme.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

/// Which tray menu Windows shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrayStyle {
    /// SweepLoom's own panel (Windows default).
    Panel,
    /// The native menu (macOS always; the Windows "Classic" option).
    Native,
    /// Any value this build does not know. `sanitize` replaces it with the platform default.
    #[serde(other)]
    Unknown,
}

impl TrayStyle {
    /// Panel on Windows, the native menu elsewhere.
    #[must_use]
    pub const fn platform_default() -> Self {
        if cfg!(windows) {
            Self::Panel
        } else {
            Self::Native
        }
    }
}

/// Where the one-time "rotate the vault key" card is. It follows the first rewrite of an older
/// vault copy on a drive and is shown once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RotateOffer {
    /// No older copy on a drive was rewritten yet.
    #[default]
    Idle,
    /// One was; the card waits for a person.
    Pending,
    /// The card was answered. It does not come back.
    Done,
}

/// Vault, Drive Sync and tray preferences. Flattened into `prefs.json`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct VaultPrefs {
    /// Auto-lock after this many minutes; 0 means never. One of 0, 5, 15, 30, 60, 240.
    pub vault_idle_min: u32,
    /// Lock when the OS locks or sleeps.
    pub vault_lock_on_os_lock: bool,
    /// Lock when SweepLoom quits.
    pub vault_lock_on_quit: bool,
    /// Clear the clipboard after this many seconds; 10 to 300.
    pub vault_clip_s: u32,
    /// Hide a revealed secret after this many seconds; 5 to 120.
    pub vault_reveal_s: u32,
    /// Hide SweepLoom from screen capture while a secret is shown.
    pub vault_capture_guard: bool,
    /// Warn about passwords older than this many days; 0 means never.
    pub vault_old_days: u32,
    /// Let MCP tools see item titles.
    pub vault_mcp_titles: bool,
    /// Generator: passphrase mode (false is random characters).
    pub gen_words: bool,
    /// Generator: length; 8 to 64.
    pub gen_length: u32,
    /// Generator: upper-case letters.
    pub gen_upper: bool,
    /// Generator: lower-case letters.
    pub gen_lower: bool,
    /// Generator: digits.
    pub gen_digits: bool,
    /// Generator: symbols.
    pub gen_symbols: bool,
    /// Generator: leave out look-alikes.
    pub gen_avoid_ambiguous: bool,
    /// Generator: words in a passphrase; 3 to 10.
    pub gen_word_count: u32,
    /// Start Drive Sync when a configured drive is connected.
    pub drives_auto: bool,
    /// Low-priority disk I/O while syncing.
    pub drives_low_priority: bool,
    /// Keep archived versions for this many days; 1 to 3650.
    pub drives_keep_days: u32,
    /// Allow key drives to lock this PC.
    pub lock_master: bool,
    /// Do not lock when the drive was removed with Safely Remove Hardware.
    pub lock_skip_safe_remove: bool,
    /// Show a notice instead of locking.
    pub lock_test_mode: bool,
    /// Tray menu style.
    pub tray_style: TrayStyle,
    /// The one-time card that offers to rotate the vault key.
    pub rotate_offer: RotateOffer,
}

impl Default for VaultPrefs {
    fn default() -> Self {
        Self {
            vault_idle_min: 30,
            vault_lock_on_os_lock: true,
            vault_lock_on_quit: false,
            vault_clip_s: 30,
            vault_reveal_s: 20,
            vault_capture_guard: true,
            vault_old_days: 365,
            vault_mcp_titles: false,
            gen_words: false,
            gen_length: 20,
            gen_upper: true,
            gen_lower: true,
            gen_digits: true,
            gen_symbols: true,
            gen_avoid_ambiguous: false,
            gen_word_count: 5,
            drives_auto: true,
            drives_low_priority: true,
            drives_keep_days: 30,
            lock_master: true,
            lock_skip_safe_remove: false,
            lock_test_mode: false,
            tray_style: TrayStyle::platform_default(),
            rotate_offer: RotateOffer::Idle,
        }
    }
}

/// `key` from `map`, or `default` when it is missing or has the wrong type.
fn lenient<T: DeserializeOwned>(map: &Map<String, Value>, key: &str, default: T) -> T {
    map.get(key)
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .unwrap_or(default)
}

impl<'de> Deserialize<'de> for VaultPrefs {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let map = Map::<String, Value>::deserialize(deserializer)?;
        let d = Self::default();
        let mut prefs = Self {
            vault_idle_min: lenient(&map, "vault_idle_min", d.vault_idle_min),
            vault_lock_on_os_lock: lenient(&map, "vault_lock_on_os_lock", d.vault_lock_on_os_lock),
            vault_lock_on_quit: lenient(&map, "vault_lock_on_quit", d.vault_lock_on_quit),
            vault_clip_s: lenient(&map, "vault_clip_s", d.vault_clip_s),
            vault_reveal_s: lenient(&map, "vault_reveal_s", d.vault_reveal_s),
            vault_capture_guard: lenient(&map, "vault_capture_guard", d.vault_capture_guard),
            vault_old_days: lenient(&map, "vault_old_days", d.vault_old_days),
            vault_mcp_titles: lenient(&map, "vault_mcp_titles", d.vault_mcp_titles),
            gen_words: lenient(&map, "gen_words", d.gen_words),
            gen_length: lenient(&map, "gen_length", d.gen_length),
            gen_upper: lenient(&map, "gen_upper", d.gen_upper),
            gen_lower: lenient(&map, "gen_lower", d.gen_lower),
            gen_digits: lenient(&map, "gen_digits", d.gen_digits),
            gen_symbols: lenient(&map, "gen_symbols", d.gen_symbols),
            gen_avoid_ambiguous: lenient(&map, "gen_avoid_ambiguous", d.gen_avoid_ambiguous),
            gen_word_count: lenient(&map, "gen_word_count", d.gen_word_count),
            drives_auto: lenient(&map, "drives_auto", d.drives_auto),
            drives_low_priority: lenient(&map, "drives_low_priority", d.drives_low_priority),
            drives_keep_days: lenient(&map, "drives_keep_days", d.drives_keep_days),
            lock_master: lenient(&map, "lock_master", d.lock_master),
            lock_skip_safe_remove: lenient(&map, "lock_skip_safe_remove", d.lock_skip_safe_remove),
            lock_test_mode: lenient(&map, "lock_test_mode", d.lock_test_mode),
            tray_style: lenient(&map, "tray_style", d.tray_style),
            rotate_offer: lenient(&map, "rotate_offer", d.rotate_offer),
        };
        prefs.sanitize();
        Ok(prefs)
    }
}

impl VaultPrefs {
    /// Clamp every number to its allowed range and replace an unknown tray style.
    pub fn sanitize(&mut self) {
        const IDLE: [u32; 6] = [0, 5, 15, 30, 60, 240];
        let wanted = self.vault_idle_min;
        self.vault_idle_min = IDLE
            .into_iter()
            .min_by_key(|choice| choice.abs_diff(wanted))
            .unwrap_or(30);
        self.vault_clip_s = self.vault_clip_s.clamp(10, 300);
        self.vault_reveal_s = self.vault_reveal_s.clamp(5, 120);
        self.gen_length = self.gen_length.clamp(8, 64);
        self.gen_word_count = self.gen_word_count.clamp(3, 10);
        self.drives_keep_days = self.drives_keep_days.clamp(1, 3650);
        if self.tray_style == TrayStyle::Unknown {
            self.tray_style = TrayStyle::platform_default();
        }
    }
}
