//! First-class navigation. Sessions are not buried in Settings.

/// Primary navigation (sidebar).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nav {
    /// Machine pressure cards.
    Overview,
    /// Logical sessions.
    Sessions,
    /// Process activity and saved disk scans.
    History,
    /// Project output and native tool storage.
    Cleanup,
    /// Drives, partitions, space and disk health.
    Disks,
    /// Project heat. Opens as a Cleanup tab; hidden from the sidebar.
    Projects,
    /// Browser process trees.
    Browser,
    /// Programs and tasks that start automatically.
    Startup,
    /// Local services and their host-process load.
    Services,
    /// Live sockets and per-process traffic.
    Network,
    /// Alerts for suspicious traffic, apps and file access; package advisories.
    Watch,
    /// Encrypted folder for tokens, passkeys, and pinned files.
    Vault,
    /// AI storage. Opens as a Cleanup tab; hidden from the sidebar.
    Ai,
    /// Local settings.
    Settings,
}

/// Where a deep link lands: a screen, or a screen plus its sub-view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dest {
    /// A screen as last left.
    Screen(Nav),
    /// Cleanup → Project output (the former Review screen).
    ProjectOutput,
    /// Cleanup → Projects.
    Projects,
    /// History → Disk scans (the former Scan history screen).
    DiskScans,
    /// Cleanup → Explorer (the former Explorer screen).
    Explorer,
    /// Vault → one of its tabs. Built by Disks and the tray panel, not yet by P0 code.
    #[allow(dead_code)]
    VaultView(crate::top_tabs::VaultView),
    /// Settings → one of its tabs ("Settings…" links of Drive Sync).
    #[allow(dead_code)]
    SettingsView(crate::top_tabs::SettingsView),
    /// A header tab of any screen: the screen and the tab in one value.
    #[allow(dead_code)] // Built by the metric modals' footer links (package O).
    Tab(crate::top_tabs::TabKey),
}

impl Nav {
    /// Sidebar order.
    pub const ALL: [Self; 12] = [
        Self::Overview,
        Self::Sessions,
        Self::History,
        Self::Network,
        Self::Watch,
        Self::Cleanup,
        Self::Disks,
        Self::Browser,
        Self::Startup,
        Self::Services,
        Self::Vault,
        Self::Settings,
    ];

    /// Short label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Sessions => "Sessions",
            Self::History => "History",
            Self::Cleanup => "Cleanup",
            Self::Disks => "Disks",
            Self::Projects => "Projects",
            Self::Browser => "Browser",
            Self::Startup => "Startup",
            Self::Services => "Services",
            Self::Network => "Network",
            Self::Watch => "Watch",
            Self::Ai => "Cleanup",
            Self::Vault => "Vault",
            Self::Settings => "Settings",
        }
    }

    /// Sidebar section heading.
    #[must_use]
    pub const fn section(self) -> &'static str {
        match self {
            Self::Overview | Self::Sessions | Self::History | Self::Network | Self::Watch => "LIVE",
            Self::Cleanup | Self::Projects | Self::Disks | Self::Ai => "DISK",
            Self::Browser | Self::Startup | Self::Services => "WORKSPACE",
            Self::Vault | Self::Settings => "APP",
        }
    }

    /// Sidebar glyph.
    #[must_use]
    pub const fn glyph(self) -> crate::icons::Glyph {
        match self {
            Self::Overview => crate::icons::Glyph::Overview,
            Self::Sessions => crate::icons::Glyph::Sessions,
            Self::History => crate::icons::Glyph::History,
            Self::Cleanup => crate::icons::Glyph::Review,
            Self::Disks => crate::icons::Glyph::Volume,
            Self::Projects => crate::icons::Glyph::Projects,
            Self::Browser => crate::icons::Glyph::Browser,
            Self::Startup => crate::icons::Glyph::History,
            Self::Services => crate::icons::Glyph::Sessions,
            Self::Network => crate::icons::Glyph::Network,
            Self::Watch => crate::icons::Glyph::Tab(crate::icons::TabGlyph::Shield),
            Self::Ai => crate::icons::Glyph::Review,
            Self::Vault => crate::icons::Glyph::Tab(crate::icons::TabGlyph::Lock),
            Self::Settings => crate::icons::Glyph::Settings,
        }
    }

    /// Sidebar entries. The App Store edition has no browser companion.
    #[must_use]
    pub const fn visible(self) -> bool {
        !matches!(self, Self::Projects | Self::Ai)
            && !(crate::edition::STORE && matches!(self, Self::Browser))
    }

    /// Screens that paint the live process table. Other screens keep the last sample.
    #[must_use]
    pub const fn needs_live_sample(self) -> bool {
        matches!(
            self,
            Self::Overview
                | Self::Sessions
                | Self::History
                | Self::Browser
                | Self::Startup
                | Self::Services
                | Self::Network
        )
    }
}

