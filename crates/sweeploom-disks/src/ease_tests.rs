//! Tests of the space classification: every rule row on fake Windows, macOS and Linux paths.

use std::path::{Path, PathBuf};

use sweeploom_storage::PathCategory;

use super::*;
use crate::model_more::{KeepWhy, SpaceClass as C, VerdictSource as S};

const SYSTEM: C = C::Keep(KeepWhy::System);
const APPS: C = C::Keep(KeepWhy::Apps);
const YOURS: C = C::Keep(KeepWhy::UserData);

fn windows() -> EaseContext {
    EaseContext {
        platform: Platform::Windows,
        volume_root: PathBuf::from("C:\\"),
        home: PathBuf::from("C:\\Users\\me"),
        system_root: Some(PathBuf::from("C:\\Windows")),
        temp: PathBuf::from("C:\\Users\\me\\AppData\\Local\\Temp"),
    }
}

fn mac() -> EaseContext {
    EaseContext {
        platform: Platform::MacFull,
        volume_root: PathBuf::from("/"),
        home: PathBuf::from("/Users/me"),
        system_root: None,
        temp: PathBuf::from("/private/var/folders/ab/cd/T"),
    }
}

fn linux() -> EaseContext {
    EaseContext {
        platform: Platform::Linux,
        volume_root: PathBuf::from("/"),
        home: PathBuf::from("/home/me"),
        system_root: None,
        temp: PathBuf::from("/tmp"),
    }
}

fn plain(ctx: &EaseContext, path: &str) -> Verdict {
    classify(
        Path::new(path),
        PathCategory::Unknown,
        &Hints::default(),
        ctx,
        None,
    )
}

fn expect(ctx: &EaseContext, rows: &[(&str, C, &str)]) {
    for (path, class, reason) in rows {
        let found = plain(ctx, path);
        assert_eq!(found.class, *class, "{path}");
        assert_eq!(found.source, S::Rule, "{path}");
        assert!(found.reason.contains(reason), "{path}: {}", found.reason);
    }
}

#[test]
fn every_windows_rule_row_matches() {
    expect(
        &windows(),
        &[
            ("C:\\$Recycle.Bin", C::Easy, "Recycle Bin"),
            ("C:\\Windows\\Temp", C::Easy, "Temporary"),
            ("C:\\Users\\me\\AppData\\Local\\Temp", C::Easy, "Temporary"),
            (
                "C:\\Windows\\SoftwareDistribution\\Download",
                C::Easy,
                "updates",
            ),
            ("C:\\Windows.old", C::Easy, "Previous Windows"),
            ("C:\\Windows\\Minidump", C::Easy, "Crash dumps"),
            ("C:\\Windows\\MEMORY.DMP", C::Easy, "Crash dumps"),
            (
                "C:\\Users\\me\\AppData\\Local\\CrashDumps",
                C::Easy,
                "Crash dumps",
            ),
            (
                "C:\\Users\\me\\AppData\\Local\\Microsoft\\Windows\\INetCache",
                C::Easy,
                "caches",
            ),
            (
                "C:\\Users\\me\\AppData\\Local\\Microsoft\\Windows\\Explorer\\thumbcache_256.db",
                C::Easy,
                "caches",
            ),
            (
                "C:\\Users\\me\\AppData\\Local\\Packages\\Foo.App_8wekyb\\LocalCache",
                C::Easy,
                "App caches",
            ),
            (
                "C:\\Users\\me\\AppData\\Local\\Packages\\Foo.App_8wekyb\\TempState",
                C::Easy,
                "App caches",
            ),
            ("C:\\hiberfil.sys", C::Review, "Fast Startup"),
            ("C:\\Users\\me\\Downloads", C::Review, "downloads"),
            ("C:\\Users\\me\\AppData\\Local\\Docker", C::Review, "Docker"),
            ("C:\\Windows", SYSTEM, "Windows."),
            ("C:\\Program Files", APPS, "apps"),
            ("C:\\Program Files (x86)", APPS, "apps"),
            ("C:\\ProgramData", APPS, "apps"),
            ("C:\\Users\\me\\AppData\\Roaming", APPS, "apps"),
            ("C:\\Users\\me\\AppData\\Local\\Programs", APPS, "apps"),
            ("C:\\Users\\me\\AppData\\Local\\Packages", APPS, "apps"),
            ("D:\\Games\\steamapps", APPS, "games"),
            ("C:\\Users\\me\\Documents", YOURS, "Your files"),
            ("C:\\Users\\me\\Desktop", YOURS, "Your files"),
            ("C:\\Users\\me\\Pictures", YOURS, "Your files"),
            ("C:\\Users\\me\\Videos", YOURS, "Your files"),
            ("C:\\Users\\me\\Music", YOURS, "Your files"),
            ("C:\\Users\\me\\OneDrive - Work", YOURS, "Your files"),
            ("D:\\Code\\app\\.git", YOURS, "Git"),
            (
                "C:\\Users\\me\\AppData\\Local\\Packages\\Canonical\\LocalState\\ext4.vhdx",
                YOURS,
                "WSL",
            ),
        ],
    );
}

