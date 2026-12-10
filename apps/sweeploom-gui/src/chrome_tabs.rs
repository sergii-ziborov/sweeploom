//! Header strip: tabs, collapse modes, overflow menu, shortcuts and the help mark.

use std::hash::{Hash, Hasher};
use std::time::Duration;

use eframe::egui::{self, Color32, FontId, Id, Key, Modifiers, Rect, Sense, pos2, vec2};

use super::paint;
use crate::app::SweepLoomApp;
use crate::top_tabs::{Badge, BadgeKind, Header, TabKey};
#[path = "chrome_fit.rs"]
mod fit;
use fit::{Fit, FitState, TAB_GAP, TabW, TabWidths};

#[path = "chrome_tabs_paint.rs"]
mod draw;
use draw::{draw_tab, overflow, slide_bar};
pub(crate) use draw::{help_mark, title};

#[cfg(test)]
#[path = "chrome_tabs_tests.rs"]
mod tests;

pub(super) const TAB_H: f32 = 30.0;
pub(super) const RADIUS: f32 = 7.0;

fn fit_id() -> Id {
    Id::new("top-tab-fit")
}

/// Id of the overflow menu popup, for the shot tour.
#[cfg(debug_assertions)]
pub(crate) fn overflow_popup_id() -> Id {
    Id::new("top-tab-overflow").with("popup")
}

/// True when the strip hides some badges, so a screen should repeat them itself.
pub(crate) fn badges_hidden(ctx: &egui::Context) -> bool {
    let state = ctx.data(|data| data.get_temp::<FitState>(fit_id()));
    state.is_some_and(|state| state.mode != Fit::Full)
}

/// True when the strip has folded tabs into the overflow menu, for the shot tour.
#[cfg(debug_assertions)]
pub(crate) fn overflowing(ctx: &egui::Context) -> bool {
    let state = ctx.data(|data| data.get_temp::<FitState>(fit_id()));
    state.is_some_and(|state| matches!(state.mode, Fit::Overflow(_)))
}

fn label_width(painter: &egui::Painter, text: &str) -> f32 {
    painter
        .layout_no_wrap(text.to_owned(), FontId::proportional(13.0), Color32::WHITE)
        .size()
        .x
}

/// Pill width: the text, but never less than the widest value of its kind.
fn pill_width(painter: &egui::Painter, badge: &Badge) -> f32 {
    let reserve = match badge.kind {
        BadgeKind::Count => "9999",
        BadgeKind::Size => "999.9 GB",
        BadgeKind::Warn => "99 stale",
        BadgeKind::Busy => return 16.0,
    };
    let text = |text: &str| {
        let font = FontId::proportional(11.0);
        painter
            .layout_no_wrap(text.to_owned(), font, Color32::WHITE)
            .size()
            .x
    };
    text(&badge.text).max(text(reserve)) + 12.0
}

fn signature(header: &Header) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    header.tabs.iter().for_each(|tab| tab.key.hash(&mut hasher));
    hasher.finish()
}

fn settle(ctx: &egui::Context, widths: &TabWidths, available: f32, sig: u64) -> FitState {
    let now = ctx.input(|input| input.time);
    let prev = ctx.data(|data| data.get_temp::<FitState>(fit_id()));
    let next = fit::fit(widths, available, prev, now, sig);
    if prev != Some(next) {
        ctx.data_mut(|data| data.insert_temp(fit_id(), next));
    }
    if widths.tightest(available).rank() < next.mode.rank() {
        // A roomier mode fits but is still held back: look again once the hold ends.
        ctx.request_repaint_after(Duration::from_millis(2100));
    }
    next
}

/// Label and badge shown for a tab in `mode`.
fn parts(mode: Fit, selected: bool) -> (bool, bool) {
    match mode {
        Fit::Full => (true, true),
        Fit::SelectedBadge => (true, selected),
        Fit::NoBadges => (true, false),
        Fit::IconsOnly | Fit::Overflow(_) => (selected, false),
    }
}

