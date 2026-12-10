//! Reading the current user's known folders, once at start.

use std::path::{Path, PathBuf};

use sweeploom_platform::UserLocations;

use super::{Places, canon_str};

/// The long, resolved form of `path` (8.3 short names expanded) when it exists.
fn long(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// A folder from the known-folder API first (it does not depend on the
/// environment), else the environment value. Both in long form.
fn folder(known: Option<PathBuf>, env: Option<std::ffi::OsString>) -> Option<PathBuf> {
    known.or_else(|| env.map(PathBuf::from)).map(|p| long(&p))
}

impl Places {
    /// The current user's folders.
    pub(crate) fn current(locations: &UserLocations) -> Self {
        let windows = cfg!(windows);
        let c = |path: &Path| canon_str(&path.to_string_lossy(), windows);
        let env_path = |name: &str| std::env::var_os(name).map(|v| long(Path::new(&v)));
        let env = |name: &str| env_path(name).map(|path| c(&path));
        // The exe path comes from the OS in long form, while TEMP is often 8.3
        // short (`SERGII~1`) and LOCALAPPDATA can be unset: keep both forms.
        let mut temp = vec![c(&locations.temp), c(&long(&locations.temp))];
        temp.dedup();
        let mut places = Self {
            windows,
            home: c(&long(&locations.home)),
            temp,
            downloads: dirs::download_dir()
                .or_else(|| locations.downloads.clone())
                .map(|path| c(&path)),
            local: folder(dirs::data_local_dir(), std::env::var_os("LOCALAPPDATA"))
                .map(|path| c(&path)),
            roaming: folder(dirs::data_dir(), std::env::var_os("APPDATA")).map(|path| c(&path)),
            program_data: env("ProgramData"),
            system_root: env("SystemRoot").or_else(|| env("windir")),
            ..Self::default()
        };
        for name in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
            if let Some(dir) = env(name).filter(|dir| !places.program_files.contains(dir)) {
                places.program_files.push(dir);
            }
        }
        let docs = [
            dirs::document_dir(),
            dirs::desktop_dir(),
            dirs::picture_dir(),
        ];
        places.docs = docs.into_iter().flatten().map(|path| c(&path)).collect();
        places.add_platform_dirs(locations);
        places
    }

    fn add_platform_dirs(&mut self, locations: &UserLocations) {
        if self.windows {
            if let Some(local) = self.local.clone() {
                self.temp.push(self.join(&local, "temp"));
                self.caches
                    .push(self.join(&local, "microsoft/windows/inetcache"));
            }
        } else {
            self.temp
                .extend(["/tmp", "/private/tmp", "/var/tmp"].map(str::to_owned));
            if let Some(cache) = &locations.cache {
                self.caches.push(canon_str(&cache.to_string_lossy(), false));
            }
            if cfg!(target_os = "macos") {
                self.support = Some(self.join(&self.home, "library/application support"));
            }
        }
        self.temp.dedup();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_folder_beats_the_environment_and_env_is_the_fallback() {
        let dir = std::env::temp_dir();
        let known = folder(Some(dir.clone()), Some("Z:\\wrong".into()));
        assert_eq!(known, Some(long(&dir)));
        let env = folder(None, Some(dir.clone().into_os_string()));
        assert_eq!(env, Some(long(&dir)));
        assert_eq!(folder(None, None), None);
    }

    #[test]
    fn folders_are_resolved_to_their_long_form() {
        let dir = std::env::temp_dir();
        assert_eq!(long(&dir.join(".")), long(&dir));
        // TEMP is often the 8.3 short form (`SERGII~1`); the exe path is long.
        assert!(!cfg!(windows) || !long(&dir).to_string_lossy().contains('~'));
        // A path that does not exist stays as given.
        let missing = dir.join("sl-places-missing-x").join("y");
        assert_eq!(long(&missing), missing);
    }

    /// Reads the real environment (never writes): where OneDrive's per-user
    /// install exists, `Places::current` must see it as that app's own folder,
    /// whatever spelling the environment uses.
    #[cfg(windows)]
    #[test]
    fn the_real_per_user_onedrive_is_verified_when_installed() {
        use crate::watch::allow::{Identity, identity};
        let Some(local) = dirs::data_local_dir() else {
            return;
        };
        let exe = local.join(r"Microsoft\OneDrive\OneDrive.exe");
        if !exe.exists() {
            return;
        }
        let places = Places::current(&UserLocations::current());
        let canon = places.canon(&exe);
        assert!(
            matches!(
                identity("onedrive", Some(&canon), &places),
                Identity::Verified(_)
            ),
            "{canon} under {:?}",
            places.local
        );
        assert!(!places.odd_place(&canon));
    }
}
