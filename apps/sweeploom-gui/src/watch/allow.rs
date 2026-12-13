//! Identity: is this process the program its name claims (spec W.2)?
//!
//! A name alone never earns trust. An allowlist entry matches only when the
//! name is one of its names **and** the canonical exe sits under one of its
//! roots. An unreadable exe (elevated or another user) is never trusted.

use std::collections::HashMap;
use std::sync::OnceLock;

use super::places::Places;

#[path = "allow_list.rs"]
mod list;

pub(crate) use list::ENTRIES;

/// Allowlist groups, a bitset.
pub(crate) mod group {
    pub(crate) const BROWSER: u32 = 1;
    pub(crate) const SYNC_BACKUP: u32 = 1 << 1;
    pub(crate) const P2P_CALLS_GAMES: u32 = 1 << 2;
    pub(crate) const VPN: u32 = 1 << 3;
    pub(crate) const UPDATER: u32 = 1 << 4;
    pub(crate) const IDE_SHELL: u32 = 1 << 5;
    pub(crate) const ARCHIVER: u32 = 1 << 6;
    pub(crate) const PASSWORD_MANAGER: u32 = 1 << 7;
    pub(crate) const WALLET: u32 = 1 << 8;
    pub(crate) const CLOUD_CLI: u32 = 1 << 9;
    pub(crate) const SSH_TOOL: u32 = 1 << 10;
    pub(crate) const OFFICE: u32 = 1 << 11;
    pub(crate) const REMOTE_ACCESS: u32 = 1 << 12;
    pub(crate) const DOCKER_WSL: u32 = 1 << 13;
    pub(crate) const DEV_TOOL: u32 = 1 << 14;
    pub(crate) const PHOTO: u32 = 1 << 15;
    pub(crate) const INTERPRETER: u32 = 1 << 16;
    /// A distinctive name: a copy outside the entry's roots is masquerade.
    pub(crate) const MASQ: u32 = 1 << 17;
    /// Checks for updates or syncs on a rhythm: with a valid signature its
    /// `net.beacon` is a known app's update or poll (Low, grouped).
    pub(crate) const POLLER: u32 = 1 << 18;
}

