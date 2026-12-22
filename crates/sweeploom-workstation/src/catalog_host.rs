//! The catalog as one host sees it: macOS keeps `Library/`, Windows adds its own folders.

use super::{Policy, RULES, Rule, Section};

/// Package and build caches that live under `AppData` on Windows.
pub const WINDOWS: &[Rule] = &[
    cache!("npm download cache", "AppData/Local/npm-cache", 0),
    cache!("pip cache", "AppData/Local/pip/Cache", 0),
    cache!("NuGet HTTP cache", "AppData/Local/NuGet/v3-cache", 0),
    cache!("Yarn cache", "AppData/Local/Yarn/Cache", 0),
    cache!("pnpm store", "AppData/Local/pnpm/store", 1),
    cache!("Go build cache", "AppData/Local/go-build", 0),
];

/// The locations that exist on this OS: the dot-folder rules everywhere, `Library/` rules on
/// macOS only, and the `AppData` rules on Windows.
pub fn for_host() -> impl Iterator<Item = &'static Rule> {
    let windows = cfg!(target_os = "windows");
    let mac = cfg!(target_os = "macos");
    RULES
        .iter()
        .filter(move |rule| mac || !rule.path.starts_with("Library/"))
        .chain(WINDOWS.iter().filter(move |_| windows))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_sees_only_its_own_folders() {
        let paths: Vec<&str> = for_host().map(|rule| rule.path).collect();
        if cfg!(target_os = "macos") {
            assert!(paths.iter().any(|path| path.starts_with("Library/")));
            assert!(paths.iter().all(|path| !path.starts_with("AppData/")));
        } else {
            assert!(paths.iter().all(|path| !path.starts_with("Library/")));
        }
        if cfg!(target_os = "windows") {
            assert!(paths.contains(&"AppData/Local/npm-cache"));
        } else {
            assert!(paths.iter().all(|path| !path.starts_with("AppData/")));
        }
        assert!(paths.contains(&".cargo/registry/cache"));
        assert!(paths.contains(&".lmstudio/models"));
    }

    #[test]
    fn windows_rules_are_caches_under_appdata() {
        assert!(WINDOWS.iter().all(|rule| rule.path.starts_with("AppData/")));
        assert!(WINDOWS.iter().all(|rule| rule.section == Section::Caches));
    }
}
