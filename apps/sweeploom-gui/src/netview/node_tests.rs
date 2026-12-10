//! Clicks, labels, folded members, facts and words of the node modal.

use eframe::egui::{self, Rect, Shape, pos2, vec2};
use std::collections::HashSet;
use sweeploom_core::ProcessKey;

use super::fixtures;
use super::node::NodeRef;
use super::sankey_click::{Click, click_of};
use super::sankey_model::{self as model, Model};
use super::sankey_paint::{self as paint, Hit, Scene};
use super::sankey_paths::SankeyPath;
use crate::app::SweepLoomApp;

fn collect_text(shape: &Shape, out: &mut String) {
    match shape {
        Shape::Text(text) => {
            out.push_str(text.galley.text());
            out.push('\n');
        }
        Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect_text(shape, out)),
        _ => {}
    }
}

/// Every string a frame painted.
pub(super) fn texts(output: &egui::FullOutput) -> String {
    let mut out = String::new();
    for clipped in &output.shapes {
        collect_text(&clipped.shape, &mut out);
    }
    out
}

/// An app that never touches the OS, with the fake flow history.
pub(super) fn app_with_flows(bytes: bool) -> SweepLoomApp {
    let mut app = crate::app::for_layout_tests();
    app.net.inject_fake(&fixtures::owners(), bytes);
    app
}

fn path(app: usize, service: &str, dest: &str, value: f64) -> SankeyPath {
    SankeyPath {
        process: (
            ProcessKey {
                pid: app as u32 + 1,
                started_at_unix_ms: 1,
            },
            format!("app{app}"),
        ),
        procs: 1,
        service: service.to_owned(),
        dest: dest.to_owned(),
        source: None,
        value,
        count: value as u32,
        bytes: 0,
    }
}

pub(super) fn spread(apps: usize, services: usize, dests: usize) -> Vec<SankeyPath> {
    let mut out = Vec::new();
    for a in 0..apps {
        for s in 0..services {
            for d in 0..dests {
                let value = 1.0 + ((a * 7 + s * 3 + d) % 11) as f64;
                out.push(path(
                    a,
                    &format!("svc{s}"),
                    &format!("d{d}.example.com"),
                    value,
                ));
            }
        }
    }
    out
}

fn rect() -> Rect {
    Rect::from_min_size(pos2(10.0, 20.0), vec2(700.0, 330.0))
}

/// A scene of `apps` x `services` x `dests` paths, laid out in 700 x 330.
pub(super) fn scene(ui: &egui::Ui, apps: usize, services: usize, dests: usize) -> Scene {
    scene_of(ui, model::build(&spread(apps, services, dests), 260.0))
}

fn scene_of(ui: &egui::Ui, built: Model) -> Scene {
    paint::build(ui, built, rect(), false)
}

fn with_scene(apps: usize, services: usize, dests: usize, check: impl FnOnce(&Scene)) {
    let ctx = egui::Context::default();
    let mut check = Some(check);
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            if let Some(check) = check.take() {
                check(&scene(ui, apps, services, dests));
            }
        });
    });
}

fn position(scene: &Scene, wanted: impl Fn(&model::Node) -> bool) -> usize {
    scene.model.nodes.iter().position(wanted).expect("node")
}

#[test]
fn click_results_follow_the_spec() {
    with_scene(3, 3, 4, |scene| {
        let nodes = &scene.model.nodes;
        let app = position(scene, |n| n.col == 0 && !n.other);
        let service = position(scene, |n| n.col == 1);
        let dest = position(scene, |n| n.col == 2);
        let plain = |at, ctrl| click_of(scene, Hit::Node(at), ctrl);
        assert!(matches!(
            plain(app, false),
            Some(Click::Node(NodeRef::App { .. }))
        ));
        assert!(matches!(plain(app, true), Some(Click::InspectApp(_))));
        assert!(matches!(
            plain(service, false),
            Some(Click::Node(NodeRef::Service { .. }))
        ));
        assert!(matches!(
            plain(service, true),
            Some(Click::Node(NodeRef::Service { .. }))
        ));
        assert!(matches!(
            plain(dest, false),
            Some(Click::Node(NodeRef::Dest { .. }))
        ));
        let band = |wanted: &dyn Fn(usize) -> bool, ctrl| {
            let at = (scene.model.links.iter())
                .position(|link| wanted(nodes[link.from].col))
                .expect("band");
            click_of(scene, Hit::Band(at), ctrl)
        };
        assert!(matches!(
            band(&|from| from == 0, false),
            Some(Click::Node(NodeRef::Link {
                dest: None,
                single: true,
                ..
            }))
        ));
        assert!(matches!(
            band(&|from| from == 1, false),
            Some(Click::Node(NodeRef::Link { dest: Some(_), .. }))
        ));
        // Ctrl+click keeps the direct jump to Flows.
        assert!(matches!(
            band(&|from| from == 0, true),
            Some(Click::Band {
                dest: None,
                app: Some(_),
                ..
            })
        ));
        assert!(matches!(
            band(&|from| from == 1, true),
            Some(Click::Band { dest: Some(_), .. })
        ));
    });
}