impl Dest {
    /// Sidebar item this destination highlights.
    #[must_use]
    pub const fn nav(self) -> Nav {
        match self {
            Self::Screen(nav) => nav,
            Self::ProjectOutput | Self::Projects | Self::Explorer => Nav::Cleanup,
            Self::DiskScans => Nav::History,
            Self::VaultView(_) => Nav::Vault,
            Self::SettingsView(_) => Nav::Settings,
            Self::Tab(key) => key.nav(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merged_screens_route_to_their_parent() {
        assert_eq!(Nav::ALL.len(), 12);
        let at = |nav| Nav::ALL.iter().position(|item| *item == nav).unwrap();
        assert_eq!(at(Nav::Startup), at(Nav::Browser) + 1);
        assert_eq!(at(Nav::Services), at(Nav::Startup) + 1);
        assert_eq!(at(Nav::Vault), at(Nav::Services) + 1);
        assert!(Nav::Startup.needs_live_sample());
        assert!(Nav::Services.needs_live_sample());
        assert_eq!(Nav::Startup.section(), "WORKSPACE");
        assert_eq!(Nav::Services.section(), "WORKSPACE");
        assert!(!Nav::Ai.visible());
        assert_eq!(Nav::Ai.section(), "DISK");
        assert_eq!(Nav::Ai.label(), "Cleanup");
        assert_eq!(Dest::Explorer.nav(), Nav::Cleanup);
        assert_eq!(Dest::ProjectOutput.nav(), Nav::Cleanup);
        assert_eq!(Dest::Projects.nav(), Nav::Cleanup);
        assert_eq!(Dest::DiskScans.nav(), Nav::History);
        assert!(!Nav::Projects.visible());
        assert!(Nav::Network.visible());
        assert!(Nav::Watch.visible());
        assert_eq!(Nav::Watch.label(), "Watch");
        assert_eq!(Nav::Watch.section(), "LIVE");
        assert_eq!(
            Nav::Watch.glyph(),
            crate::icons::Glyph::Tab(crate::icons::TabGlyph::Shield)
        );
        assert!(Nav::Vault.visible());
        assert_eq!(
            Nav::Vault.glyph(),
            crate::icons::Glyph::Tab(crate::icons::TabGlyph::Lock)
        );
        let sync = Dest::VaultView(crate::top_tabs::VaultView::Sync);
        assert_eq!(sync.nav(), Nav::Vault);
        let tab = Dest::SettingsView(crate::top_tabs::SettingsView::Vault);
        assert_eq!(tab.nav(), Nav::Settings);
        assert!(!Nav::Watch.needs_live_sample());
        assert!(!Nav::Vault.needs_live_sample());
        assert_eq!(Dest::Screen(Nav::Ai).nav(), Nav::Ai);
        let sections: Vec<_> = Nav::ALL.iter().map(|nav| nav.section()).collect();
        assert_eq!(sections.first(), Some(&"LIVE"));
        assert_eq!(sections.last(), Some(&"APP"));
        assert!(Nav::Overview.needs_live_sample());
        assert!(Nav::Sessions.needs_live_sample());
        assert!(Nav::History.needs_live_sample());
        assert!(Nav::Network.needs_live_sample());
        assert!(Nav::Browser.needs_live_sample());
        assert!(!Nav::Cleanup.needs_live_sample());
        assert!(!Nav::Disks.needs_live_sample());
        assert!(Nav::Disks.visible());
        assert_eq!(Nav::Disks.label(), "Disks");
        assert_eq!(Nav::Disks.section(), "DISK");
        assert_eq!(Nav::Disks.glyph(), crate::icons::Glyph::Volume);
        let at = |nav| Nav::ALL.iter().position(|item| *item == nav).unwrap();
        assert_eq!(at(Nav::Disks), at(Nav::Cleanup) + 1);
        assert!(!Nav::Projects.needs_live_sample());
        assert!(!Nav::Ai.needs_live_sample());
        assert!(!Nav::Settings.needs_live_sample());
    }
}
