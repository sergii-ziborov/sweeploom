use std::fs;
use std::path::{Path, PathBuf};

use super::*;
use crate::inventory::discover_volume::expand_volume_children;
use crate::inventory::{discover_projects, is_discoverable_below};

/// The volume root of this machine's temp folder, and a system folder name that lives there.
fn volume_and_system_name() -> (PathBuf, &'static str) {
    let volume = crate::canonical_path(&std::env::temp_dir())
        .ancestors()
        .last()
        .map(Path::to_path_buf)
        .unwrap();
    let name = match HostOs::current() {
        HostOs::Windows => "Program Files",
        HostOs::Mac => "Applications",
        HostOs::Linux => "usr",
    };
    (volume, name)
}

fn temp_root(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "sweeploom-roots-system-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|item| item.as_nanos())
            .unwrap_or(0)
    ));
    fs::create_dir_all(&root).unwrap();
    crate::canonical_path(&root)
}

fn project(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("package.json"), "{}").unwrap();
}

#[test]
fn system_folders_at_a_volume_root_are_skipped_on_every_system() {
    let windows = [
        "windows",
        "program files",
        "program files (x86)",
        "programdata",
        "recovery",
        "$winreagent",
        "msys64",
        "cygwin64",
        "perflogs",
    ];
    for name in windows {
        assert!(is_system_path(HostOs::Windows, &[name, "x"]), "{name}");
    }
    for name in [
        "proc", "sys", "dev", "run", "usr", "snap", "boot", "mnt", "media",
    ] {
        assert!(is_system_path(HostOs::Linux, &[name]), "{name}");
    }
    assert!(is_system_path(HostOs::Linux, &["var", "lib", "docker"]));
    assert!(!is_system_path(HostOs::Linux, &["var", "www"]));
    assert!(!is_system_path(HostOs::Linux, &["var"]));
    for name in ["system", "library", "applications", "private", "volumes"] {
        assert!(is_system_path(HostOs::Mac, &[name]), "{name}");
    }
    for (os, name) in [
        (HostOs::Windows, "users"),
        (HostOs::Windows, "dev"),
        (HostOs::Linux, "home"),
        (HostOs::Linux, "work"),
        (HostOs::Mac, "users"),
    ] {
        assert!(!is_system_path(os, &[name]), "{os:?} {name}");
    }
    assert!(!is_system_path(HostOs::Windows, &[]));
}

#[test]
fn a_volume_root_skips_system_folders_but_a_normal_root_does_not() {
    let (volume, system) = volume_and_system_name();
    assert!(is_volume_root(&volume), "{volume:?}");
    assert!(!is_discoverable_below(
        &volume,
        &volume.join(system).join("app")
    ));
    assert!(is_discoverable_below(
        &volume,
        &volume.join("work").join("app")
    ));
    assert!(skips_child(&volume, system));
    assert!(skips_child(&volume, &system.to_ascii_uppercase()));
    assert!(!skips_child(&volume, "work"));
    // The same names are fine anywhere else: a user folder called `usr` is theirs.
    let elsewhere = volume.join("work");
    assert!(!is_volume_root(&elsewhere));
    assert!(!skips_child(&elsewhere, system));
    assert!(is_discoverable_below(
        &elsewhere,
        &elsewhere.join(system).join("app")
    ));
}

#[test]
fn tool_homes_are_skipped_where_they_sit() {
    let skipped: &[&[&str]] = &[
        &["users", "me", "go", "pkg"],
        &["users", "me", "scoop", "apps"],
        &["d:", "anaconda3", "pkgs"],
        &["home", "me", "miniconda3", "envs"],
        &["home", "me", "vcpkg", "buildtrees"],
        &["home", "me", "android", "sdk"],
        &["home", "me", "unity", "hub", "editor"],
        &["home", "me", "sdk", "flutter", "packages"],
        &["home", "me", "flutter", "dev"],
    ];
    for names in skipped {
        assert!(is_tool_home(names), "{names:?}");
    }
    let kept: &[&[&str]] = &[
        &["users", "me", "go", "src"],
        &["users", "me", "go"],
        &["users", "me", "work", "pkg"],
        &["users", "me", "work", "apps"],
        &["users", "me", "mypkgs"],
        &["users", "me", "data", "pkgs"],
        &["users", "me", "flutter"],
        &["users", "me", "flutter_app", "packages"],
    ];
    for names in kept {
        assert!(!is_tool_home(names), "{names:?}");
    }
}

