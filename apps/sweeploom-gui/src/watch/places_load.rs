//! Reading the current user's known folders, once at start.

use std::path::Path;

use sweeploom_platform::UserLocations;

use super::{Places, canon_str};

impl Places {
    /// The current user's folders.
    pub(crate) fn current(locations: &UserLocations) -> Self {
        let windows = cfg!(windows);
        let c = |path: &Path| canon_str(&path.to_string_lossy(), windows);
        let env = |name: &str| std::env::var_os(name).map(|v| c(Path::new(&v)));
        let mut places = Self {
            windows,
            home: c(&locations.home),
            temp: vec![c(&locations.temp)],
            downloads: dirs::download_dir()
                .or_else(|| locations.downloads.clone())
                .map(|path| c(&path)),
            local: env("LOCALAPPDATA"),
            roaming: env("APPDATA"),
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
