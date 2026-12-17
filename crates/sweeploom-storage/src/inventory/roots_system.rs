//! Folders that hold package manifests but never the user's projects: operating system trees at a
//! volume root, tool homes (Go module cache, Flutter SDK, scoop, conda, vcpkg, Android SDK,
//! Unity editors) and, for choosing volumes, virtual file systems.
//!
//! Names only, matched case-insensitively. Nothing here touches the disk.

use std::path::{Component, Path};

/// Children of a volume root that are the operating system, per system.
const WINDOWS: &[&str] = &[
    "windows",
    "program files",
    "program files (x86)",
    "programdata",
    "recovery",
    "perflogs",
    "$winreagent",
    "$windows.~bt",
    "$windows.~ws",
    "$sysreset",
    "$getcurrent",
    "config.msi",
    "msocache",
    "documents and settings",
    "msys64",
    "msys2",
    "cygwin",
    "cygwin64",
    "system volume information",
    "$recycle.bin",
];

const LINUX: &[&str] = &[
    "proc",
    "sys",
    "dev",
    "run",
    "usr",
    "snap",
    "boot",
    "etc",
    "bin",
    "sbin",
    "lib",
    "lib32",
    "lib64",
    "libx32",
    "lost+found",
    "mnt",
    "media",
    "cdrom",
];

const MAC: &[&str] = &[
    "system",
    "library",
    "applications",
    "private",
    "volumes",
    "usr",
    "bin",
    "sbin",
    "etc",
    "var",
    "dev",
    "cores",
    "opt",
    "net",
    "home",
];

/// System folders below the first level of a Linux volume root. `/var/www` is not one of them.
const LINUX_NESTED: &[&[&str]] = &[
    &["var", "lib"],
    &["var", "cache"],
    &["var", "log"],
    &["var", "tmp"],
];

/// Tool homes: a folder whose path ends with one of these (lowercase) sequences is skipped.
const TOOL_HOMES: &[&[&str]] = &[
    &["go", "pkg"],
    &["scoop", "apps"],
    &["scoop", "buckets"],
    &["scoop", "persist"],
    &["vcpkg", "buildtrees"],
    &["vcpkg", "packages"],
    &["vcpkg", "downloads"],
    &["vcpkg", "installed"],
    &["vcpkg", "ports"],
    &["android", "sdk"],
    &["unity", "hub", "editor"],
    &["flutter", "packages"],
    &["flutter", "dev"],
    &["flutter", "examples"],
    &["flutter", "bin"],
];

/// Conda distributions keep unpacked packages in `pkgs` and whole environments in `envs`.
const CONDA: &[&str] = &[
    "anaconda",
    "miniconda",
    "miniforge",
    "mambaforge",
    "micromamba",
];

/// File systems that hold no user projects.
const VIRTUAL_FS: &[&str] = &[
    "squashfs",
    "tmpfs",
    "overlay",
    "overlayfs",
    "devtmpfs",
    "proc",
    "sysfs",
    "debugfs",
    "tracefs",
    "securityfs",
    "pstore",
    "bpf",
    "configfs",
    "fusectl",
    "mqueue",
    "hugetlbfs",
    "ramfs",
    "autofs",
    "binfmt_misc",
    "devpts",
    "efivarfs",
    "nsfs",
    "rpc_pipefs",
    "fuse.snapfuse",
    "fuse.gvfsd-fuse",
    "fuse.portal",
];

/// Which operating system's system-folder names apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostOs {
    /// Windows.
    Windows,
    /// Linux and other Unix systems.
    Linux,
    /// macOS.
    Mac,
}

impl HostOs {
    /// The system this build runs on.
    #[must_use]
    pub const fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::Mac
        } else {
            Self::Linux
        }
    }
}

/// The folder holding user profiles at a volume root (`Users`, `home`).
#[must_use]
pub fn is_profiles_dir(name: &str) -> bool {
    name.eq_ignore_ascii_case("users") || name.eq_ignore_ascii_case("home")
}

/// True when `path` is a volume root (`C:\`, `/`, `\\server\share`).
#[must_use]
pub fn is_volume_root(path: &Path) -> bool {
    path.parent().is_none() && path.components().next().is_some()
}

