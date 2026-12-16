//! What each modal puts in the frame: header line, tab badges, body and footer links.

use eframe::egui;

use super::{Tab, Vital, cpu, disk, gpu, gpu_head, idle, memory, network};
use crate::app::SweepLoomApp;
use crate::disks::DisksView;
use crate::icons::Glyph;
use crate::nav::{Dest, Nav};
use crate::theme::Tone;
use crate::top_tabs::{NetView, SessionsView, TabKey};

/// The header of a modal.
pub(super) struct Head {
    pub glyph: Glyph,
    pub subtitle: String,
    pub value: String,
    pub tone: Tone,
}

/// Header of `vital`, from the latest reading.
pub(super) fn head(app: &SweepLoomApp, vital: Vital) -> Head {
    match vital {
        Vital::Cpu => cpu::head(app),
        Vital::Memory => memory::head(app),
        Vital::Disk => disk::head(app),
        Vital::Network => network::head(app),
        Vital::Gpu => gpu_head::head(app),
        Vital::Idle => idle::head(app),
    }
}

/// Count or size after a tab label.
pub(super) fn badge(app: &SweepLoomApp, vital: Vital, tab: Tab) -> Option<String> {
    let now = app.vitals.latest();
    let count = |n: usize| (n > 0).then(|| n.to_string());
    match (vital, tab) {
        (Vital::Cpu, Tab::Cores) => now.and_then(|n| count(n.info.cpu.logical_cores as usize)),
        (_, Tab::Apps) => count(app.snapshot.as_ref().map_or(0, |s| s.processes.len())),
        (Vital::Memory, Tab::Hardware) => now
            .and_then(|n| n.info.ram.installed)
            .map(crate::format::format_bytes),
        (Vital::Network, Tab::Adapters) => now.and_then(|n| count(n.adapters.len())),
        (Vital::Gpu, Tab::Engines) => now
            .and_then(|n| n.reading.gpu.as_ref())
            .and_then(|g| count(g.engines.len())),
        (Vital::Gpu, Tab::Overview | Tab::Npu) => count(gpu_head::issue_count(app, tab)),
        (Vital::Disk, Tab::Volumes) => count(app.volumes.len()),
        (Vital::Disk, Tab::Reclaim) => count(app.review.len()),
        _ => None,
    }
}

/// The body of the open tab.
pub(super) fn draw(app: &mut SweepLoomApp, ui: &mut egui::Ui, vital: Vital, tab: Tab) {
    match vital {
        Vital::Cpu => cpu::body(app, ui, tab),
        Vital::Memory => memory::body(app, ui, tab),
        Vital::Disk => disk::body(app, ui, tab),
        Vital::Network => network::body(app, ui, tab),
        Vital::Gpu => gpu::body(app, ui, tab),
        Vital::Idle => idle::body(app, ui),
    }
}

/// Caption and link chips of the footer; the last chip is the primary one.
pub(super) fn footer(app: &SweepLoomApp, vital: Vital, tab: Tab) -> (String, Vec<(String, Dest)>) {
    let store = crate::edition::STORE;
    let sessions =
        |view| (!store).then(|| ("Sessions ›".to_owned(), Dest::Tab(TabKey::Sessions(view))));
    let live = "Sampled every second while open · history stays on this device";
    let (caption, links): (&str, Vec<Option<(String, Dest)>>) = match vital {
        Vital::Cpu => (
            live,
            vec![
                Some(("History ›".into(), Dest::Screen(Nav::History))),
                sessions(SessionsView::AllApps),
            ],
        ),
        Vital::Memory => (live, vec![sessions(SessionsView::AllApps)]),
        Vital::Disk => (
            "Free space refreshes every 5 s while visible",
            vec![
                Some(("Cleanup ›".into(), Dest::ProjectOutput)),
                Some((
                    "Disks ›".into(),
                    Dest::Tab(TabKey::Disks(if tab == Tab::Activity {
                        DisksView::Activity
                    } else {
                        DisksView::Drives
                    })),
                )),
            ],
        ),
        Vital::Network => (
            "Interface counters, every second while open",
            vec![
                Some(("Map ›".into(), Dest::Tab(TabKey::Network(NetView::Map)))),
                Some(("Network ›".into(), Dest::Screen(Nav::Network))),
            ],
        ),
        Vital::Gpu => (
            if tab == Tab::Npu {
                "Windows GPU counters, every second while open \u{b7} the NPU is not kept in history"
            } else {
                "Windows GPU counters, every second while open"
            },
            vec![sessions(SessionsView::AllApps)],
        ),
        Vital::Idle => (idle::caption(app), vec![sessions(SessionsView::Dev)]),
    };
    (caption.to_owned(), links.into_iter().flatten().collect())
}
