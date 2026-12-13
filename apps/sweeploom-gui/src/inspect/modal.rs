//! The `egui::Modal`: surface, header, tab bar, body and the keyboard rules.

use std::collections::HashSet;
use std::time::Instant;

use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Layout, Rect, Sense, Shadow, UiBuilder, vec2,
};
use sweeploom_core::ProcessKey;

use super::scope::{self, State};
use super::{Action, InspectTab, Open, apply, body, disk, header, header_model, keys, view};
use crate::app::SweepLoomApp;
use crate::icons::{Glyph, TabGlyph};
use crate::theme;
use crate::widgets::{self, TAB_BAR_HEIGHT, TabSpec};

const FADE_S: f32 = 0.12;
pub(super) const PAD: f32 = 20.0;

/// Draw after `CentralPanel`. No-op when closed.
pub(crate) fn show(ctx: &egui::Context, app: &mut SweepLoomApp) {
    let Some(mut open) = app.inspect.open.take() else {
        return;
    };
    prepare(ctx, app, &mut open);
    let state = scope::state(&open, app);
    let screen = app.nav;
    let actions = draw(ctx, app, &mut open, state);
    // A view that sent the user to another screen (Open Browser) ends the modal.
    let keep = apply::run(ctx, app, &mut open, actions) && app.nav == screen;
    debug_assert!(
        app.inspect.open.is_none(),
        "views must not reopen the modal"
    );
    if keep && app.inspect.open.is_none() {
        app.inspect.open = Some(open);
    } else if let Some(id) = open.return_focus.filter(|_| !keep) {
        ctx.memory_mut(|memory| memory.request_focus(id));
    }
}

/// Bookkeeping before the draw: liveness, the I/O probe and the open-files job.
fn prepare(ctx: &egui::Context, app: &mut SweepLoomApp, open: &mut Open) {
    scope::refresh(open, app);
    // The probes read the machine as it is now, so they follow the live scope
    // even while the screens show a past moment (D11).
    let keys = scope::job_keys(open, app);
    let now = Instant::now();
    app.inspect.io.set_ctx(ctx);
    app.inspect.io.sync_scope(&keys);
    app.inspect.io.poll(now);
    let running = scope::running_now(open, app);
    let listed = scope::disk_keys(&keys, app);
    let wanted = open.tab == InspectTab::Disk && running;
    let focused = ctx.input(|input| input.focused);
    let visible = wanted && (focused || app.inspect.disk.lacks(&listed));
    app.inspect.disk.drive(now, &listed, visible, Some(ctx));
}

pub(crate) fn backdrop(ctx: &egui::Context, fade: f32) -> Color32 {
    let heavy = ctx.style().visuals.dark_mode || theme::is_cyber();
    Color32::from_black_alpha(((if heavy { 150.0 } else { 90.0 }) * fade) as u8)
}

pub(crate) fn surface(ui: &egui::Ui) -> Frame {
    let dark = ui.visuals().dark_mode;
    Frame::new()
        .fill(theme::card_fill(ui))
        .stroke(theme::card_stroke(ui))
        .corner_radius(CornerRadius::same(14))
        .shadow(Shadow {
            offset: [0, 12],
            blur: 40,
            spread: 0,
            color: Color32::from_black_alpha(if dark { 110 } else { 46 }),
        })
}

/// Width and height from the window, within the spec's clamps.
pub(super) fn size_for(screen: egui::Vec2) -> egui::Vec2 {
    vec2(
        (screen.x * 0.86).clamp(760.0, 1280.0),
        (screen.y * 0.86).clamp(520.0, 920.0),
    )
}

fn draw(ctx: &egui::Context, app: &mut SweepLoomApp, open: &mut Open, state: State) -> Vec<Action> {
    let mut actions = Vec::new();
    let size = size_for(ctx.content_rect().size());
    let fade = (open.opened_at.elapsed().as_secs_f32() / FADE_S).clamp(0.0, 1.0);
    if fade < 1.0 {
        ctx.request_repaint();
    }
    let modal = egui::Modal::new(egui::Id::new("sweeploom-inspect"))
        .frame(Frame::NONE)
        .backdrop_color(veil(ctx, fade, open.over))
        .show(ctx, |ui| {
            ui.multiply_opacity(fade);
            surface(ui).show(ui, |ui| {
                ui.set_min_size(size);
                ui.set_max_size(size);
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                content(ui, size, app, open, state, &mut actions);
            });
        });
    if open.over && fade < 1.0 {
        ctx.move_to_top(modal.response.layer_id);
    }
    if modal.should_close() {
        actions.push(Action::Close);
    }
    actions
}

