//! Places: where an executable or file sits (spec W.2, "Places").
//!
//! Every check runs on a canonical string: lower case, `\\?\` stripped and `\`
//! separators on Windows. Nothing here touches the file system, so rules can
//! call it on the UI thread.

use std::path::Path;

use super::types::Actor;

/// Known folders, canonical, expanded once at start.
#[derive(Clone, Debug, Default)]
pub(crate) struct Places {
    /// Windows path rules (`\`, drive letters, Program Files).
    pub windows: bool,
    /// Home folder.
    pub home: String,
    /// Temp folders.
    pub temp: Vec<String>,
    /// Downloads.
    pub downloads: Option<String>,
    /// `%LOCALAPPDATA%`.
    pub local: Option<String>,
    /// `%APPDATA%` (Roaming).
    pub roaming: Option<String>,
    /// `%ProgramData%`.
    pub program_data: Option<String>,
    /// `%SystemRoot%`.
    pub system_root: Option<String>,
    /// Both Program Files folders.
    pub program_files: Vec<String>,
    /// Documents, Desktop and Pictures (Known Folder Move aware).
    pub docs: Vec<String>,
    /// Named cache folders: INetCache, `~/Library/Caches`, `XDG_CACHE_HOME`.
    pub caches: Vec<String>,
    /// `~/Library/Application Support` on macOS.
    pub support: Option<String>,
    /// Canonical roots of removable, external and optical volumes in use (filled by Watch 2).
    #[allow(dead_code)] // Read by the activity rules once package W2 lands.
    pub removable: Vec<String>,
}