#[test]
fn skips_use_the_path_not_just_the_name() {
    let root = temp_root("skips");
    let go = root.join("go");
    assert!(skips_child(&go, "pkg"));
    assert!(skips_child(&go, "PKG"));
    assert!(!skips_child(&go, "src"));
    assert!(!skips_child(&root, "pkg"));
    // Below a root that is not itself a tool home.
    assert!(skips_below(&root, &go.join("pkg").join("mod").join("x")));
    assert!(!skips_below(&root, &go.join("src").join("app")));
    // The root is never judged: scanning inside a tool home is the user's call.
    let mod_cache = go.join("pkg").join("mod");
    assert!(!skips_below(
        &mod_cache,
        &mod_cache.join("github.com").join("x")
    ));
    fs::remove_dir_all(&root).ok();
}

#[test]
fn go_module_cache_projects_are_not_discovered_or_walked() {
    let root = temp_root("go-cache");
    for index in 0..30 {
        let dir = root
            .join("go")
            .join("pkg")
            .join("mod")
            .join("github.com")
            .join(format!("dep{index}"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("go.mod"), "module x").unwrap();
    }
    project(&root.join("go").join("src").join("app"));
    project(&root.join("flutter").join("packages").join("framework"));
    project(&root.join("scoop").join("apps").join("tool"));
    let found = discover_projects(&root, 2048);
    let walked = crate::scan_inventory(&root, crate::InventoryLimits::gui()).unwrap();
    fs::remove_dir_all(&root).ok();
    let expect = vec![root.join("go").join("src").join("app")];
    assert_eq!(found, expect, "{found:?}");
    assert_eq!(walked.projects, expect, "{:?}", walked.projects);
    assert_eq!(walked.project_facts.len(), 1);
}

#[test]
fn virtual_file_systems_and_system_mounts_are_not_walked() {
    for fs_type in [
        "squashfs", "tmpfs", "overlay", "devtmpfs", "proc", "cgroup2", "TMPFS",
    ] {
        assert!(is_virtual_fs(fs_type), "{fs_type}");
        assert!(
            !is_walkable_mount(Path::new("/data"), Some(fs_type)),
            "{fs_type}"
        );
    }
    for fs_type in [
        "ext4", "xfs", "btrfs", "ntfs", "apfs", "exfat", "vfat", "NTFS",
    ] {
        assert!(!is_virtual_fs(fs_type), "{fs_type}");
        assert!(
            is_walkable_mount(Path::new("/data"), Some(fs_type)),
            "{fs_type}"
        );
    }
    for mount in [
        "/snap/core/1",
        "/boot/efi",
        "/proc",
        "/sys/fs/cgroup",
        "/var/lib/docker/overlay2/x/merged",
        "/System/Volumes/Preboot",
        "/System/Volumes/VM",
    ] {
        assert!(!is_walkable_mount(Path::new(mount), None), "{mount}");
    }
    for mount in [
        "/",
        "/home",
        "/mnt/data",
        "/run/media/me/stick",
        "/System/Volumes/Data",
    ] {
        assert!(is_walkable_mount(Path::new(mount), None), "{mount}");
    }
}

#[test]
fn profile_folders_of_a_volume_root_become_trees_of_their_own() {
    let root = temp_root("profiles");
    let users = root.join("Users");
    let github = users.join("me").join("Documents").join("GitHub");
    for index in 0..60 {
        project(&github.join("MyProjects").join(format!("repo{index:02}")));
    }
    project(&users.join("me").join("source").join("repos").join("api"));
    project(&users.join("other").join("Desktop").join("site"));
    fs::create_dir_all(users.join("me").join("AppData").join("Local").join("x")).unwrap();
    fs::write(users.join("me").join("AppData").join("package.json"), "{}").unwrap();
    project(&root.join("Dev").join("tool"));
    let children = vec![root.join("Dev"), users.clone()];
    let trees = expand_volume_children(children);
    assert!(trees.contains(&root.join("Dev")), "{trees:?}");
    assert!(
        trees.contains(&users.join("me").join("Documents")),
        "{trees:?}"
    );
    assert!(
        trees.contains(&users.join("me").join("source")),
        "{trees:?}"
    );
    assert!(
        trees.contains(&users.join("other").join("Desktop")),
        "{trees:?}"
    );
    assert!(!trees.contains(&users), "{trees:?}");
    assert!(
        !trees.iter().any(|tree| tree.ends_with("AppData")),
        "{trees:?}"
    );
    // The depth rule counts from each tree, so a repo deep below Documents is still found.
    let found = crate::discover_projects_from(&trees, 2048);
    fs::remove_dir_all(&root).ok();
    assert_eq!(found.len(), 60 + 3, "{}", found.len());
}
