//! Sankey model, layout, paint and hit-test checks.

use std::time::{Duration, UNIX_EPOCH};

use eframe::egui::{self, Rect, pos2, vec2};
use sweeploom_core::ProcessKey;

use super::ctx::NetCtx;
use super::fixtures;
use super::sankey_layout::{self as lay, LabelWidths};
use super::sankey_model::{self as model, ColorKey, Model};
use super::sankey_paint::{self as paint, Hit};
use super::sankey_paths::{SankeyPath, Weight, collect};

fn path(app: usize, service: &str, dest: &str, value: f64) -> SankeyPath {
    SankeyPath {
        process: (
            ProcessKey {
                pid: app as u32,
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

fn spread(apps: usize, services: usize, dests: usize) -> Vec<SankeyPath> {
    let mut out = Vec::new();
    for a in 0..apps {
        for s in 0..services {
            for d in 0..dests {
                out.push(path(
                    a,
                    &format!("svc{s}"),
                    &format!("dest{d}.example.com"),
                    1.0 + ((a * 7 + s * 3 + d) % 11) as f64,
                ));
            }
        }
    }
    out
}

fn widths() -> LabelWidths {
    LabelWidths {
        left: 150.0,
        right: 170.0,
    }
}

fn rect() -> Rect {
    Rect::from_min_size(pos2(10.0, 20.0), vec2(700.0, 330.0))
}

fn count_in(model: &Model, col: usize) -> usize {
    model.nodes.iter().filter(|node| node.col == col).count()
}

#[test]
fn top_n_comes_from_the_height_and_other_is_last() {
    let paths = spread(12, 10, 20);
    let height = 260.0;
    let built = model::build(&paths, height);
    let [apps, services, dests] = model::limits(height);
    assert_eq!([apps, services, dests], [6, 8, 11]);
    assert_eq!(count_in(&built, 0), apps);
    assert_eq!(count_in(&built, 1), services);
    assert_eq!(count_in(&built, 2), dests);
    let order = lay::order_columns(&built);
    for col in &order {
        let last = *col.last().unwrap();
        assert!(built.nodes[last].other, "Other closes the column");
        assert!(
            col[..col.len() - 1]
                .iter()
                .all(|&at| !built.nodes[at].other)
        );
    }
    let total: f64 = paths.iter().map(|p| p.value).sum();
    assert!(
        (built.total - total).abs() < 1e-6,
        "folding keeps the weight"
    );
    for col in 0..3 {
        let sum: f64 = built
            .nodes
            .iter()
            .filter(|n| n.col == col)
            .map(|n| n.value)
            .sum();
        assert!((sum - total).abs() < 1e-6, "column {col} carries the total");
    }
}

#[test]
fn small_heights_still_keep_a_minimum() {
    assert_eq!(model::limits(10.0), [3, 3, 4]);
    assert_eq!(model::limits(900.0), [6, 8, 12]);
}

#[test]
fn band_thickness_at_each_node_adds_up_to_its_height() {
    let built = model::build(&spread(5, 6, 9), 280.0);
    let placed = lay::layout(&built, rect(), widths());
    for (at, node) in placed.nodes.iter().enumerate() {
        let leaving: f32 = built
            .links
            .iter()
            .enumerate()
            .filter(|(_, link)| link.from == at)
            .map(|(l, _)| placed.bands[l].src.1 - placed.bands[l].src.0)
            .sum();
        let entering: f32 = built
            .links
            .iter()
            .enumerate()
            .filter(|(_, link)| link.to == at)
            .map(|(l, _)| placed.bands[l].dst.1 - placed.bands[l].dst.0)
            .sum();
        if leaving > 0.0 {
            assert!((leaving - node.height()).abs() < 0.5, "out of node {at}");
        }
        if entering > 0.0 {
            assert!((entering - node.height()).abs() < 0.5, "into node {at}");
        }
    }
}

#[test]
fn all_zero_weights_never_produce_nan() {
    let paths = vec![path(0, "HTTPS", "a.com", 0.0), path(1, "DNS", "b.com", 0.0)];
    let built = model::build(&paths, 200.0);
    let placed = lay::layout(&built, rect(), widths());
    for node in &placed.nodes {
        assert!(node.min.is_finite() && node.max.is_finite());
    }
    for band in &placed.bands {
        assert!(
            [
                band.x0, band.x1, band.src.0, band.src.1, band.dst.0, band.dst.1
            ]
            .iter()
            .all(|v| v.is_finite())
        );
    }
    assert!(model::build(&[], 200.0).nodes.is_empty());
}

#[test]
fn gutters_keep_the_bars_clear_of_the_labels() {
    let built = model::build(&spread(3, 3, 4), 260.0);
    let placed = lay::layout(&built, rect(), widths());
    let (gl, gr) = lay::gutters(widths());
    assert_eq!((gl, gr), (150.0, 170.0));
    let plot = placed.plot;
    for node in &placed.nodes {
        assert!(node.left() >= plot.left() + gl - 0.01);
        assert!(node.right() <= plot.right() - gr + 0.01);
    }
    let (narrow, wide) = (
        lay::gutters(LabelWidths {
            left: 10.0,
            right: 10.0,
        }),
        lay::gutters(LabelWidths {
            left: 900.0,
            right: 900.0,
        }),
    );
    assert_eq!(narrow, (120.0, 140.0));
    assert_eq!(wide, (180.0, 200.0));
}

#[test]
fn one_process_colors_by_service_and_several_by_app() {
    let single = model::build(&spread(1, 4, 5), 300.0);
    assert!(single.by_service);
    let colors: std::collections::HashSet<String> = single
        .links
        .iter()
        .filter(|link| single.nodes[link.from].col == 1)
        .map(|link| format!("{:?}", link.color))
        .collect();
    assert!(colors.len() > 1, "bands differ by service");
    let many = model::build(&spread(3, 4, 5), 300.0);
    assert!(!many.by_service);
    for link in &many.links {
        assert_eq!(
            link.color, many.nodes[link.app].color,
            "bands carry their app's color"
        );
        assert_ne!(link.color, ColorKey::Neutral);
    }
}

#[test]
fn hit_tests_find_nodes_and_bands() {
    let at = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
    let history = fixtures::history_at(&fixtures::owners(), false, at);
    let ctx = NetCtx::new(&history, None, None);
    let paths = collect(&ctx, Weight::Connections, false);
    let egui_ctx = egui::Context::default();
    let _ = egui_ctx.run(egui::RawInput::default(), |c| {
        egui::CentralPanel::default().show(c, |ui| {
            let built = model::build(&paths, rect().height() - 2.0 * lay::PAD - lay::HEADER);
            let scene = paint::build(ui, built, rect(), false);
            let node = scene.layout.nodes[0];
            assert_eq!(paint::hit_test(&scene, node.center()), Some(Hit::Node(0)));
            let band = &scene.edges[0];
            let mid = band.top.len() / 2;
            let inside = pos2(
                band.top[mid].x,
                (band.top[mid].y + band.bottom[mid].y) / 2.0,
            );
            assert!(matches!(
                paint::hit_test(&scene, inside),
                Some(Hit::Band(_))
            ));
            assert_eq!(paint::hit_test(&scene, pos2(-50.0, -50.0)), None);
            assert!(!scene.mesh.vertices.is_empty());
            assert_eq!(scene.mesh.indices.len() % 3, 0);
        });
    });
}

#[test]
fn scene_building_handles_zero_one_and_many_paths() {
    for count in [0_usize, 1, 500] {
        let paths = spread(1, 1, count.max(1));
        let paths = &paths[..count.min(paths.len())];
        let started = std::time::Instant::now();
        let built = model::build(paths, 300.0);
        let placed = lay::layout(&built, rect(), widths());
        let edges: Vec<_> = placed.bands.iter().map(paint::sample).collect();
        let took = started.elapsed();
        assert_eq!(edges.len(), built.links.len());
        if !cfg!(debug_assertions) {
            assert!(
                took < Duration::from_millis(2),
                "{count} paths took {took:?}"
            );
        }
    }
}

#[test]
fn many_bands_fold_into_other_destinations() {
    let paths = spread(6, 8, 12);
    let capped = model::build_capped(&paths, 600.0, 40);
    let second: usize = capped
        .links
        .iter()
        .filter(|l| capped.nodes[l.from].col == 1)
        .count();
    assert!(second <= 40 + 6 * 8, "folded: {second}");
    let total: f64 = paths.iter().map(|p| p.value).sum();
    assert!((capped.total - total).abs() < 1e-6);
}