/// Draw the strip into `available` px. Returns the tab clicked this frame.
pub(super) fn strip(ui: &mut egui::Ui, header: &Header, available: f32) -> Option<TabKey> {
    #[cfg(debug_assertions)]
    let available = super::shots::header_cap(ui.ctx()).map_or(available, |cap| available.min(cap));
    let (rect, _) = ui.allocate_exact_size(vec2(available.max(0.0), TAB_H), Sense::hover());
    let selected = (header.tabs.iter())
        .position(|tab| Some(tab.key) == header.selected)
        .unwrap_or(0);
    let painter = ui.painter().clone();
    let tabs = header.tabs.iter().map(|tab| TabW {
        label: label_width(&painter, tab.label),
        badge: tab.badge.as_ref().map_or(0.0, |b| pill_width(&painter, b)),
    });
    let widths = TabWidths {
        tabs: tabs.collect(),
        selected,
    };
    let state = settle(ui.ctx(), &widths, rect.width(), signature(header));
    let hidden = widths.hidden(state.mode);
    let (mut x, mut picked, mut chosen) = (rect.left(), None, None);
    for (i, tab) in header
        .tabs
        .iter()
        .enumerate()
        .filter(|(i, _)| !hidden.contains(i))
    {
        let width = widths.width_in(i, state.mode);
        let tab_rect =
            Rect::from_min_size(pos2(x, rect.center().y - TAB_H / 2.0), vec2(width, TAB_H));
        x += width + TAB_GAP;
        let is_selected = i == selected && header.selected.is_some();
        let (label, badge) = parts(state.mode, is_selected);
        let pill = tab
            .badge
            .as_ref()
            .filter(|_| badge)
            .map(|b| (b, widths.tabs[i].badge));
        if draw_tab(ui, tab_rect, tab, is_selected, label, pill) {
            picked = Some(tab.key);
        }
        if is_selected {
            chosen = Some(tab_rect);
        }
    }
    if !hidden.is_empty() {
        let mut rest: Vec<usize> = hidden;
        rest.sort_unstable();
        overflow(
            ui,
            pos2(x, rect.center().y - TAB_H / 2.0),
            header,
            &rest,
            &mut picked,
        );
    }
    slide_bar(ui, chosen, rect.center().y + 26.0);
    picked
}

/// `Cmd/Ctrl+Tab` cycles, `Cmd/Ctrl+1..9` jumps. Ignored while the Inspector is open.
pub(super) fn shortcuts(ctx: &egui::Context, app: &mut SweepLoomApp) {
    if app.inspect.is_open()
        || crate::netview::node_open(app)
        || crate::disks::dialog_open(app)
        || crate::drives::dialog_open(app)
        || crate::vitals::is_open(app)
        || app.vault.blocks_shortcuts()
    {
        return;
    }
    let cmd = Modifiers::COMMAND;
    let back = ctx.input_mut(|input| input.consume_key(cmd | Modifiers::SHIFT, Key::Tab));
    let forward = !back && ctx.input_mut(|input| input.consume_key(cmd, Key::Tab));
    if back || forward {
        crate::top_tabs::cycle(app, forward);
        release_focus(ctx);
        return;
    }
    const DIGITS: [Key; 9] = [
        Key::Num1,
        Key::Num2,
        Key::Num3,
        Key::Num4,
        Key::Num5,
        Key::Num6,
        Key::Num7,
        Key::Num8,
        Key::Num9,
    ];
    for (n, key) in DIGITS.into_iter().enumerate() {
        if ctx.input_mut(|input| input.consume_key(cmd, key)) {
            if let Some(tab) = crate::top_tabs::declare(app).tabs.get(n) {
                crate::top_tabs::pick(app, tab.key);
            }
            release_focus(ctx);
            return;
        }
    }
}

/// egui moves focus on every Tab press; give it back so nothing stays focused by accident.
fn release_focus(ctx: &egui::Context) {
    ctx.memory_mut(|memory| {
        if let Some(id) = memory.focused() {
            memory.surrender_focus(id);
        }
    });
}
