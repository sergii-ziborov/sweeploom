//! Static help behind the header `?` mark. Live status lines stay in the screens.

use std::borrow::Cow;

use crate::app::SweepLoomApp;
use crate::nav::Nav;

const CLEANUP: &str = "Reclaim disk by source. Project output covers generated builds, dependencies and temp files across your projects; the other sources list native tool storage. Every cleanup shows its exact targets before confirmation.";
const EXPLORER: &str = "Folder inspector. Symlinks are not followed. Scan runs in the background. Use the arrow to expand, checkbox to select, or right-click for actions. Double-click to scan a folder. Size shows allocated disk blocks.";
const SESSIONS: &str = "Logical sessions sit on the OS process tree. Click a row for members. A forgotten shell under Claude can be stopped without ending the agent.";
const NETWORK: &str = "Processes lists who talks to whom; select a row for its sockets. Flows is one row per connection, colored like Wireshark. Map shows where connections go in the last 5 minutes. Ports lists every open port with its owner, how far it can be reached and what you can do about it.";
const BROWSER: &str = "Process trees group a browser. Tabs is one process per row: the address when the OS has it, sockets, and close.";
const OVERVIEW: &str =
    "Live pressure across memory, CPU and disk. Click a tile or a session to open it.";
const WATCH: &str = "Watch looks at traffic, apps and sensitive files while SweepLoom is open and raises an alert for patterns that are often malicious. It only observes and never stops anything. No alert does not mean safe.";
const ADVISORIES: &str = "Known vulnerabilities from OSV for packages this machine can name. That covers system packages on Debian, Ubuntu, Alpine, AlmaLinux and Rocky, plus pip, npm, Cargo, RubyGems and Composer.";
/// Names the file manager and the bin of this OS.
fn ai() -> String {
    format!(
        "Select rows to inspect in {}. Clean regenerable caches/logs or explicitly move history and generated media to the {}. Credentials, databases and managed worktrees remain protected.",
        crate::platform::file_manager(),
        crate::platform::trash_name()
    )
}
const DISKS: &str = "Disks and partitions on this computer. Looking never changes anything. Changes run in a separate admin helper after Windows asks for permission; each one shows a before-and-after preview and asks you to type the drive letter. Easy to delete means a cleanup tool can remove it and it comes back by itself or is not needed.";
const DISKS_ACTIVITY: &str = "How hard your disks work, now and over the last weeks. SweepLoom reads the disks' own counters once a second while this tab is open and once a minute otherwise. History stays on this computer; blank cells mean SweepLoom was not running.";
const DISKS_STORE: &str = "Mounted volumes and where their space goes. Partition changes are in the full open-source edition.";
const SETTINGS: &str = "Local-only. Telemetry stays off.";
const DRIVE_SYNC: &str = "Copies chosen folders onto a chosen drive when it is plugged in, and keeps dated archive copies of anything it replaces. A drive can also lock this computer when it is pulled out. Copy mode never deletes on the drive.";
const PINS: &str = "Pinned repository files are kept encrypted in the vault folder and move only by fast-forward. Sync stops if the two copies diverge.";
const VAULT_STORE: &str = "The folder stays encrypted. A passphrase opens it. Sync fast-forwards pinned files and stops if the copies diverge.";
const VAULT_FULL: &str = "The folder stays encrypted. A passphrase or a platform passkey opens it. Sync fast-forwards pinned files and stops if the copies diverge.";

/// Help text for the current screen. History has none: its hints are tab tips.
pub(super) fn help(app: &SweepLoomApp) -> Cow<'static, str> {
    if app.nav == Nav::Ai {
        return Cow::Owned(ai());
    }
    if app.nav == Nav::Disks {
        let base = if crate::edition::STORE {
            DISKS_STORE
        } else {
            DISKS
        };
        return Cow::Owned(format!("{base} {DISKS_ACTIVITY}"));
    }
    Cow::Borrowed(match app.nav {
        Nav::Cleanup | Nav::Projects if app.native_cleanup.shows_explorer() => EXPLORER,
        Nav::Cleanup | Nav::Projects => CLEANUP,
        Nav::Sessions => SESSIONS,
        Nav::Network => NETWORK,
        Nav::Browser => BROWSER,
        Nav::Overview => OVERVIEW,
        Nav::Watch if app.watch.view() == crate::watch::WatchView::Packages => ADVISORIES,
        Nav::Watch => WATCH,
        Nav::Settings => SETTINGS,
        Nav::Vault if app.vault_view == crate::top_tabs::VaultView::Sync => DRIVE_SYNC,
        Nav::Vault if app.vault_view == crate::top_tabs::VaultView::Pins => PINS,
        Nav::Vault if crate::edition::STORE => VAULT_STORE,
        Nav::Vault => VAULT_FULL,
        Nav::Ai | Nav::History | Nav::Disks => "",
    })
}