/// Where an entry's real binary lives. Sub-paths are written with `/`.
#[derive(Clone, Copy, Debug)]
#[allow(clippy::enum_variant_names)] // `SystemRoot` is the spec's name for `%SystemRoot%`.
pub(crate) enum Root {
    /// Both Program Files folders.
    ProgramFiles,
    /// `%SystemRoot%`: System32, SysWOW64, WinSxS, servicing and the OS programs
    /// directly in it; not Tasks, Temp or other user-writable folders.
    SystemRoot,
    /// `%ProgramData%\Microsoft\Windows Defender\Platform`.
    DefenderPlatform,
    /// `%ProgramFiles%\WindowsApps` only, not any folder with that name.
    WindowsApps,
    /// `%LOCALAPPDATA%\Programs\<dir>`; empty means all of Programs.
    LocalPrograms(&'static str),
    /// `%LOCALAPPDATA%\<vendor>`, for Squirrel apps.
    LocalVendor(&'static str),
    /// `%LOCALAPPDATA%\Microsoft\<dir>`.
    MicrosoftLocal(&'static str),
    /// `%APPDATA%\<dir>`.
    Roaming(&'static str),
    /// The Claude desktop app's bundled `claude-code` and its install folder.
    ClaudeDesktop,
    /// `~/<dir>`.
    Home(&'static str),
    /// `%ProgramData%\<dir>`.
    ProgramData(&'static str),
    /// Squirrel's `%LOCALAPPDATA%\<app>\Update.exe`.
    SquirrelUpdate,
    /// A top-level folder on any drive whose name starts with this (`C:\Python312`).
    TopDir(&'static str),
    /// `~/.cargo/bin`.
    CargoBin,
    /// `~/.rustup/toolchains`.
    Rustup,
    /// nvm, fnm and volta.
    NodeManagers,
    /// pyenv, uv, conda, pipx and the python.org per-user install.
    PythonManagers,
    /// Scoop apps and shims.
    Scoop,
    /// Homebrew prefixes.
    Homebrew,
    /// `/Applications` and `~/Applications`.
    Applications,
    /// macOS system folders.
    SystemMac,
    /// `/usr`, `/bin`, `/sbin`, `/opt`, snaps and flatpaks.
    UsrLinux,
}

const NODE: &[Root] = &[
    Root::Roaming("nvm"),
    Root::LocalVendor("nvm"),
    Root::Roaming("fnm"),
    Root::LocalVendor("fnm"),
    Root::LocalVendor("fnm_multishells"),
    Root::LocalVendor("volta"),
    Root::Home(".nvm"),
    Root::Home(".volta"),
    Root::Home(".fnm"),
    Root::Home(".local/share/fnm"),
    Root::Home(".local/state/fnm_multishells"),
];

const PYTHON: &[Root] = &[
    Root::Home(".pyenv"),
    Root::Roaming("uv"),
    Root::LocalVendor("uv"),
    Root::Home(".local/share/uv"),
    Root::LocalPrograms("python"),
    Root::Home("miniconda3"),
    Root::Home("anaconda3"),
    Root::Home("miniforge3"),
    Root::LocalVendor("miniconda3"),
    Root::Home(".conda"),
    Root::Home(".local/pipx"),
    Root::Home("pipx"),
    Root::LocalVendor("pipx"),
    Root::ProgramData("anaconda3"),
    Root::ProgramData("miniconda3"),
    Root::LocalVendor("google/cloud sdk"),
    Root::LocalVendor("hatch"),
    Root::Home(".local/share/hatch"),
    Root::Home(".rye"),
    Root::Home(".pixi"),
    Root::LocalVendor("mise"),
    Root::Home(".local/share/mise"),
];

impl Root {
    /// True when the canonical `exe` is under this root.
    pub(crate) fn contains(self, exe: &str, places: &Places) -> bool {
        let sep = places.sep();
        let at = |dir: &str| super::places::under(exe, dir, sep);
        let sub = |base: &Option<String>, dir: &str| {
            base.as_ref()
                .is_some_and(|base| at(&places.join(base, dir)))
        };
        match self {
            Self::ProgramFiles => places.program_files.iter().any(|dir| at(dir)),
            Self::SystemRoot => places.os_root(exe),
            Self::DefenderPlatform => {
                sub(&places.program_data, "microsoft/windows defender/platform")
            }
            Self::WindowsApps => places.windows_apps(exe),
            Self::LocalPrograms(dir) => sub(
                &places.local,
                format!("programs/{dir}").trim_end_matches('/'),
            ),
            Self::LocalVendor(dir) => sub(&places.local, dir),
            Self::MicrosoftLocal(dir) => sub(&places.local, &format!("microsoft/{dir}")),
            Self::Roaming(dir) => sub(&places.roaming, dir),
            Self::ClaudeDesktop => {
                (sub(&places.local, "claude-data")
                    && exe.contains(&format!("{sep}claude-code{sep}")))
                    || sub(&places.local, "anthropicclaude")
            }
            Self::Home(dir) => at(&places.join(&places.home, dir)),
            Self::ProgramData(dir) => sub(&places.program_data, dir),
            Self::SquirrelUpdate => places.local.as_ref().is_some_and(|local| {
                let app = super::places::parent(exe, sep);
                super::places::parent(app, sep) == local
                    && super::places::file_name(exe, sep) == "update.exe"
            }),
            Self::TopDir(prefix) => {
                let mut parts = exe.split(sep);
                let drive = parts
                    .next()
                    .is_some_and(|part| part.len() == 2 && part.ends_with(':'));
                places.windows && drive && parts.next().is_some_and(|top| top.starts_with(prefix))
            }
            Self::CargoBin => at(&places.join(&places.home, ".cargo/bin")),
            Self::Rustup => at(&places.join(&places.home, ".rustup/toolchains")),
            Self::NodeManagers => NODE.iter().any(|root| root.contains(exe, places)),
            Self::PythonManagers => PYTHON.iter().any(|root| root.contains(exe, places)),
            Self::Scoop => {
                at(&places.join(&places.home, "scoop/apps"))
                    || at(&places.join(&places.home, "scoop/shims"))
                    || sub(&places.program_data, "scoop")
            }
            Self::Homebrew => ["/opt/homebrew", "/usr/local", "/home/linuxbrew/.linuxbrew"]
                .iter()
                .any(|dir| at(dir)),
            Self::Applications => {
                at("/applications") || at(&places.join(&places.home, "applications"))
            }
            Self::SystemMac => ["/system", "/usr", "/sbin", "/bin", "/library/apple"]
                .iter()
                .any(|dir| at(dir)),
            Self::UsrLinux => ["/usr", "/bin", "/sbin", "/opt", "/snap", "/var/lib/flatpak"]
                .iter()
                .any(|dir| at(dir)),
        }
    }
}

/// One allowlist entry.
#[derive(Debug)]
pub(crate) struct Entry {
    /// Short id such as `chrome`.
    pub id: &'static str,
    /// `"verified: <id>"`, for the process card.
    pub label: &'static str,
    /// Image names, lower case, without `.exe`.
    pub names: &'static [&'static str],
    /// Where the real binary lives.
    pub roots: &'static [Root],
    /// `group` bits.
    pub groups: u32,
}

impl Entry {
    /// True when the entry is in any of `groups`.
    pub(crate) fn is(&self, groups: u32) -> bool {
        self.groups & groups != 0
    }
}

/// What a process proved about itself.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Identity {
    /// Name matches an entry AND the canonical exe sits under one of its roots.
    Verified(&'static Entry),
    /// Exe readable, no verified entry.
    Plain,
    /// Exe unreadable (elevated or other user): never allowlisted, never escalated.
    Unverified,
}

impl Identity {
    /// The verified entry is in any of `groups`.
    pub(crate) fn is(self, groups: u32) -> bool {
        matches!(self, Self::Verified(entry) if entry.is(groups))
    }

    /// Verified as entry `id`.
    pub(crate) fn is_id(self, id: &str) -> bool {
        matches!(self, Self::Verified(entry) if entry.id == id)
    }

    /// For the process card.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Verified(entry) => entry.label,
            Self::Plain => "plain",
            Self::Unverified => "unverified",
        }
    }
}

/// Entries that list `name` (normalised: lower case, no `.exe`).
pub(crate) fn entries_named(name: &str) -> &'static [&'static Entry] {
    static INDEX: OnceLock<HashMap<&'static str, Vec<&'static Entry>>> = OnceLock::new();
    let index = INDEX.get_or_init(|| {
        let mut index: HashMap<&'static str, Vec<&'static Entry>> = HashMap::new();
        for entry in ENTRIES {
            for name in entry.names {
                index.entry(name).or_default().push(entry);
            }
        }
        index
    });
    index.get(name).map_or(&[], Vec::as_slice)
}

/// Decide the identity of `name` running from canonical `exe`.
pub(crate) fn identity(name: &str, exe: Option<&str>, places: &Places) -> Identity {
    let Some(exe) = exe else {
        return Identity::Unverified;
    };
    entries_named(name)
        .iter()
        .find(|entry| entry.roots.iter().any(|root| root.contains(exe, places)))
        .map_or(Identity::Plain, |entry| Identity::Verified(entry))
}

/// Map a stored card label back to its static text.
pub(crate) fn label_of(text: &str) -> &'static str {
    ENTRIES
        .iter()
        .map(|entry| entry.label)
        .find(|label| *label == text)
        .unwrap_or(if text == "unverified" {
            "unverified"
        } else {
            "plain"
        })
}
