//! The Sankey map as a widget: title, empty states, cached scene, hover
//! tooltip and clicks.

use std::sync::Arc;

use eframe::egui::{self, CursorIcon, RichText, Sense, Ui, vec2};
use sweeploom_core::ProcessKey;

use super::ctx::NetCtx;
use super::domain;
use super::flow_history::WINDOW;
use super::fmt;
use super::sankey_draw::{app_label, paint};
use super::sankey_layout::{HEADER, PAD};
use super::sankey_model as model;
use super::sankey_paint::{self as scene_mod, Hit, Scene, hit_test};
use super::sankey_paths::{Weight, collect};
use crate::format::format_bytes;
use crate::theme;
use crate::widgets;

/// Shortest map that is worth drawing.
const MIN_HEIGHT: f32 = 220.0;

/// What a click on the map asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Click {
    /// Open this app's process.
    App(ProcessKey),
    /// Show the flows to this destination.
    Dest(String),
}

#[derive(Clone, PartialEq)]
struct SceneKey {
    epoch: u32,
    scope: u64,
    rect: [i32; 4],
    bytes: bool,
    loopback: bool,
    look: (bool, bool),
}

#[derive(Clone)]
struct Cached {
    key: SceneKey,
    scene: Arc<Scene>,
}

fn span_of(ctx: &NetCtx) -> Option<std::time::Duration> {
    let (since, now) = (ctx.history.covered_since()?, ctx.history.now()?);
    Some(now.duration_since(since).unwrap_or_default().min(WINDOW))
}

fn heading(ui: &mut Ui, bytes: bool, span: Option<std::time::Duration>) -> String {
    let (what, by) = if bytes {
        ("Where traffic goes", "by bytes")
    } else {
        ("Where connections go", "by connection count")
    };
    let full = span.is_none_or(|span| span >= WINDOW);
    let window = match span {
        Some(span) if !full => format!("last {}", fmt::age(span)),
        _ => "last 5 min".to_owned(),
    };
    ui.label(
        RichText::new(format!("{what} \u{00b7} {window} \u{00b7} {by}"))
            .size(13.0)
            .strong(),
    );
    if let Some(span) = span.filter(|_| !full) {
        widgets::caption(
            ui,
            format!("Collecting\u{2026} {} s of 5 min", span.as_secs()),
        );
    }
    window
}

fn message(ui: &mut Ui, text: &str) {
    ui.add_space(12.0);
    widgets::caption(ui, text);
}

/// Draw the map in the space left in `ui`. `weight` falls back to connections
/// when the OS counts no bytes.
pub(crate) fn show(
    ui: &mut Ui,
    ctx: &NetCtx,
    id: &str,
    weight: Weight,
    loopback: bool,
    paused: bool,
) -> Option<Click> {
    let bytes = weight == Weight::Bytes && ctx.history.bytes_available();
    let span = span_of(ctx);
    if span.is_none() {
        message(ui, "Waiting for the first network sample\u{2026}");
        return None;
    }
    let window = heading(ui, bytes, span);
    let size = vec2(ui.available_width(), ui.available_height());
    if size.y < MIN_HEIGHT {
        message(ui, "Make the window taller to see the map.");
        return None;
    }
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let scene = cached_scene(ui, ctx, id, rect, bytes, loopback, paused);
    if scene.model.nodes.is_empty() {
        let text = empty_text(ctx, bytes);
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            text,
            egui::FontId::proportional(13.0),
            theme::muted(ui),
        );
        return None;
    }
    let hover = response.hover_pos().and_then(|pos| hit_test(&scene, pos));
    paint(ui, &scene, hover, ctx);
    let hit = hover?;
    let click = click_of(&scene, hit);
    if click.is_some() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let text = tooltip(&scene, hit, &window);
    response.clone().on_hover_ui_at_pointer(|ui| {
        ui.label(text);
    });
    if response.clicked() { click } else { None }
}

fn empty_text(ctx: &NetCtx, bytes: bool) -> &'static str {
    if ctx.records().next().is_none() {
        "No connections in this scope in the last 5 min."
    } else if bytes {
        "No bytes moved in the last 5 min."
    } else {
        "Nothing left this computer in the last 5 min."
    }
}

