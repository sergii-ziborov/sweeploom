//! The rows of section 8: hard keeps and path rules for Windows, macOS and Linux. Owner: D3.

use super::{Base, Row};
use crate::model_more::{KeepWhy, SpaceClass};
use crate::model_volume::Platform;

const EASY: SpaceClass = SpaceClass::Easy;
const REVIEW: SpaceClass = SpaceClass::Review;
const SYSTEM: SpaceClass = SpaceClass::Keep(KeepWhy::System);
const APPS: SpaceClass = SpaceClass::Keep(KeepWhy::Apps);
const YOURS: SpaceClass = SpaceClass::Keep(KeepWhy::UserData);

const fn row(
    base: Base,
    path: &'static [&'static str],
    class: SpaceClass,
    reason: &'static str,
) -> Row {
    Row {
        base,
        path,
        class,
        reason,
    }
}

const TEMP: &str = "Temporary files.";
const DUMPS: &str = "Crash dumps.";
const CACHES: &str = "Browser and thumbnail caches.";
const APP_CACHE: &str = "App caches.";
const APP_DATA: &str = "Installed apps and their settings.";
const YOUR_FILES: &str = "Your files.";
const DOWNLOADS: &str = "Your downloads. Check before deleting.";
const SYSTEM_FILES: &str = "System files.";

/// Folders (and everything in them) that are never offered, by platform.
pub(super) fn hard(platform: Platform) -> &'static [(&'static [&'static str], &'static str)] {
    match platform {
        Platform::Windows => &[
            (&["windows", "winsxs"], "Windows component store."),
            (&["windows", "installer"], "Windows Installer cache."),
            (&["windows", "system32"], "Windows system files."),
            (&["windows", "syswow64"], "Windows system files."),
            (&["pagefile.sys"], "Windows page file."),
            (&["swapfile.sys"], "Windows app swap file."),
            (
                &["system volume information"],
                "Restore points and volume metadata.",
            ),
            (&["boot"], "Windows boot files."),
            (&["bootmgr"], "Windows boot manager."),
            (&["recovery"], "Windows recovery data."),
        ],
        Platform::MacFull | Platform::MacStore => &[
            (&["system"], "macOS system files."),
            (&["private", "var", "vm"], "Virtual memory swap files."),
        ],
        Platform::Linux => &[
            (&["boot"], "Boot files."),
            (&["usr"], SYSTEM_FILES),
            (&["bin"], SYSTEM_FILES),
            (&["lib*"], SYSTEM_FILES),
            (&["etc"], "System configuration."),
        ],
    }
}

const WINDOWS: &[Row] = &[
    row(
        Base::Volume,
        &["$recycle.bin"],
        EASY,
        "Recycle Bin. Empty it to free the space.",
    ),
    row(Base::Volume, &["windows", "temp"], EASY, TEMP),
    row(
        Base::Volume,
        &["windows", "softwaredistribution", "download"],
        EASY,
        "Downloaded Windows updates, already installed.",
    ),
    row(
        Base::Volume,
        &["windows.old"],
        EASY,
        "Previous Windows installation. Remove it in Settings \u{203a} Storage.",
    ),
    row(Base::Volume, &["windows", "minidump"], EASY, DUMPS),
    row(Base::Volume, &["windows", "memory.dmp"], EASY, DUMPS),
    row(
        Base::Volume,
        &["hiberfil.sys"],
        REVIEW,
        "Hibernation file. Turning hibernation off frees it but disables Fast Startup.",
    ),
    row(Base::Volume, &["windows"], SYSTEM, "Windows."),
    row(Base::Volume, &["program files"], APPS, APP_DATA),
    row(Base::Volume, &["program files (x86)"], APPS, APP_DATA),
    row(Base::Volume, &["programdata"], APPS, APP_DATA),
    row(Base::Home, &["appdata", "local", "temp"], EASY, TEMP),
    row(Base::Home, &["appdata", "local", "crashdumps"], EASY, DUMPS),
    row(
        Base::Home,
        &["appdata", "local", "microsoft", "windows", "inetcache"],
        EASY,
        CACHES,
    ),
    row(
        Base::Home,
        &[
            "appdata",
            "local",
            "microsoft",
            "windows",
            "explorer",
            "thumbcache_*",
        ],
        EASY,
        CACHES,
    ),
    row(
        Base::Home,
        &["appdata", "local", "packages", "*", "localcache"],
        EASY,
        APP_CACHE,
    ),
    row(
        Base::Home,
        &["appdata", "local", "packages", "*", "tempstate"],
        EASY,
        APP_CACHE,
    ),
    row(Base::Home, &["downloads"], REVIEW, DOWNLOADS),
    row(
        Base::Home,
        &["appdata", "local", "docker"],
        REVIEW,
        "Docker images and volumes. Prune them inside Docker.",
    ),
    row(Base::Home, &["appdata", "roaming"], APPS, APP_DATA),
    row(
        Base::Home,
        &["appdata", "local", "programs"],
        APPS,
        APP_DATA,
    ),
    row(
        Base::Home,
        &["appdata", "local", "packages"],
        APPS,
        APP_DATA,
    ),
    row(Base::Home, &["documents"], YOURS, YOUR_FILES),
    row(Base::Home, &["desktop"], YOURS, YOUR_FILES),
    row(Base::Home, &["pictures"], YOURS, YOUR_FILES),
    row(Base::Home, &["videos"], YOURS, YOUR_FILES),
    row(Base::Home, &["music"], YOURS, YOUR_FILES),
    row(Base::Home, &["onedrive*"], YOURS, YOUR_FILES),
    row(
        Base::Tail,
        &["localstate", "ext4.vhdx"],
        YOURS,
        "A WSL Linux disk.",
    ),
];

