//! `SWEEPLOOM_SHOTS_FAKE=net,disk,watch`: synthetic data for the shot tour. Debug builds only.

use std::time::Instant;

use sweeploom_core::ProcessKey;
use sweeploom_procio::{Access, Listing, OpenFile, OpenKind};

use crate::app::SweepLoomApp;
use crate::inspect::DiskEntry;

/// Which synthetic data sets the tour asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Fake {
    /// Deterministic flows for the Network screen and the modal.
    pub net: bool,
    /// Disk tab listings.
    pub disk: bool,
    /// Demo items for the move-to-bin confirmation, created in the isolated home.
    pub trash: bool,
    /// Fixture Watch alerts.
    pub watch: bool,
    /// The fake machine of the Disks screen: two disks, health, maps and a fake runner.
    pub disks: bool,
    /// Fake vault items; no session or vault file is read.
    pub vault: bool,
    /// Fake drives for Drive Sync and the tray panel; no device is touched.
    pub sync: bool,
    /// Fake host for the Overview metric modals: CPU, memory, network, GPU and 7 days of history.
    pub vitals: bool,
    /// Fake disk activity: counters, 28 days of hours and a backup at 02:00.
    pub activity: bool,
    /// Made-up browser, Electron and editor sessions with window and tab titles.
    pub inspector: bool,
    /// A demo machine for the Ports tab: listeners and a Windows Firewall policy.
    pub ports: bool,
    /// A made-up ten minutes of history for the rewind timeline.
    pub rewind: bool,
    /// A made-up saved Explorer scan of a drive, with projects and unreadable folders.
    pub explorer: bool,
    /// The fake host with a stopped GPU, a nearly full iGPU and an old driver (also sets itals).
    pub gpu_problems: bool,
}

impl Fake {
    /// Read the variable. Empty or unset means no fake data.
    pub(super) fn from_env() -> Self {
        Self::parse(&std::env::var("SWEEPLOOM_SHOTS_FAKE").unwrap_or_default())
    }

    fn parse(text: &str) -> Self {
        let has = |name: &str| text.split(',').any(|part| part.trim() == name);
        Self {
            net: has("net"),
            disk: has("disk"),
            trash: has("trash"),
            watch: has("watch"),
            disks: has("disks"),
            vault: has("vault"),
            sync: has("sync"),
            vitals: has("vitals") || has("gpu-problems"),
            activity: has("activity"),
            inspector: has("inspector"),
            ports: has("ports"),
            rewind: has("rewind"),
            explorer: has("explorer"),
            gpu_problems: has("gpu-problems"),
        }
    }
}

fn file(path: &str, write: bool) -> OpenFile {
    OpenFile {
        path: path.into(),
        kind: OpenKind::File,
        read: true,
        write,
    }
}

/// A partial listing for `key`: a few files and a timed-out batch.
pub(super) fn partial_disk(app: &mut SweepLoomApp, key: ProcessKey) {
    let items = vec![
        file("/var/log/sweeploom/app.log", true),
        file("/home/user/project/src/main.rs", false),
        file("/home/user/project/target/debug/deps/app.d", true),
        OpenFile {
            path: "/home/user/project".into(),
            kind: OpenKind::Dir,
            read: false,
            write: false,
        },
    ];
    let listing = Listing::Files {
        items,
        truncated: false,
        timed_out: true,
        skipped: 12,
    };
    app.inspect.inject_fake_disk(
        key,
        DiskEntry {
            listing,
            at: Instant::now(),
        },
    );
}

/// A denied listing for `key`, as for a process that needs administrator rights.
pub(super) fn denied_disk(app: &mut SweepLoomApp, key: ProcessKey) {
    app.inspect.inject_fake_disk(
        key,
        DiskEntry {
            listing: Listing::Denied(Access::Elevated),
            at: Instant::now(),
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_variable_names_data_sets() {
        assert_eq!(Fake::parse(""), Fake::default());
        assert_eq!(
            Fake::parse("net"),
            Fake {
                net: true,
                ..Fake::default()
            }
        );
        assert_eq!(
            Fake::parse("disk, net"),
            Fake {
                net: true,
                disk: true,
                ..Fake::default()
            }
        );
        assert!(Fake::parse("inspector").inspector && !Fake::parse("inspector").net);
        assert!(Fake::parse("trash").trash && !Fake::parse("trash").net);
        assert!(Fake::parse("watch").watch && !Fake::parse("watch").net);
        assert!(Fake::parse("disks").disks && !Fake::parse("disks").disk);
        assert!(Fake::parse("disk").disk && !Fake::parse("disk").disks);
        assert!(Fake::parse("vault").vault && !Fake::parse("vault").sync);
        assert!(Fake::parse("sync").sync && !Fake::parse("sync").vault);
        assert!(Fake::parse("net,disk,disks,watch,vault,sync").sync);
        assert!(Fake::parse("vitals").vitals && !Fake::parse("vitals").activity);
        assert!(Fake::parse("activity").activity && !Fake::parse("activity").vitals);
        assert!(Fake::parse("net,disk,disks,watch,vault,sync,vitals,activity").activity);
        assert!(Fake::parse("ports").ports && !Fake::parse("ports").net);
        assert!(Fake::parse("rewind").rewind && !Fake::parse("rewind").net);
        let problems = Fake::parse("gpu-problems");
        assert!(problems.gpu_problems && problems.vitals && !Fake::parse("vitals").gpu_problems);
        assert_eq!(Fake::parse("network"), Fake::default());
    }
}