fn cached_scene(
    ui: &Ui,
    ctx: &NetCtx,
    id: &str,
    rect: egui::Rect,
    bytes: bool,
    loopback: bool,
    paused: bool,
) -> Arc<Scene> {
    let key = SceneKey {
        epoch: ctx.history.epoch,
        scope: ctx.scope_hash,
        rect: [
            rect.min.x as i32,
            rect.min.y as i32,
            rect.width() as i32,
            rect.height() as i32,
        ],
        bytes,
        loopback,
        look: (ui.visuals().dark_mode, theme::is_cyber()),
    };
    let slot = ui.id().with(("sankey-scene", id));
    let hit = ui.data(|data| data.get_temp::<Cached>(slot));
    if let Some(hit) = hit {
        let same_view =
            hit.key.scope == key.scope && hit.key.rect == key.rect && hit.key.look == key.look;
        if hit.key == key || (paused && same_view && hit.key.bytes == key.bytes) {
            return hit.scene;
        }
    }
    let weight = if bytes {
        Weight::Bytes
    } else {
        Weight::Connections
    };
    let paths = collect(ctx, weight, loopback);
    let plot_height = rect.height() - 2.0 * PAD - HEADER;
    let model = model::build(&paths, plot_height);
    let scene = Arc::new(scene_mod::build(ui, model, rect, bytes));
    ui.data_mut(|data| {
        data.insert_temp(
            slot,
            Cached {
                key,
                scene: Arc::clone(&scene),
            },
        );
    });
    scene
}

/// What clicking `hit` does.
#[must_use]
pub(crate) fn click_of(scene: &Scene, hit: Hit) -> Option<Click> {
    let nodes = &scene.model.nodes;
    let dest = |at: usize| {
        (!nodes[at].other && nodes[at].col == 2).then(|| Click::Dest(nodes[at].label.clone()))
    };
    match hit {
        Hit::Node(at) if nodes[at].col == 0 => nodes[at].process.map(Click::App),
        Hit::Node(at) => dest(at),
        Hit::Band(at) => {
            let link = &scene.model.links[at];
            if nodes[link.from].col == 0 {
                nodes[link.app].process.map(Click::App)
            } else {
                dest(link.to)
            }
        }
    }
}

/// Tooltip text of a hover target.
#[must_use]
pub(crate) fn tooltip(scene: &Scene, hit: Hit, window: &str) -> String {
    let m = &scene.model;
    let (head, count, bytes, extra) = match hit {
        Hit::Node(at) => {
            let node = &m.nodes[at];
            let name = if node.col == 0 {
                app_label(node)
            } else {
                node.label.clone()
            };
            let extra = node
                .source
                .map(|source| format!(" \u{00b7} name from {}", domain::source_label(source)))
                .unwrap_or_default();
            (name, node.count, node.bytes, extra)
        }
        Hit::Band(at) => {
            let link = &m.links[at];
            let app = &m.nodes[link.app].label;
            let (from, to) = (&m.nodes[link.from], &m.nodes[link.to]);
            let route = if from.col == 0 {
                format!("{} \u{203a} {}", from.label, to.label)
            } else {
                format!("{app} \u{203a} {} \u{203a} {}", from.label, to.label)
            };
            let extra = to
                .source
                .map(|source| format!(" \u{00b7} name from {}", domain::source_label(source)))
                .unwrap_or_default();
            (route, link.count, link.bytes, extra)
        }
    };
    let noun = if count == 1 {
        "connection"
    } else {
        "connections"
    };
    let mut text = format!(
        "{head} \u{00b7} {count} {noun} ({})",
        fmt::percent(f64::from(count), f64::from(m.total_count))
    );
    if scene.bytes {
        text.push_str(&format!(
            " \u{00b7} {} ({})",
            format_bytes(bytes),
            fmt::percent(bytes as f64, m.total_bytes as f64)
        ));
    }
    format!("{text} \u{00b7} {window}{extra}")
}