const MAC: &[Row] = &[
    row(
        Base::Home,
        &["library", "caches"],
        EASY,
        "App caches. They fill again when needed.",
    ),
    row(
        Base::Home,
        &[".trash"],
        EASY,
        "Trash. Empty it to free the space.",
    ),
    row(
        Base::Volume,
        &["private", "var", "folders", "*", "*", "c"],
        EASY,
        "System caches for your apps.",
    ),
    row(Base::Home, &["downloads"], REVIEW, DOWNLOADS),
    row(Base::Volume, &["applications"], APPS, "Installed apps."),
    row(
        Base::Home,
        &["library", "application support"],
        APPS,
        APP_DATA,
    ),
    row(Base::Home, &["documents"], YOURS, YOUR_FILES),
    row(Base::Home, &["pictures"], YOURS, YOUR_FILES),
    row(Base::Home, &["movies"], YOURS, YOUR_FILES),
    row(Base::Home, &["desktop"], YOURS, YOUR_FILES),
];

const LINUX: &[Row] = &[
    row(
        Base::Home,
        &[".cache"],
        EASY,
        "App caches. They fill again when needed.",
    ),
    row(Base::Volume, &["tmp"], EASY, TEMP),
    row(Base::Volume, &["var", "tmp"], EASY, TEMP),
    row(
        Base::Volume,
        &["var", "cache"],
        EASY,
        "System caches. They fill again when needed.",
    ),
    row(Base::Home, &["downloads"], REVIEW, DOWNLOADS),
    row(
        Base::Volume,
        &["var", "log"],
        REVIEW,
        "System logs. Old ones can go.",
    ),
    row(Base::Volume, &["opt"], APPS, "Installed apps."),
    row(Base::Volume, &["snap"], APPS, "Installed apps."),
    row(
        Base::Volume,
        &["var", "lib", "flatpak"],
        APPS,
        "Installed apps.",
    ),
    row(Base::Home, &["documents"], YOURS, YOUR_FILES),
    row(Base::Home, &["pictures"], YOURS, YOUR_FILES),
    row(Base::Home, &["videos"], YOURS, YOUR_FILES),
    row(Base::Home, &["music"], YOURS, YOUR_FILES),
    row(Base::Home, &["desktop"], YOURS, YOUR_FILES),
];

/// Rows that hold on every platform, matched after the platform's own.
pub(super) const COMMON: &[Row] = &[
    row(
        Base::Name,
        &[".git"],
        YOURS,
        "Git history of a project. Your files.",
    ),
    row(Base::Name, &["steamapps"], APPS, "Installed games."),
    row(
        Base::Name,
        &["npm-cache"],
        EASY,
        "Package cache. It downloads again when needed.",
    ),
    row(
        Base::Name,
        &["_cacache"],
        EASY,
        "Package cache. It downloads again when needed.",
    ),
];

/// The platform's own rows.
pub(super) fn rows(platform: Platform) -> &'static [Row] {
    match platform {
        Platform::Windows => WINDOWS,
        Platform::MacFull | Platform::MacStore => MAC,
        Platform::Linux => LINUX,
    }
}