/// Lower case; on Windows also strip `\\?\` and use `\`.
pub(crate) fn canon_str(text: &str, windows: bool) -> String {
    if !windows {
        return text.trim_end_matches('/').to_lowercase();
    }
    let text = if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else {
        text.strip_prefix(r"\\?\").unwrap_or(text).to_owned()
    };
    text.replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

/// `path` is `dir` or inside it.
pub(crate) fn under(path: &str, dir: &str, sep: char) -> bool {
    !dir.is_empty()
        && path.starts_with(dir)
        && (path.len() == dir.len() || path[dir.len()..].starts_with(sep))
}

/// Last component.
pub(crate) fn file_name(path: &str, sep: char) -> &str {
    path.rsplit(sep).next().unwrap_or(path)
}

/// Everything before the last component.
pub(crate) fn parent(path: &str, sep: char) -> &str {
    path.rsplit_once(sep).map_or("", |(head, _)| head)
}

/// Image name without `.exe`, lower case: the key for allowlists.
pub(crate) fn norm_name(name: &str) -> String {
    let lower = name.to_lowercase();
    lower.strip_suffix(".exe").unwrap_or(&lower).to_owned()
}

/// A path component that is a version: `\d+(\.\d+)+` or `app-\d+(\.\d+)*`.
fn version_part(part: &str) -> Option<&'static str> {
    // The Go build cache folder has a random suffix on every run.
    if part.starts_with("go-build") {
        return Some("go-build*");
    }
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let dotted = |text: &str| text.split('.').all(digits);
    if let Some(rest) = part.strip_prefix("app-") {
        return dotted(rest).then_some("app-*");
    }
    (part.contains('.') && dotted(part)).then_some("*")
}

/// Replace version components with `*`, so an auto-update keeps its key.
pub(crate) fn normalize_versions(path: &str, sep: char) -> String {
    let parts: Vec<&str> = path
        .split(sep)
        .map(|part| version_part(part).unwrap_or(part))
        .collect();
    parts.join(&sep.to_string())
}

/// Dedupe key of an actor: canonical exe with versions normalised, else the name.
pub(crate) fn actor_key(actor: &Actor, windows: bool) -> String {
    let sep = if windows { '\\' } else { '/' };
    match &actor.exe {
        Some(exe) => normalize_versions(&canon_str(&exe.to_string_lossy(), windows), sep),
        None => norm_name(&actor.name),
    }
}

impl Places {
    /// Path separator.
    pub(crate) fn sep(&self) -> char {
        if self.windows { '\\' } else { '/' }
    }

    /// Canonical form of a path.
    pub(crate) fn canon(&self, path: &Path) -> String {
        canon_str(&path.to_string_lossy(), self.windows)
    }

    /// `base` + `sub`, where `sub` is written with `/`.
    pub(crate) fn join(&self, base: &str, sub: &str) -> String {
        if sub.is_empty() {
            return base.to_owned();
        }
        format!(
            "{base}{}{}",
            self.sep(),
            sub.replace('/', &self.sep().to_string())
        )
    }

    fn at(&self, path: &str, dir: &str) -> bool {
        under(path, dir, self.sep())
    }

    /// Temp, Downloads or a named cache folder; never an installed-app folder.
    pub(crate) fn odd_place(&self, exe: &str) -> bool {
        if self.windows {
            if self.windows_apps(exe) {
                return false;
            }
            if self.windows_apps_alias(exe) || self.system_root_odd(exe) {
                return true;
            }
            if let Some(local) = &self.local {
                let microsoft = self.join(local, "microsoft");
                let inet = self.join(&microsoft, "windows/inetcache");
                if self.at(exe, &self.join(local, "programs"))
                    || (self.at(exe, &microsoft) && !self.at(exe, &inet))
                {
                    return false;
                }
            }
        }
        let dirs = self.temp.iter().chain(&self.downloads).chain(&self.caches);
        dirs.into_iter().any(|dir| self.at(exe, dir)) || self.browser_cache(exe)
    }

    /// A browser's `User Data\*\Cache` or `Code Cache` folder.
    fn browser_cache(&self, path: &str) -> bool {
        let mut parts = path.split(self.sep());
        parts.any(|part| part == "user data")
            && parts.any(|part| part == "cache" || part == "code cache")
    }

    /// Setup programs and their unpacked helpers.
    pub(crate) fn installer_like(&self, exe: &str) -> bool {
        let name = file_name(exe, self.sep());
        let stem = name.strip_suffix(".exe").unwrap_or(name);
        let s = self.sep();
        ["setup", "install", "update", "unins"]
            .iter()
            .any(|word| stem.contains(word))
            || stem.ends_with("-init")
            || stem.starts_with("python-3")
            || stem.starts_with("vs_")
            || name.ends_with(".tmp")
            || [
                format!("{s}temp{s}is-"),
                format!("{s}temp{s}ns"),
                format!("{s}.be{s}"),
            ]
            .iter()
            .any(|part| exe.contains(part.as_str()))
    }

    /// Build output, dependencies and virtual environments. A folder with one
    /// of these names inside Temp, Downloads or a cache does not count (anyone
    /// can create it there); only the Go build cache folder is always build output.
    pub(crate) fn dev_path(&self, path: &str) -> bool {
        let parts: Vec<&str> = path.split(self.sep()).collect();
        if parts.iter().any(|part| part.starts_with("go-build")) {
            return true;
        }
        let named = parts
            .iter()
            .any(|part| matches!(*part, "target" | "node_modules" | ".venv" | "venv" | "obj"));
        (named
            || parts
                .windows(2)
                .any(|pair| pair[0] == "bin" && matches!(pair[1], "debug" | "release")))
            && !self.odd_place(path)
    }

    /// Inside Documents, Desktop or Pictures.
    pub(crate) fn in_docs(&self, path: &str) -> bool {
        self.docs.iter().any(|dir| self.at(path, dir))
    }

    /// `%APPDATA%` (Roaming) or `~/Library/Application Support`.
    pub(crate) fn in_roaming(&self, exe: &str) -> bool {
        self.roaming
            .iter()
            .chain(&self.support)
            .any(|dir| self.at(exe, dir))
    }

    /// Where installed programs live: an exe here is never `fresh`.
    pub(crate) fn install_root(&self, exe: &str) -> bool {
        if self.windows {
            let programs = self
                .local
                .as_ref()
                .map(|local| self.join(local, "programs"));
            return self.windows_apps(exe)
                || self.program_files.iter().any(|dir| self.at(exe, dir))
                || self.os_root(exe)
                || programs.iter().any(|dir| self.at(exe, dir));
        }
        let home_apps = self.join(&self.home, "applications");
        [
            "/applications",
            "/system",
            "/usr",
            "/opt",
            "/snap",
            "/bin",
            "/sbin",
        ]
        .iter()
        .any(|dir| self.at(exe, dir))
            || self.at(exe, "/var/lib/flatpak")
            || self.at(exe, &home_apps)
    }

    /// An OS binary, decided by path: SystemRoot or Defender on Windows.
    pub(crate) fn system(&self, exe: &str) -> bool {
        if self.windows {
            let defender = self
                .program_data
                .iter()
                .map(|data| self.join(data, "microsoft/windows defender/platform"));
            let defender_pf = self
                .program_files
                .iter()
                .map(|dir| self.join(dir, "windows defender"));
            return self.os_root(exe) || defender.chain(defender_pf).any(|dir| self.at(exe, &dir));
        }
        [
            "/system",
            "/usr/libexec",
            "/usr/sbin",
            "/sbin",
            "/library/apple",
            "/usr/lib/systemd",
            "/lib/systemd",
        ]
        .iter()
        .any(|dir| self.at(exe, dir))
    }
}

#[cfg(test)]
#[path = "places_demo.rs"]
mod demo;

#[cfg(test)]
#[path = "places_tests.rs"]
mod tests;

#[path = "places_load.rs"]
mod load;
#[path = "places_os.rs"]
mod os;
