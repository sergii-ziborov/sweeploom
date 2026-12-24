//! Startup folders, LaunchAgents, freedesktop autostart and user systemd units.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use super::startup::{StartupEntry, StartupScope, StartupSource, first_command};

const READ_MAX: u64 = 64 * 1024;
const ENTRIES_MAX: usize = 256;

#[derive(Clone, Copy)]
enum Kind {
    Startup,
    Plist,
    Desktop,
    Systemd,
}

impl Kind {
    fn source(self) -> StartupSource {
        match self {
            Self::Startup => StartupSource::StartupFolder,
            Self::Plist => StartupSource::LaunchAgent,
            Self::Desktop => StartupSource::DesktopEntry,
            Self::Systemd => StartupSource::SystemdUser,
        }
    }
}

fn dirs_to_read() -> Vec<(PathBuf, Kind, StartupScope)> {
    let mut out = Vec::new();
    if cfg!(windows) {
        if let Some(roaming) = dirs::config_dir() {
            out.push((
                roaming.join(r"Microsoft\Windows\Start Menu\Programs\Startup"),
                Kind::Startup,
                StartupScope::User,
            ));
        }
        if let Some(program_data) = std::env::var_os("PROGRAMDATA") {
            out.push((
                PathBuf::from(program_data).join(r"Microsoft\Windows\Start Menu\Programs\StartUp"),
                Kind::Startup,
                StartupScope::System,
            ));
        }
    } else if let Some(home) = dirs::home_dir() {
        if cfg!(target_os = "macos") {
            out.push((
                home.join("Library/LaunchAgents"),
                Kind::Plist,
                StartupScope::User,
            ));
        } else {
            out.push((
                home.join(".config/autostart"),
                Kind::Desktop,
                StartupScope::User,
            ));
            out.push((
                home.join(".config/systemd/user"),
                Kind::Systemd,
                StartupScope::User,
            ));
        }
    }
    out
}

fn head(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(READ_MAX)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub(super) fn read(entries: &mut Vec<StartupEntry>, issues: &mut Vec<String>) {
    for (dir, kind, scope) in dirs_to_read() {
        let listing = match fs::read_dir(&dir) {
            Ok(listing) => listing,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                issues.push(format!("{}: folder unavailable", dir.display()));
                continue;
            }
        };
        for item in listing.take(ENTRIES_MAX) {
            let item = match item {
                Ok(item) => item,
                Err(_) => {
                    issues.push(format!("{}: an entry could not be read", dir.display()));
                    continue;
                }
            };
            let path = item.path();
            let name = item.file_name().to_string_lossy().into_owned();
            if name.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            match item.metadata() {
                Ok(metadata) if !metadata.is_file() => continue,
                Ok(_) => {}
                Err(_) => {
                    issues.push(format!("{}: metadata unavailable", path.display()));
                    continue;
                }
            }
            let mut description = None;
            let command = match head(&path) {
                Ok(bytes) => target(&path, &bytes, kind),
                Err(_) => {
                    description = Some("The startup entry could not be read.".to_owned());
                    issues.push(format!("{name}: contents unavailable"));
                    None
                }
            };
            if kind.source() == StartupSource::StartupFolder
                && path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
                && command.is_none()
            {
                description = Some("The shortcut target could not be resolved.".to_owned());
            }
            entries.push(StartupEntry {
                id: format!("folder:{}", path.display().to_string().to_lowercase()),
                name,
                source: kind.source(),
                scope,
                enabled: true,
                command,
                path: Some(path),
                description,
            });
        }
    }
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
        Kind::Startup if matches!(ext.as_str(), "cmd" | "bat") => script_command(&text),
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

fn script_command(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|line| {
            let lower = line.to_ascii_lowercase();
            !line.is_empty()
                && !lower.starts_with("@echo")
                && !lower.starts_with("rem")
                && !line.starts_with("::")
        })
        .map(|line| first_command(line.trim_start_matches('@')).to_owned())
}

/// A bounded scan of a shortcut for its first absolute executable path.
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
        .map(|byte| {
            if byte.is_ascii_graphic() || *byte == b' ' {
                *byte as char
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_use_the_first_real_command() {
        assert_eq!(
            script_command("@echo off\nrem comment\n@\"C:\\Apps\\start.cmd\" --quiet").as_deref(),
            Some("C:\\Apps\\start.cmd")
        );
    }

    #[test]
    fn unresolved_shortcuts_are_not_invented() {
        assert_eq!(
            target(Path::new("bad.lnk"), b"not a shortcut", Kind::Startup),
            None
        );
    }
}
