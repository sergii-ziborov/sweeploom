//! Headless renders of the node modal: what it says, how it stacks over the
//! Inspector, which keys it owns and what its buttons do.

use std::time::{Duration, UNIX_EPOCH};

use eframe::egui::{self, Event, Key, Modifiers, Pos2, Rect, Shape, vec2};
use sweeploom_core::ProcessKey;

use super::node::{NodeOpen, NodeRef, NodeTab, show_node};
use super::node_tests::{app_with_flows, texts};
use crate::app::SweepLoomApp;
use crate::inspect::{Ghost, InspectTab, Subject};
use crate::nav::Nav;

pub(super) fn key() -> ProcessKey {
    ProcessKey {
        pid: 1000,
        started_at_unix_ms: 1_700_000_000_000,
    }
}

pub(super) fn service() -> NodeOpen {
    let node = NodeRef::Service {
        label: "HTTPS".to_owned(),
    };
    NodeOpen::new(node, false, true)
}

/// One frame of everything chrome draws over the page: Inspector, then node.
pub(super) fn frame(
    ctx: &egui::Context,
    app: &mut SweepLoomApp,
    events: Vec<Event>,
) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 860.0))),
        events,
        ..egui::RawInput::default()
    };
    ctx.run(input, |ctx| {
        crate::inspect::show(ctx, app);
        show_node(ctx, app);
    })
}

