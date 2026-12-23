//! Reading startup entries, hosts and proxy settings. Runs only on the
//! "sweeploom-watch-checks" thread; never on the UI thread.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use super::{Hosts, Reading, StartupEntry, first_command};
use crate::watch::memory::ms;

/// Bytes read from the hosts file and from any entry file.
const READ_MAX: u64 = 64 * 1024;
/// Entries per folder.
const ENTRIES_MAX: usize = 256;

/// Read everything this platform has.
pub(crate) fn current() -> Reading {
    Reading {
        startup: Some(
            startup_dirs()
                .iter()
                .flat_map(|(dir, kind)| list(dir, *kind))
                .collect(),
        ),
        run: run_values(),
        hosts: hosts(),
        proxy: proxy(),
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Startup,
    Plist,
    Desktop,
    Systemd,
}

fn startup_dirs() -> Vec<(PathBuf, Kind)> {
    let mut dirs = Vec::new();
    if cfg!(windows) {
        if let Some(roaming) = dirs::config_dir() {
            let dir = roaming.join(r"Microsoft\Windows\Start Menu\Programs\Startup");
            dirs.push((dir, Kind::Startup));
        }
    } else if let Some(home) = dirs::home_dir() {
        if cfg!(target_os = "macos") {
            dirs.push((home.join("Library/LaunchAgents"), Kind::Plist));
        } else {
            dirs.push((home.join(".config/autostart"), Kind::Desktop));
            dirs.push((home.join(".config/systemd/user"), Kind::Systemd));
        }
    }
    dirs
}

fn head(path: &Path) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(READ_MAX)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}

fn list(dir: &Path, kind: Kind) -> Vec<StartupEntry> {
    let Ok(read) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in read.flatten().take(ENTRIES_MAX) {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file()
            || entry
                .file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case("desktop.ini")
        {
            continue;
        }
        let target = head(&path).and_then(|bytes| target(&path, &bytes, kind));
        out.push(StartupEntry {
            name: entry.file_name().to_string_lossy().into_owned(),
            mtime_ms: meta.modified().map_or(0, ms),
            size: meta.len(),
            target,
            path,
        });
    }
    out
}

fn target(path: &Path, bytes: &[u8], kind: Kind) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    let ext = path
        .extension()
        .map(|ext| ext.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let line = |key: &str| {
        text.lines()
            .find_map(|line| line.trim().strip_prefix(key))
            .map(|value| first_command(value).to_owned())
    };
    match kind {
        Kind::Startup if ext == "lnk" => lnk_target(bytes),
        Kind::Startup if matches!(ext.as_str(), "cmd" | "bat") => text
            .lines()
            .map(str::trim)
            .find(|line| {
                let lower = line.to_ascii_lowercase();
                !line.is_empty()
                    && !lower.starts_with("@echo")
                    && !lower.starts_with("rem")
                    && !line.starts_with("::")
            })
            .map(|line| first_command(line.trim_start_matches('@')).to_owned()),
        Kind::Startup => Some(path.to_string_lossy().into_owned()),
        Kind::Plist => {
            let after = text
                .find("<key>ProgramArguments</key>")
                .or_else(|| text.find("<key>Program</key>"))?;
            let rest = &text[after..];
            let start = rest.find("<string>")? + "<string>".len();
            let end = rest[start..].find("</string>")?;
            Some(rest[start..start + end].to_owned())
        }
        Kind::Desktop => line("Exec="),
        Kind::Systemd => line("ExecStart="),
    }
}

/// A crude scan of a shortcut for its first absolute path: UTF-16 first, then ASCII.
fn lnk_target(bytes: &[u8]) -> Option<String> {
    let wide: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    let utf16 = String::from_utf16_lossy(&wide);
    let ascii: String = bytes
        .iter()
        .map(|b| {
            if b.is_ascii_graphic() || *b == b' ' {
                *b as char
            } else {
                '\0'
            }
        })
        .collect();
    [utf16, ascii].iter().find_map(|text| {
        text.split('\0')
            .find(|run| {
                let lower = run.to_ascii_lowercase();
                run.len() > 4
                    && run.as_bytes().get(1) == Some(&b':')
                    && [".exe", ".cmd", ".bat", ".ps1", ".vbs", ".js"]
                        .iter()
                        .any(|ext| lower.ends_with(ext))
            })
            .map(str::to_owned)
    })
}

fn hosts() -> Option<Hosts> {
    let path = if cfg!(windows) {
        let root = std::env::var_os("SystemRoot")
            .map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
        root.join(r"System32\drivers\etc\hosts")
    } else {
        PathBuf::from("/etc/hosts")
    };
    let meta = fs::metadata(&path).ok()?;
    let bytes = head(&path)?;
    let lines = String::from_utf8_lossy(&bytes)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect();
    Some(Hosts {
        size: meta.len(),
        mtime_ms: meta.modified().map_or(0, ms),
        lines,
    })
}

#[cfg(windows)]
fn run_values() -> Option<Vec<(String, String)>> {
    const BASE: &str = r"Software\Microsoft\Windows\CurrentVersion";
    let mut out = Vec::new();
    for sub in ["Run", "RunOnce"] {
        // A missing key is normal (RunOnce is often absent).
        let Ok(key) = windows_registry::CURRENT_USER.open(format!(r"{BASE}\{sub}")) else {
            continue;
        };
        let Ok(values) = key.values() else {
            continue;
        };
        for (name, value) in values.take(ENTRIES_MAX) {
            if let Ok(text) = String::try_from(value) {
                out.push((format!(r"{sub}\{name}"), text));
            }
        }
    }
    Some(out)
}

#[cfg(not(windows))]
fn run_values() -> Option<Vec<(String, String)>> {
    None
}

#[cfg(windows)]
fn proxy() -> Option<(String, String, u32)> {
    let key = windows_registry::CURRENT_USER
        .open(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings")
        .ok()?;
    let server = key.get_string("ProxyServer").unwrap_or_default();
    let pac = key.get_string("AutoConfigURL").unwrap_or_default();
    let enable = key.get_u32("ProxyEnable").unwrap_or(0);
    Some((server, pac, enable))
}

#[cfg(not(windows))]
fn proxy() -> Option<(String, String, u32)> {
    None
}