#[test]
fn folded_nodes_open_the_other_modal_from_their_bands() {
    with_scene(12, 10, 20, |scene| {
        let nodes = &scene.model.nodes;
        let other = |col: usize| position(scene, |n| n.col == col && n.other);
        for col in 0..3 {
            let click = click_of(scene, Hit::Node(other(col)), false);
            assert!(
                matches!(&click, Some(Click::Node(NodeRef::Other { col: c, .. })) if *c as usize == col)
            );
        }
        let from_other_app =
            (scene.model.links.iter()).position(|l| nodes[l.from].col == 0 && nodes[l.from].other);
        let into_other_dest = (scene.model.links.iter())
            .position(|l| nodes[l.from].col == 1 && nodes[l.to].other && nodes[l.to].col == 2);
        for (at, col) in [(from_other_app, 0), (into_other_dest, 2)] {
            let click = click_of(scene, Hit::Band(at.expect("band")), false);
            assert!(
                matches!(&click, Some(Click::Node(NodeRef::Other { col: c, .. })) if *c == col),
                "{click:?}"
            );
        }
    });
}

#[test]
fn a_band_click_filters_by_pid_or_quoted_name() {
    let key = ProcessKey {
        pid: 12,
        started_at_unix_ms: 1,
    };
    let band = |app, app_name: &str, dest: Option<&str>| Click::Band {
        app,
        app_name: app_name.to_owned(),
        service: "HTTPS".to_owned(),
        dest: dest.map(str::to_owned),
    };
    let one = band(Some(key), "chrome.exe", None);
    assert_eq!(one.filter().as_deref(), Some("pid:12 HTTPS"));
    let many = band(None, "Google Chrome Helper", None);
    assert_eq!(
        many.filter().as_deref(),
        Some("\"Google Chrome Helper\" HTTPS")
    );
    let stage2 = band(Some(key), "x", Some("this computer"));
    assert_eq!(stage2.filter().as_deref(), Some("\"this computer\""));
}

#[test]
fn a_label_hits_its_node_and_a_hidden_one_hits_nothing() {
    with_scene(12, 10, 20, |scene| {
        let mut shown = 0;
        for at in 0..scene.model.nodes.len() {
            let label = scene.labels[at];
            if scene.layout.nodes[at].height() < 10.0 {
                assert_eq!(label, Rect::NOTHING, "node {at} is too short for a label");
                continue;
            }
            shown += 1;
            assert_eq!(
                paint::hit_test(scene, label.center()),
                Some(Hit::Node(at)),
                "node {at}"
            );
        }
        assert!(shown > 0);
    });
}

#[test]
fn the_band_area_just_outside_a_service_pill_is_a_band() {
    with_scene(3, 3, 4, |scene| {
        let mut found = false;
        for at in (0..scene.model.nodes.len()).filter(|&at| scene.model.nodes[at].col == 1) {
            let pill = scene.labels[at];
            for dy in -8..=8 {
                let outside = pos2(pill.left() - 3.0, pill.center().y + dy as f32);
                match paint::hit_test(scene, outside) {
                    Some(Hit::Node(hit)) => {
                        assert_ne!(hit, at, "left of the pill is not the label")
                    }
                    Some(Hit::Band(_)) => found = true,
                    None => {}
                }
            }
        }
        assert!(found, "bands run up to the pill");
    });
}

#[test]
fn other_members_are_the_names_not_kept_and_the_label_counts_them() {
    let built = model::build(&spread(12, 10, 20), 260.0);
    for col in 0..3 {
        let other = (built.nodes.iter())
            .find(|n| n.col == col && n.other)
            .expect("Other");
        assert_eq!(
            other.label,
            format!("Other ({})", other.members.len()),
            "column {col}"
        );
        let named: HashSet<&str> = (built.nodes.iter())
            .filter(|n| n.col == col && !n.other)
            .map(|n| n.label.as_str())
            .collect();
        // Only the destination column can list a name that also has its own
        // node: the band cap folds some of its bands.
        if col < 2 {
            assert!((other.members.iter()).all(|name| !named.contains(name.as_str())));
        }
        let mut sorted = other.members.clone();
        sorted.sort();
        assert_eq!(sorted, other.members, "sorted");
    }
    assert!(
        built
            .nodes
            .iter()
            .filter(|n| !n.other)
            .all(|n| n.members.is_empty())
    );
}

#[test]
fn the_destination_other_counts_cap_folded_names_too() {
    // Three destinations fit the column, so only the band cap folds them.
    let built = model::build_capped(&spread(6, 8, 3), 260.0, 10);
    let other = (built.nodes.iter())
        .find(|n| n.col == 2 && n.other)
        .expect("Other");
    assert_eq!(other.members.len(), 3);
    assert_eq!(other.label, "Other (3)");
}