fn press(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

/// An app on Network with fake flows and the node open on the screen.
pub(super) fn screen_app(open: NodeOpen) -> SweepLoomApp {
    let mut app = app_with_flows(false);
    app.nav = Nav::Network;
    app.net.ui.node = Some(open);
    app
}

/// An app whose Inspector is open on its Network tab with the node over it.
pub(super) fn stacked_app() -> SweepLoomApp {
    let mut app = app_with_flows(false);
    app.nav = Nav::Overview;
    let ghost = Ghost {
        name: "chrome.exe".to_owned(),
        pid: 1000,
        started: UNIX_EPOCH + Duration::from_secs(1_700_000_000),
        ended: None,
    };
    app.inspect.open_ghost(key(), ghost, None);
    if let Some(net) = app.inspect.net_mut() {
        net.node = Some(service());
    }
    app
}

#[test]
fn the_modal_names_the_node_and_says_what_it_is() {
    let ctx = egui::Context::default();
    let nodes = [
        NodeRef::App {
            name: "chrome.exe".to_owned(),
            rep: key(),
        },
        NodeRef::Service {
            label: "HTTPS".to_owned(),
        },
        NodeRef::Dest {
            group: "github.com".to_owned(),
        },
        NodeRef::Other {
            col: 2,
            label: "Other (2)".to_owned(),
            members: vec!["a.com".to_owned(), "b.com".to_owned()],
            also: Vec::new(),
        },
    ];
    for (node, chip) in nodes
        .into_iter()
        .zip(["App", "Service", "Destination", "Other"])
    {
        let title = super::node_text::title(&node);
        let mut app = screen_app(NodeOpen::new(node, false, true));
        frame(&ctx, &mut app, Vec::new());
        let text = texts(&frame(&ctx, &mut app, Vec::new()));
        for expect in [
            title.as_str(),
            chip,
            "WHAT THIS IS",
            "Details",
            "Connections",
            "Copy",
            "Close",
        ] {
            assert!(
                text.contains(expect),
                "{chip}: missing {expect:?} in {text}"
            );
        }
    }
}

#[test]
fn connections_without_bytes_say_so_and_there_is_no_alerts_tab() {
    let ctx = egui::Context::default();
    let mut open = service();
    open.tab = NodeTab::Connections;
    let mut app = screen_app(open);
    frame(&ctx, &mut app, Vec::new());
    let text = texts(&frame(&ctx, &mut app, Vec::new()));
    assert!(text.contains("Traffic sizes need admin rights."), "{text}");
    assert!(text.contains("sample interval"), "{text}");
    assert!(!text.contains("Alerts"), "no Watch alerts, no tab: {text}");
}

#[test]
fn a_node_that_is_not_on_network_does_not_follow_the_user() {
    let ctx = egui::Context::default();
    let mut app = screen_app(service());
    app.nav = Nav::Overview;
    frame(&ctx, &mut app, Vec::new());
    assert!(!super::node_open(&app));
}

#[test]
fn the_node_modal_sits_over_the_inspector_and_esc_closes_it_first() {
    let ctx = egui::Context::default();
    let mut app = stacked_app();
    frame(&ctx, &mut app, Vec::new());
    let text = texts(&frame(&ctx, &mut app, Vec::new()));
    assert!(text.contains("WHAT THIS IS"), "node over Inspector: {text}");
    // One Esc closes only the node modal.
    frame(&ctx, &mut app, vec![press(Key::Escape, Modifiers::NONE)]);
    assert!(app.inspect.is_open(), "the Inspector stays");
    assert!(!super::node_open(&app));
    // The next one closes the Inspector.
    frame(&ctx, &mut app, Vec::new());
    frame(&ctx, &mut app, vec![press(Key::Escape, Modifiers::NONE)]);
    assert!(!app.inspect.is_open());
}

#[test]
fn ctrl_2_picks_the_nodes_inner_tab_not_the_inspectors() {
    let ctx = egui::Context::default();
    let mut app = stacked_app();
    frame(&ctx, &mut app, Vec::new());
    frame(&ctx, &mut app, vec![press(Key::Num2, Modifiers::COMMAND)]);
    let tab = app
        .inspect
        .net()
        .and_then(|net| net.node.as_ref())
        .map(|node| node.tab);
    assert_eq!(tab, Some(NodeTab::Connections));
    let _ = (InspectTab::Overview, Subject::Process(key()));
}

#[test]
fn ctrl_tab_leaves_the_header_tab_alone_only_while_the_node_is_open() {
    let ctx = egui::Context::default();
    let run = |app: &mut SweepLoomApp| {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 860.0))),
            events: vec![press(Key::Tab, Modifiers::COMMAND)],
            ..egui::RawInput::default()
        };
        let _ = ctx.run(input, |ctx| crate::chrome::draw(ctx, app));
    };
    let mut app = screen_app(service());
    app.net.view = crate::top_tabs::NetView::Map;
    run(&mut app);
    assert_eq!(app.net.view, crate::top_tabs::NetView::Map);
    // Without the node the same key cycles the tabs.
    app.net.ui.node = None;
    run(&mut app);
    assert_ne!(app.net.view, crate::top_tabs::NetView::Map);
}

fn circles(shape: &Shape, found: &mut Vec<(f32, egui::Color32)>) {
    match shape {
        Shape::Circle(circle) => found.push((circle.radius, circle.fill)),
        Shape::Vec(all) => all.iter().for_each(|shape| circles(shape, found)),
        _ => {}
    }
}

#[test]
fn a_marker_is_a_dot_of_radius_4_in_the_severity_tone() {
    use crate::watch::{Mark, Severity};
    let ctx = egui::Context::default();
    let mut found = Vec::new();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let scene = super::node_tests::scene(ui, 6, 4, 5);
            let marks: Vec<Option<Mark>> = (0..scene.model.nodes.len())
                .map(|at| {
                    (at == 0).then_some(Mark {
                        severity: Severity::Medium,
                        count: 1,
                    })
                })
                .collect();
            super::sankey_marks::paint(ui, &scene, &marks);
            let caution = crate::theme::tone(ui, Severity::Medium.tone());
            assert_eq!(caution, crate::theme::tone(ui, crate::theme::Tone::Caution));
        });
    });
    for clipped in &output.shapes {
        circles(&clipped.shape, &mut found);
    }
    assert!(
        found.iter().any(|(radius, _)| (*radius - 4.0).abs() < 1e-3),
        "{found:?}"
    );
}