#[test]
fn every_macos_rule_row_matches() {
    expect(
        &mac(),
        &[
            ("/Users/me/Library/Caches", C::Easy, "caches"),
            ("/Users/me/.Trash", C::Easy, "Trash"),
            ("/private/var/folders/ab/cd/C", C::Easy, "caches"),
            ("/Users/me/Downloads", C::Review, "downloads"),
            ("/Applications", APPS, "apps"),
            ("/Users/me/Library/Application Support", APPS, "apps"),
            ("/Users/me/Documents", YOURS, "Your files"),
            ("/Users/me/Pictures", YOURS, "Your files"),
            ("/Users/me/Movies", YOURS, "Your files"),
            ("/Users/me/Desktop", YOURS, "Your files"),
        ],
    );
}

#[test]
fn every_linux_rule_row_matches() {
    expect(
        &linux(),
        &[
            ("/home/me/.cache", C::Easy, "caches"),
            ("/tmp", C::Easy, "Temporary"),
            ("/var/tmp", C::Easy, "Temporary"),
            ("/var/cache", C::Easy, "caches"),
            ("/home/me/Downloads", C::Review, "downloads"),
            ("/var/log", C::Review, "logs"),
            ("/opt", APPS, "apps"),
            ("/snap", APPS, "apps"),
            ("/var/lib/flatpak", APPS, "apps"),
            ("/home/me/Documents", YOURS, "Your files"),
        ],
    );
}

#[test]
fn hard_keeps_cover_system_folders_and_everything_below() {
    let hard = [
        (windows(), "C:\\Windows\\WinSxS"),
        (windows(), "C:\\Windows\\WinSxS\\amd64_x\\big.dll"),
        (windows(), "C:\\Windows\\Installer"),
        (windows(), "C:\\Windows\\System32\\drivers"),
        (windows(), "C:\\Windows\\SysWOW64"),
        (windows(), "C:\\pagefile.sys"),
        (windows(), "C:\\swapfile.sys"),
        (windows(), "C:\\System Volume Information"),
        (windows(), "C:\\Boot"),
        (windows(), "C:\\bootmgr"),
        (windows(), "C:\\Recovery\\WindowsRE"),
        (mac(), "/System/Library"),
        (mac(), "/private/var/vm/sleepimage"),
        (linux(), "/boot/efi"),
        (linux(), "/usr/lib/x"),
        (linux(), "/bin"),
        (linux(), "/lib64"),
        (linux(), "/etc/ssh"),
    ];
    for (ctx, path) in hard {
        let found = plain(&ctx, path);
        assert_eq!(found.class, SYSTEM, "{path}");
        assert_eq!(found.source, S::HardRule, "{path}");
    }
    // Other folders under Windows are not hard keeps.
    assert_eq!(plain(&windows(), "C:\\Windows\\Logs").source, S::Default);
    assert_eq!(plain(&windows(), "C:\\Windows\\Temp").class, C::Easy);
}

#[test]
fn matching_ignores_case_and_separator_style() {
    let found = plain(&windows(), "c:/USERS/Me/downloads");
    assert_eq!(found.class, C::Review);
    assert_eq!(
        plain(&windows(), "\\\\?\\C:\\WINDOWS\\WINSXS").source,
        S::HardRule
    );
}

#[test]
fn the_temp_folder_of_the_context_is_easy_wherever_it_lives() {
    let mut ctx = windows();
    ctx.temp = PathBuf::from("D:\\Scratch\\tmp");
    let found = plain(&ctx, "D:\\Scratch\\tmp");
    assert_eq!((found.class, found.source), (C::Easy, S::Rule));
    assert_eq!(plain(&ctx, "D:\\Scratch\\other").source, S::Default);
}

#[path = "ease_tests_more.rs"]
mod more;
