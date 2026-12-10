//! Header tabs of the Disks screen. Frozen (Disks P0): glyphs and badges of section 3.1.

use sweeploom_disks::HealthStatus;

use super::DisksView;
use crate::app::SweepLoomApp;
use crate::icons::{Glyph, TabGlyph};
use crate::top_tabs::{Badge, BadgeKind, TabKey, TopTab};

/// Tabs of the screen, and the selected one.
pub(crate) fn top_tabs(app: &SweepLoomApp) -> (Vec<TopTab>, TabKey) {
    let disks = &app.disks;
    let tab = |view: DisksView, glyph: Glyph, label: &'static str, long: &'static str| {
        TopTab::plain(TabKey::Disks(view), glyph, label, long)
    };
    let mut drives = tab(
        DisksView::Drives,
        Glyph::Volume,
        "Drives",
        "Drives and partitions",
    );
    if let Some(snapshot) = disks.data.snapshot() {
        drives.badge = Some(Badge {
            text: snapshot.disks.len().to_string(),
            kind: BadgeKind::Count,
        });
    }
    let activity = tab(
        DisksView::Activity,
        Glyph::Tab(TabGlyph::Flows),
        "Activity",
        "Disk throughput, busy time and temperature over time",
    );
    let mut space = tab(
        DisksView::SpaceMap,
        Glyph::Tab(TabGlyph::Layers),
        "Space map",
        "Where the space on a volume goes",
    );
    if let Some(bytes) = disks.ui.easy_bytes() {
        space.badge = Some(Badge {
            text: crate::format::format_bytes(bytes),
            kind: BadgeKind::Size,
        });
    }
    let mut layout = tab(
        DisksView::Layout,
        Glyph::Tab(TabGlyph::Grid),
        "Layout",
        "Physical layout of files on a volume",
    );
    if disks.data.job().is_some() {
        layout.badge = Some(Badge {
            text: "...".to_owned(),
            kind: BadgeKind::Busy,
        });
    }
    let mut health = tab(
        DisksView::Health,
        Glyph::Tab(TabGlyph::Pulse),
        "Health",
        "Temperature, wear and errors",
    );
    if needs_attention(app) {
        health.tip = "Health \u{b7} a disk needs attention".to_owned();
        health.badge = Some(Badge {
            text: "!".to_owned(),
            kind: BadgeKind::Warn,
        });
    }
    let tabs = [drives, activity, space, layout, health]
        .into_iter()
        .filter(|tab| match tab.key {
            TabKey::Disks(DisksView::Activity) => super::activity_visible(app),
            TabKey::Disks(view) => view.visible(),
            _ => false,
        })
        .collect();
    (tabs, TabKey::Disks(super::shown(disks.view)))
}

/// Any disk reports Warning or Failing.
fn needs_attention(app: &SweepLoomApp) -> bool {
    let Some(snapshot) = app.disks.data.snapshot() else {
        return false;
    };
    snapshot.disks.iter().any(|disk| {
        app.disks.data.health(&disk.id).is_some_and(|health| {
            matches!(health.status, HealthStatus::Warning | HealthStatus::Failing)
        })
    })
}

/// Switch the tab.
pub(crate) fn pick_tab(app: &mut SweepLoomApp, view: DisksView) {
    app.disks.view = view;
}
