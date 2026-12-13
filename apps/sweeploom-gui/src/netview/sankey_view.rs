//! The Sankey map as a widget: title, empty states, cached scene, hover
//! tooltip and clicks.

use std::sync::Arc;

use eframe::egui::{self, CursorIcon, RichText, Sense, Ui, vec2};

use super::ctx::NetCtx;
use super::flow_history::WINDOW;
use super::fmt;
use super::sankey_click::click_of;
use super::sankey_draw::paint;
use super::sankey_layout::{HEADER, PAD};
use super::sankey_marks;
use super::sankey_model as model;
use super::sankey_paint::{self as scene_mod, Hit, Scene, hit_test};
use super::sankey_paths::{Weight, collect};
use super::sankey_tip;
use crate::theme;
use crate::widgets;

pub(crate) use super::sankey_click::Click;

/// Shortest map that is worth drawing.
const MIN_HEIGHT: f32 = 220.0;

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
    #[cfg(test)]
    ui.data_mut(|data| {
        data.insert_temp(egui::Id::new(("sankey-last-scene", id)), Arc::clone(&scene));
    });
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
    let marks = sankey_marks::marks(ctx, &scene);
    sankey_marks::paint(ui, &scene, &marks);
    let hit = hover?;
    // Nodes, their labels and bands all answer a click.
    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    let alerts = match hit {
        Hit::Node(at) => marks.get(at).copied().flatten(),
        Hit::Band(_) => None,
    };
    sankey_tip::show(&response, &scene, hit, &window, alerts);
    if !response.clicked() {
        return None;
    }
    click_of(&scene, hit, ui.input(|input| input.modifiers.command))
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
    // A past moment never freezes: every moment is rebuilt.
    let paused = ctx.local_pause(paused);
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
