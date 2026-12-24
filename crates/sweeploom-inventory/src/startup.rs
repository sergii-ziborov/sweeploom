//! Startup entry model and source dispatch.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::{startup_files, startup_tasks};

#[cfg(windows)]
use super::startup_registry;

/// The mechanism that starts an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StartupSource {
    /// HKCU/HKLM Run value.
    RegistryRun,
    /// HKCU/HKLM RunOnce value.
    RegistryRunOnce,
    /// User or common Startup folder.
    StartupFolder,
    /// Boot or logon scheduled task.
    ScheduledTask,
    /// macOS LaunchAgent.
    LaunchAgent,
    /// freedesktop autostart file.
    DesktopEntry,
    /// Per-user systemd unit.
    SystemdUser,
}

impl StartupSource {
    /// Short label for grouping and details.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::RegistryRun => "Registry · Run",
            Self::RegistryRunOnce => "Registry · RunOnce",
            Self::StartupFolder => "Startup folder",
            Self::ScheduledTask => "Scheduled task",
            Self::LaunchAgent => "LaunchAgent",
            Self::DesktopEntry => "Desktop autostart",
            Self::SystemdUser => "User systemd",
        }
    }
}

/// Who the entry starts for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StartupScope {
    /// Current or named user.
    User,
    /// All users or the operating system.
    System,
    /// The source did not identify a scope.
    Unknown,
}

impl StartupScope {
    /// Short label for grouping and details.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::User => "User",
            Self::System => "System",
            Self::Unknown => "Unknown scope",
        }
    }
}

/// One startup item. An unresolved command is retained, not silently dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupEntry {
    /// Stable identity within this source.
    pub id: String,
    /// Display name or task URI.
    pub name: String,
    /// Startup mechanism.
    pub source: StartupSource,
    /// User or system scope.
    pub scope: StartupScope,
    /// False only when the source explicitly disables the item.
    pub enabled: bool,
    /// Command or resolved target, when readable.
    pub command: Option<String>,
    /// Entry file or resolved executable, when available.
    pub path: Option<PathBuf>,
    /// Source-provided or local diagnostic description.
    pub description: Option<String>,
}

/// A point-in-time startup listing with non-secret source failures.
#[derive(Clone, Debug)]
pub struct StartupReport {
    /// Entries from every supported local source.
    pub entries: Vec<StartupEntry>,
    /// Missing sources are normal; actual read and parse failures appear here.
    pub issues: Vec<String>,
    /// When this snapshot was taken.
    pub captured_at: SystemTime,
}

/// Read startup items without changing registry values, files or tasks.
#[must_use]
pub fn startup_inventory() -> StartupReport {
    let mut entries = Vec::new();
    let mut issues = Vec::new();
    #[cfg(windows)]
    startup_registry::read(&mut entries, &mut issues);
    startup_files::read(&mut entries, &mut issues);
    #[cfg(windows)]
    startup_tasks::read(&mut entries, &mut issues);
    entries.sort_by_cached_key(|entry| (entry.name.to_lowercase(), entry.id.clone()));
    issues.sort();
    issues.dedup();
    StartupReport {
        entries,
        issues,
        captured_at: SystemTime::now(),
    }
}

/// The first executable token of a command line, without its surrounding quotes.
#[must_use]
pub fn first_command(command: &str) -> &str {
    let command = command.trim_start();
    if let Some(rest) = command.strip_prefix('"') {
        return rest.split('"').next().unwrap_or_default();
    }
    command
        .split_once(' ')
        .map_or(command, |(first, _)| first)
        .trim_matches('"')
}

/// An absolute executable path in a command, if it has one.
#[must_use]
pub fn executable_path(command: &str) -> Option<PathBuf> {
    let first = first_command(command);
    let path = Path::new(first);
    (path.is_absolute() || first.as_bytes().get(1) == Some(&b':')).then(|| path.to_owned())
}