/// The veil behind the Inspector: the lighter 60-alpha one when it sits over a metric modal.
pub(super) fn veil(ctx: &egui::Context, fade: f32, over: bool) -> Color32 {
    if over {
        crate::widgets::modal::backdrop(ctx, fade, true)
    } else {
        backdrop(ctx, fade)
    }
}

pub(crate) fn hairline(ui: &egui::Ui, rect: Rect) {
    ui.painter()
        .hline(rect.x_range(), rect.bottom() - 0.5, theme::card_stroke(ui));
}

fn content(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    app: &mut SweepLoomApp,
    open: &mut Open,
    state: State,
    actions: &mut Vec<Action>,
) {
    let (top, _) = ui.allocate_exact_size(vec2(size.x, header::HEIGHT), Sense::hover());
    header::draw(ui, top, &header_model::model(app, open, state), actions);
    hairline(ui, top);
    let (bar, _) = ui.allocate_exact_size(vec2(size.x, TAB_BAR_HEIGHT), Sense::hover());
    tab_strip(ui, bar, app, open, actions);
    let body = Rect::from_min_size(
        ui.cursor().min,
        vec2(size.x, size.y - header::HEIGHT - TAB_BAR_HEIGHT),
    );
    ui.allocate_rect(body, Sense::hover());
    body::body_for(ui, body, app, open, state, actions);
    keys::shortcuts(ui.ctx(), open, actions);
    keys::escape(ui.ctx(), open, actions);
    let ctx = ui.ctx();
    open.field_focus = ctx
        .memory(|memory| memory.focused())
        .filter(|id| egui::TextEdit::load_state(ctx, *id).is_some());
}

fn tab_strip(
    ui: &mut egui::Ui,
    bar: Rect,
    app: &SweepLoomApp,
    open: &Open,
    actions: &mut Vec<Action>,
) {
    let keys = scope::keys(open, app);
    let mut info = TabSpec::new(InspectTab::Overview, "Overview");
    info.glyph = Some(Glyph::Tab(TabGlyph::Info));
    let mut net = TabSpec::new(InspectTab::Network, "Network");
    net.glyph = Some(Glyph::Tab(TabGlyph::Flows));
    net.badge = network_badge(app, &keys);
    // Open files and I/O are only read live: say so while a past moment is shown.
    let disk_label = if app.rewind.is_rewound() {
        "Disk · now"
    } else {
        "Disk"
    };
    let mut disk_tab = TabSpec::new(InspectTab::Disk, disk_label);
    disk_tab.glyph = Some(Glyph::Disk);
    disk_tab.badge = disk::badge(app, &scope::job_keys(open, app)).map(|count| count.to_string());
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(bar)
            .layout(Layout::top_down(Align::Min)),
    );
    let mut tab = open.tab;
    if widgets::tab_bar(&mut child, &mut tab, &[info, net, disk_tab]) {
        actions.push(Action::Tab(tab));
    }
}

/// Open flows over the keys in scope, as a badge. None until sockets are read.
fn network_badge(app: &SweepLoomApp, keys: &[ProcessKey]) -> Option<String> {
    let snapshot = app.snapshot.as_ref()?;
    let wanted: HashSet<&ProcessKey> = keys.iter().collect();
    let count = view::flow_count(
        snapshot
            .processes
            .iter()
            .filter(|process| wanted.contains(&process.key)),
    );
    (count.ready && count.open > 0).then(|| count.open.to_string())
}

#[cfg(test)]
mod over_tests {
    use super::*;
    use crate::inspect::tests::key;
    use crate::inspect::{InspectTab, Subject};

    #[test]
    fn opening_over_a_metric_modal_uses_the_light_veil_and_a_plain_open_clears_it() {
        let ctx = egui::Context::default();
        assert_eq!(veil(&ctx, 1.0, true).a(), 60);
        assert!(veil(&ctx, 1.0, false).a() > 60);
        let mut inspect = crate::inspect::Inspect::default();
        let subject = Subject::Process(key(7));
        inspect.open_over(subject, InspectTab::Overview, None);
        assert!(inspect.is_open() && inspect.is_over());
        inspect.open(subject, InspectTab::Overview, None);
        assert!(!inspect.is_over(), "a fresh open is a normal modal");
        inspect.open_over(subject, InspectTab::Network, None);
        inspect.close();
        assert!(!inspect.is_open() && !inspect.is_over());
    }
}
