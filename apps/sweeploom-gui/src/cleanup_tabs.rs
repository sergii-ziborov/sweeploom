//! Cleanup header tabs. A child of `native_cleanup`, so it reads the private state.

use super::{Focus, NativeCleanup, Pane};
use crate::app::SweepLoomApp;
use crate::format::{format_bytes, format_bytes_bound};
use crate::icons::{Glyph, TabGlyph};
use crate::top_tabs::{Badge, BadgeKind, CleanupTab, TabKey, TopTab};

fn current(state: &NativeCleanup) -> CleanupTab {
    match state.focus {
        Focus::Output => CleanupTab::Output,
        Focus::Projects => CleanupTab::Projects,
        Focus::Source => CleanupTab::Source(state.pane),
        Focus::Explorer => CleanupTab::Explorer,
    }
}

fn short(pane: Pane) -> (&'static str, Glyph) {
    match pane {
        Pane::Docker => ("Docker", Glyph::Tab(TabGlyph::Container)),
        Pane::Ios => ("Xcode", Glyph::Tab(TabGlyph::Phone)),
        Pane::Caches => ("Packages", Glyph::Tab(TabGlyph::Package)),
        Pane::Apps => ("Caches", Glyph::Tab(TabGlyph::AppCache)),
        Pane::Models => ("AI models", Glyph::Tab(TabGlyph::Model)),
        Pane::Data => ("Archives", Glyph::Tab(TabGlyph::Archive)),
    }
}

fn size_badge(bytes: u64, complete: bool) -> Option<Badge> {
    (bytes > 0).then(|| Badge {
        text: format_bytes_bound(bytes, complete),
        kind: BadgeKind::Size,
    })
}

/// Listed size of one source, once its listing is in.
fn pane_bytes(cleanup: &NativeCleanup, pane: Pane) -> Option<u64> {
    let listing = cleanup.panes[&pane].listing.as_ref()?;
    Some(
        listing
            .items
            .iter()
            .filter_map(|item| item.bytes)
            .fold(0_u64, u64::saturating_add),
    )
}

fn explorer_tip(app: &SweepLoomApp) -> String {
    let (Some(report), Some(at)) = (&app.inventory, app.inventory_at) else {
        return "Explorer and disk map".to_owned();
    };
    format!(
        "Scanned {} {} · {} used",
        crate::format::short_path(&report.root),
        crate::format::ago(crate::scan_history::now_ms(), at),
        format_bytes(report.tree.disk_bytes())
    )
}

/// Output, Projects, one tab per visible source, then Explorer.
pub(crate) fn top_tabs(app: &SweepLoomApp) -> (Vec<TopTab>, TabKey) {
    let mut output = TopTab::plain(
        TabKey::Cleanup(CleanupTab::Output),
        Glyph::Tab(TabGlyph::Layers),
        "Output",
        "Project output",
    );
    if let Some((bytes, complete)) = crate::screens::review_bytes(app) {
        output.badge = size_badge(bytes, complete);
    }
    let projects = TopTab::plain(
        TabKey::Cleanup(CleanupTab::Projects),
        Glyph::Projects,
        "Projects",
        "Projects",
    );
    let mut tabs = vec![output, projects];
    for &pane in Pane::visible() {
        let (label, glyph) = short(pane);
        let mut tab = TopTab::plain(
            TabKey::Cleanup(CleanupTab::Source(pane)),
            glyph,
            label,
            pane.label(),
        );
        if let Some(bytes) = pane_bytes(&app.native_cleanup, pane) {
            tab.badge = size_badge(bytes, true);
        }
        tabs.push(tab);
    }
    let mut explorer = TopTab::plain(
        TabKey::Cleanup(CleanupTab::Explorer),
        Glyph::Explorer,
        "Explorer",
        "Explorer and disk map",
    );
    explorer.tip = explorer_tip(app);
    if app.scan_rx.is_some() {
        explorer.badge = Some(Badge {
            text: String::new(),
            kind: BadgeKind::Busy,
        });
    }
    tabs.push(explorer);
    for tab in &mut tabs {
        if let Some(badge) = tab.badge.as_ref().filter(|b| b.kind == BadgeKind::Size) {
            tab.tip = format!("{} · {}", tab.long, badge.text);
        }
    }
    (tabs, TabKey::Cleanup(current(&app.native_cleanup)))
}

/// Switch the Cleanup sub-tab.
pub(crate) fn pick_tab(app: &mut SweepLoomApp, tab: CleanupTab) {
    match tab {
        CleanupTab::Output => app.native_cleanup.show_project(),
        CleanupTab::Projects => app.native_cleanup.show_projects(),
        CleanupTab::Source(pane) => {
            app.native_cleanup.focus = Focus::Source;
            app.native_cleanup.pane = pane;
            // The one read a source gets on its own: when it is first picked.
            if app.native_cleanup.panes[&pane].needs_scan() {
                app.refresh_native_pane(pane);
            }
        }
        CleanupTab::Explorer => app.native_cleanup.show_explorer(),
    }
    app.nav = crate::nav::Nav::Cleanup;
}
