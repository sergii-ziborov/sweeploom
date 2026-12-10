//! Network header tabs.

use crate::app::SweepLoomApp;
use crate::icons::{Glyph, TabGlyph};
use crate::top_tabs::{Badge, BadgeKind, NetView, TabKey, TopTab};

fn tab(
    view: NetView,
    glyph: Glyph,
    label: &'static str,
    long: &'static str,
    count: usize,
) -> TopTab {
    let mut tab = TopTab::plain(TabKey::Network(view), glyph, label, long);
    if count > 0 {
        let text = count.to_string();
        tab.tip = format!("{long} \u{00b7} {text}");
        tab.badge = Some(Badge {
            text,
            kind: BadgeKind::Count,
        });
    }
    tab
}

/// Processes that have sockets, as the Processes table lists them.
fn process_count(app: &SweepLoomApp) -> usize {
    app.snapshot.as_ref().map_or(0, |snapshot| {
        snapshot
            .processes
            .iter()
            .filter(|process| {
                let net = &process.network;
                net.connections_available
                    && (!net.listening_ports.is_empty()
                        || !net.peers.is_empty()
                        || !net.remotes.is_empty()
                        || net.observed_rx_bytes + net.observed_tx_bytes > 0)
            })
            .count()
    })
}

/// Processes, Flows, Map, Listening. Badges: processes, open flows, ports.
pub(crate) fn top_tabs(app: &SweepLoomApp) -> (Vec<TopTab>, TabKey) {
    let (open, listening) = app.net.counts();
    let tabs = vec![
        tab(
            NetView::Processes,
            Glyph::Sessions,
            "Processes",
            "Processes",
            process_count(app),
        ),
        tab(
            NetView::Flows,
            Glyph::Tab(TabGlyph::Flows),
            "Flows",
            "Flows",
            open,
        ),
        tab(
            NetView::Map,
            Glyph::Tab(TabGlyph::Sankey),
            "Map",
            "Traffic map",
            0,
        ),
        tab(
            NetView::Listening,
            Glyph::Tab(TabGlyph::Antenna),
            "Listening",
            "Listening ports",
            listening,
        ),
    ];
    (tabs, TabKey::Network(app.net.view))
}

/// Switch the Network view.
pub(crate) fn pick_tab(app: &mut SweepLoomApp, view: NetView) {
    app.net.view = view;
}
