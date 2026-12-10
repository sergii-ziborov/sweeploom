//! The node modal at the smallest and a roomy window, with Watch alerts present:
//! every kind and tab fits, and the Alerts tab shows only when there is
//! something to show.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Pos2, Rect, vec2};
use sweeploom_core::ProcessKey;

use super::ctx::NetCtx;
use super::fixtures;
use super::node::{Cooked, NodeOpen, NodeRef, NodeTab};
use super::node_facts;
use super::node_modal::{View, details_spill, draw};
use super::node_tests::texts;
use crate::watch::{AlertBrief, AlertId, Severity, Watch};

const SMALL: (f32, f32) = (880.0, 600.0);
const ROOMY: (f32, f32) = (1280.0, 800.0);

fn briefs(count: usize) -> Vec<AlertBrief> {
    (0..count)
        .map(|n| AlertBrief {
            id: AlertId(n as u64),
            severity: if n == 0 {
                Severity::High
            } else {
                Severity::Low
            },
            title: format!("Alert number {n}"),
            last_seen: SystemTime::now(),
        })
        .collect()
}

/// Draw the modal twice at `screen` and return its text and how far Details spilled.
fn draw_at(
    screen: (f32, f32),
    node: NodeRef,
    tab: NodeTab,
    alerts: usize,
    with_watch: bool,
    back: bool,
) -> (String, f32) {
    let owners = fixtures::owners();
    let at = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
    let history = fixtures::history_at(&owners, false, at);
    let watch = Watch::inert();
    let mut net = NetCtx::new(&history, None, None);
    if with_watch {
        net = net.with_watch(&watch);
    }
    let cooked = Cooked {
        facts: node_facts::facts(&net, &node, true),
        alerts: briefs(alerts),
    };
    let mut open = NodeOpen::new(node, false, true);
    open.tab = tab;
    open.back = back.then(|| NodeRef::Other {
        col: 2,
        label: "Other (3)".to_owned(),
        members: Vec::new(),
        also: Vec::new(),
    });
    let view = View {
        open: &open,
        net: &net,
        cooked: &cooked,
        cadence: Duration::from_secs(5),
        over_inspector: false,
    };
    let ctx = egui::Context::default();
    let mut text = String::new();
    for _ in 0..2 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(screen.0, screen.1))),
            ..egui::RawInput::default()
        };
        let output = ctx.run(input, |ctx| {
            draw(ctx, &view);
        });
        text = texts(&output);
    }
    (text, details_spill(&ctx))
}

fn kinds() -> Vec<NodeRef> {
    vec![
        NodeRef::App {
            name: "chrome.exe".to_owned(),
            rep: ProcessKey {
                pid: 1000,
                started_at_unix_ms: 1_700_000_000_000,
            },
        },
        NodeRef::Service {
            label: "HTTPS".to_owned(),
        },
        NodeRef::Dest {
            group: "1e100.net".to_owned(),
        },
        NodeRef::Link {
            app: "chrome.exe".to_owned(),
            rep: Some(ProcessKey {
                pid: 1000,
                started_at_unix_ms: 1_700_000_000_000,
            }),
            single: true,
            service: "HTTPS".to_owned(),
            dest: Some("1e100.net".to_owned()),
        },
        NodeRef::Link {
            app: "chrome.exe".to_owned(),
            rep: None,
            single: false,
            service: "HTTPS".to_owned(),
            dest: None,
        },
        NodeRef::Other {
            col: 2,
            label: "Other (2)".to_owned(),
            members: vec!["github.com".to_owned(), "1e100.net".to_owned()],
            also: Vec::new(),
        },
    ]
}

#[test]
fn every_kind_and_tab_fits_at_the_smallest_and_a_roomy_window() {
    for screen in [SMALL, ROOMY] {
        for node in kinds() {
            for tab in [NodeTab::Details, NodeTab::Connections, NodeTab::Alerts] {
                for back in [false, true] {
                    let kind = super::node_text::kind(&node);
                    let (text, spill) = draw_at(screen, node.clone(), tab, 2, true, back);
                    assert!(
                        spill <= 1.0,
                        "{kind} {tab:?} {screen:?} back={back}: {spill}"
                    );
                    assert!(text.contains("Alerts"), "{kind}: the tab is on offer");
                }
            }
        }
    }
}

#[test]
fn a_detail_page_with_alerts_shows_the_strip_and_the_alert_tab_lists_them() {
    let node = kinds().remove(2);
    let (text, _) = draw_at(SMALL, node.clone(), NodeTab::Details, 2, true, false);
    assert!(text.contains("2 Watch alerts about this"), "{text}");
    let (text, _) = draw_at(SMALL, node, NodeTab::Alerts, 2, true, false);
    for expect in ["Alert number 0", "Alert number 1", "High", "Low"] {
        assert!(text.contains(expect), "missing {expect:?} in {text}");
    }
}

#[test]
fn the_alerts_tab_needs_watch_and_at_least_one_alert() {
    let node = kinds().remove(1);
    let (text, _) = draw_at(SMALL, node.clone(), NodeTab::Details, 2, false, false);
    assert!(
        !text.contains("Alerts"),
        "no Watch (the App Store edition): {text}"
    );
    let (text, _) = draw_at(SMALL, node, NodeTab::Details, 0, true, false);
    assert!(!text.contains("Alerts"), "nothing to show: {text}");
}

#[test]
fn the_probe_sees_a_page_that_does_not_fit() {
    let node = kinds().remove(2);
    let (_, spill) = draw_at((400.0, 300.0), node, NodeTab::Details, 2, true, false);
    assert!(spill > 1.0, "a window this small must spill: {spill}");
}