/// True when `rel` (the components below a volume root, lowercase) is operating system territory.
#[must_use]
pub fn is_system_path(os: HostOs, rel: &[&str]) -> bool {
    let Some(first) = rel.first() else {
        return false;
    };
    let names = match os {
        HostOs::Windows => WINDOWS,
        HostOs::Linux => LINUX,
        HostOs::Mac => MAC,
    };
    names.contains(first)
        || (os == HostOs::Linux && LINUX_NESTED.iter().any(|nested| rel.starts_with(nested)))
}

/// True when a path whose components (lowercase) are `names` is a tool home or sits at its end.
#[must_use]
pub fn is_tool_home(names: &[&str]) -> bool {
    if TOOL_HOMES.iter().any(|home| names.ends_with(home)) {
        return true;
    }
    match names {
        [.., dist, "pkgs" | "envs"] => CONDA.iter().any(|name| dist.starts_with(name)),
        _ => false,
    }
}

/// True when discovery must not enter the child `name` of `parent`: a system folder directly
/// under a volume root, or a tool home.
pub(super) fn skips_child(parent: &Path, name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if is_volume_root(parent) && is_system_path(HostOs::current(), &[lower.as_str()]) {
        return true;
    }
    // Only the last two folders of `parent` can start a tool-home sequence ending in `name`.
    let mut tail: Vec<String> = parent
        .components()
        .rev()
        .filter_map(name_of)
        .take(2)
        .collect();
    tail.reverse();
    tail.push(lower);
    let names: Vec<&str> = tail.iter().map(String::as_str).collect();
    is_tool_home(&names)
}

/// True when some folder between `root` (exclusive) and `path` is system territory or a tool
/// home. `root` itself is never judged: scanning inside one is the user's call.
pub(super) fn skips_below(root: &Path, path: &Path) -> bool {
    let Ok(rel) = path.strip_prefix(root) else {
        return false;
    };
    let rel: Vec<String> = rel.components().filter_map(name_of).collect();
    let rel_names: Vec<&str> = rel.iter().map(String::as_str).collect();
    if is_volume_root(root) && is_system_path(HostOs::current(), &rel_names) {
        return true;
    }
    let mut all: Vec<String> = root.components().filter_map(name_of).collect();
    let start = all.len();
    all.extend(rel);
    let names: Vec<&str> = all.iter().map(String::as_str).collect();
    (start + 1..=names.len()).any(|end| is_tool_home(&names[..end]))
}

fn name_of(component: Component) -> Option<String> {
    match component {
        Component::Normal(name) => Some(name.to_string_lossy().to_ascii_lowercase()),
        _ => None,
    }
}

/// True for a file-system type that never holds user projects (`squashfs`, `tmpfs`, `overlay`...).
#[must_use]
pub fn is_virtual_fs(fs_type: &str) -> bool {
    let lower = fs_type.to_ascii_lowercase();
    lower.starts_with("cgroup") || VIRTUAL_FS.contains(&lower.as_str())
}

/// True when a mounted volume is worth walking for projects: not a virtual file system, not a
/// system or snap mount, and not a macOS system volume other than Data (which maps to `/`).
#[must_use]
pub fn is_walkable_mount(mount: &Path, fs_type: Option<&str>) -> bool {
    if fs_type.is_some_and(is_virtual_fs) {
        return false;
    }
    const VIRTUAL_MOUNTS: &[&str] = &[
        "/proc",
        "/sys",
        "/dev",
        "/run",
        "/snap",
        "/boot",
        "/var/lib/docker",
        "/var/lib/snapd",
        "/var/lib/containers",
    ];
    if VIRTUAL_MOUNTS.iter().any(|root| mount.starts_with(root)) {
        // Removable media are mounted below /run/media; those are real volumes.
        return mount.starts_with("/run/media");
    }
    !(mount.starts_with("/System/Volumes") && mount != Path::new("/System/Volumes/Data"))
}

#[cfg(test)]
#[path = "roots_system_tests.rs"]
mod tests;
