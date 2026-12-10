//! Grading and normalising startup entries (W.3 `file.autostart`).
//!
//! An entry is Low when its program sits under an install root (the common
//! folders, or the roots of an allowlist entry), Medium otherwise. An entry
//! that runs its payload through a Windows tool (`powershell -enc ...`,
//! `rundll32 x.dll,Start`) is graded by what it passes to the tool, not by
//! the tool's own folder.

use crate::watch::allow::{ENTRIES, Root};
use crate::watch::cmdline;
use crate::watch::places::{Places, canon_str, file_name, norm_name};
use crate::watch::types::Severity;

/// Tools that run a payload given on their command line.
const LOLBINS: &[&str] = &[
    "powershell",
    "pwsh",
    "cmd",
    "wscript",
    "cscript",
    "mshta",
    "rundll32",
    "regsvr32",
    "conhost",
    "bitsadmin",
    "certutil",
];

/// Replace every dotted version (`159.0.8140.0`) with `*`, so an auto-update
/// that renames an entry or rewrites its path is not a new entry.
pub(super) fn normalize(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while at < chars.len() {
        if !chars[at].is_ascii_digit() {
            out.push(chars[at]);
            at += 1;
            continue;
        }
        let (mut end, mut dots) = (at, 0);
        loop {
            while end < chars.len() && chars[end].is_ascii_digit() {
                end += 1;
            }
            if end + 1 < chars.len() && chars[end] == '.' && chars[end + 1].is_ascii_digit() {
                dots += 1;
                end += 1;
            } else {
                break;
            }
        }
        if dots > 0 {
            out.push('*');
        } else {
            out.extend(&chars[at..end]);
        }
        at = end;
    }
    out
}

/// Under the roots of any allowlist entry, except the developer-tool folders
/// that a user writes to.
fn entry_root(exe: &str, places: &Places) -> bool {
    ENTRIES.iter().flat_map(|entry| entry.roots).any(|root| {
        !matches!(
            root,
            Root::Home(_)
                | Root::Scoop
                | Root::CargoBin
                | Root::Rustup
                | Root::NodeManagers
                | Root::PythonManagers
                | Root::TopDir(_)
        ) && root.contains(exe, places)
    })
}

/// `%APPDATA%`-style variables written in a Run value, expanded.
fn expand(text: &str, places: &Places) -> String {
    let mut out = text.to_lowercase();
    let vars = [
        ("%appdata%", places.roaming.as_deref()),
        ("%localappdata%", places.local.as_deref()),
        ("%userprofile%", Some(places.home.as_str())),
        ("%temp%", places.temp.first().map(String::as_str)),
        ("%tmp%", places.temp.first().map(String::as_str)),
    ];
    for (var, dir) in vars {
        if let Some(dir) = dir {
            out = out.replace(var, dir);
        }
    }
    out
}

/// A path argument in an odd place or Roaming.
fn odd_argument(command: &str, places: &Places) -> bool {
    expand(command, places)
        .split_whitespace()
        .map(|token| token.trim_matches(|c| c == '"' || c == '\'' || c == ','))
        .filter_map(|token| token.split(',').next())
        .filter(|token| token.len() > 3 && token.as_bytes().get(1) == Some(&b':'))
        .map(|token| canon_str(token, places.windows))
        .any(|path| places.odd_place(&path) || places.in_roaming(&path))
}

/// Severity of a startup entry that runs `command` (a Run value, a script's
/// first command or a shortcut's target).
pub(super) fn severity(command: Option<&str>, places: &Places) -> Severity {
    let Some(command) = command else {
        return Severity::Medium;
    };
    let first = super::first_command(command);
    let exe = canon_str(first.trim_matches('"'), places.windows);
    let name = norm_name(file_name(&exe, places.sep()));
    if LOLBINS.contains(&name.as_str()) {
        let lower = command.to_lowercase();
        return if cmdline::scan(&name, &lower).is_some() || odd_argument(command, places) {
            Severity::High
        } else {
            Severity::Medium
        };
    }
    if places.install_root(&exe) || entry_root(&exe, places) {
        Severity::Low
    } else {
        Severity::Medium
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_normalised_in_names_and_paths() {
        assert_eq!(
            normalize("GoogleUpdaterTaskUser159.0.8140.0"),
            "GoogleUpdaterTaskUser*"
        );
        assert_eq!(
            normalize(r"c:\o\OneDrive\26.218.1108.0006\x.exe"),
            r"c:\o\OneDrive\*\x.exe"
        );
        assert_eq!(normalize("app2.exe v10"), "app2.exe v10");
    }

    #[test]
    fn grades_follow_the_program_and_what_it_runs() {
        let places = Places::demo();
        let at = |text: &str| severity(Some(&crate::watch::fixtures::demo(text)), &places);
        assert_eq!(at(r"C:\Program Files\T\t.exe --tray"), Severity::Low);
        assert_eq!(
            at(r"%L%\Google\GoogleUpdater\159.0.1.0\updater.exe --wake"),
            Severity::Low
        );
        assert_eq!(
            at(r"%L%\Microsoft\OneDrive\26.1.2.3\OneDrive.Sync.Service.exe"),
            Severity::Low
        );
        assert_eq!(at(r"~\Downloads\x.exe"), Severity::Medium);
        assert_eq!(
            at(r"C:\Windows\System32\cmd.exe /c echo hi"),
            Severity::Medium
        );
        for bad in [
            r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe -w hidden -c x",
            r"C:\Windows\System32\rundll32.exe %APPDATA%\a.dll,Start",
            r"C:\Windows\System32\wscript.exe %APPDATA%\x.vbs",
            r"C:\Windows\System32\mshta.exe https://x.test/a.hta",
        ] {
            assert_eq!(at(bad), Severity::High, "{bad}");
        }
    }
}
