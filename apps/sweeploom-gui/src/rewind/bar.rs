//! The timeline bar: step buttons, the track with its scrubber, and the
//! readout, "Back to live" and window chip on the right.

use std::sync::Arc;
use std::time::SystemTime;

use eframe::egui::{self, Pos2, Rect, Sense};
use sweeploom_rewind::{Subject, unix_ms};

use super::{cursor, lifetime, out_of_window, pause, resume, seek, step};
use crate::app::SweepLoomApp;
use crate::nav::Nav;

#[path = "bar_api.rs"]
mod api;
#[path = "bar_bins.rs"]
mod binning;
#[path = "bar_buttons.rs"]
mod buttons;
#[path = "bar_data.rs"]
mod cache;
#[path = "bar_hover.rs"]
mod hover;
#[path = "bar_input.rs"]
mod input;
#[path = "bar_layout.rs"]
mod lay;
#[path = "paint.rs"]
mod paint;
#[path = "bar_track.rs"]
mod track;

#[cfg(test)]
#[path = "bar_hover_tests.rs"]
mod bar_hover_tests;
#[cfg(test)]
#[path = "bar_tests.rs"]
mod bar_tests;
#[cfg(test)]
#[path = "bins_tests.rs"]
mod bins_tests;
#[cfg(test)]
#[path = "fit_tests.rs"]
mod fit_tests;

use binning::{Bins, bins as bin_all, pin as pin_at};
use buttons::Glyph;
use cache::{Data, data};
use hover::Facts;
use input::act;
use lay::{Layout, for_bar, paint_readout};
use track::Look;

/// The bar paints something, so it shows on every timeline screen.
pub(super) const READY: bool = true;

/// Paint the bar into `ui`, which is `BAR_H` tall.
pub(crate) fn bar(ui: &mut egui::Ui, app: &mut SweepLoomApp) {
    let (lay, readout) = for_bar(ui, app);
    // The track has a 1-px frame, and one bin per pixel inside it.
    let width = (lay.track.width() - 2.0).max(1.0) as usize;
    let drag_id = ui.id().with("rewind-drag-axis");
    if !ui.input(|input| input.pointer.primary_down() || input.pointer.primary_released()) {
        ui.data_mut(|data| data.remove::<Arc<Data>>(drag_id));
    }
    let active = ui.data(|data| data.get_temp::<Arc<Data>>(drag_id));
    let data = active.or_else(|| data(ui.ctx(), app, width));
    draw_buttons(ui, app, &lay, can_seek(data.as_deref()));
    draw_track(ui, app, &lay, data.as_ref(), drag_id);
    buttons::window_chip(ui, lay.chip, app);
    if let (Some(rect), Some(text)) = (lay.readout, readout) {
        paint_readout(ui, rect, text);
    }
    if let Some(rect) = lay.live
        && buttons::live_button(ui, rect).clicked()
    {
        resume(app);
    }
}

fn draw_buttons(ui: &mut egui::Ui, app: &mut SweepLoomApp, lay: &Layout, ready: bool) {
    let rewound = app.rewind.is_rewound();
    let back = ready && !out_of_window(app);
    if buttons::glyph_button(ui, lay.left[0], Glyph::StepBack, back, "Step back (Left)").clicked() {
        step(app, -1);
    }
    let (glyph, tip) = if rewound {
        (Glyph::Play, "Back to live (Space)")
    } else {
        (Glyph::Pause, "Pause the timeline (Space)")
    };
    if buttons::glyph_button(ui, lay.left[1], glyph, ready || rewound, tip).clicked() {
        if rewound {
            resume(app);
        } else {
            pause(app);
        }
    }
    let tip = "Step forward (Right)";
    if buttons::glyph_button(ui, lay.left[2], Glyph::StepForward, ready && rewound, tip).clicked() {
        step(app, 1);
    }
}

/// The selected session, on the screens that select one.
fn selected_subject(app: &SweepLoomApp) -> Option<Subject> {
    matches!(app.nav, Nav::Sessions | Nav::Browser)
        .then_some(app.selected_session)
        .flatten()
        .map(Subject::Session)
}

/// What the bar shows when nothing is recorded yet.
fn empty_bins(app: &SweepLoomApp, width: usize) -> Bins {
    let now = unix_ms(SystemTime::now());
    let window = app.prefs.rewind.duration().as_millis() as u64;
    bin_all(&[], &[], (now.saturating_sub(window), now), width)
}

fn can_seek(data: Option<&Data>) -> bool {
    data.is_some_and(|data| {
        data.meta.error.is_none()
            && data
                .meta
                .oldest
                .zip(data.meta.newest)
                .is_some_and(|(first, last)| first < last)
    })
}

fn caption(app: &SweepLoomApp, data: Option<&Data>) -> String {
    if data.is_some_and(|data| data.meta.error.is_some()) {
        "Timeline stopped".to_owned()
    } else if app.rewind.is_rewound() && out_of_window(app) {
        "Older than timeline".to_owned()
    } else if can_seek(data) {
        "Timeline".to_owned()
    } else {
        "Timeline · collecting samples".to_owned()
    }
}

fn draw_track(
    ui: &mut egui::Ui,
    app: &mut SweepLoomApp,
    lay: &Layout,
    data: Option<&Arc<Data>>,
    drag_id: egui::Id,
) {
    let inner = lay.track.shrink(1.0);
    let id = ui.id().with("rewind-track");
    let ready = can_seek(data.map(Arc::as_ref));
    let sense = if ready {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let response = ui.interact(lay.track, id, sense);
    if ready && response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.drag_started_by(egui::PointerButton::Primary)
        && let Some(data) = data
    {
        ui.data_mut(|shared| shared.insert_temp(drag_id, Arc::clone(data)));
    }
    if response.drag_stopped_by(egui::PointerButton::Primary) {
        ui.data_mut(|shared| shared.remove::<Arc<Data>>(drag_id));
    }
    let empty;
    let (bins, meta) = if let Some(data) = data {
        (&data.bins, Some(&data.meta))
    } else {
        empty = empty_bins(app, inner.width() as usize);
        (&empty, None)
    };
    let subject = selected_subject(app)
        .and_then(|subject| lifetime(app, &subject))
        .map(|(from, to)| (bins.frac(unix_ms(from)), bins.frac(unix_ms(to))));
    let rewound = app.rewind.is_rewound();
    let pin = cursor(app)
        .filter(|_| rewound)
        .map(|at| pin_at(unix_ms(at), (bins.t0, bins.t1), out_of_window(app)));
    let forced = forced_hover(ui.ctx()).map(|frac| inner.left() + frac * inner.width());
    let hover_x = response
        .hover_pos()
        .filter(|_| !response.is_pointer_button_down_on())
        .map(|pos| pos.x)
        .or(forced);
    let look = Look {
        bins,
        pin,
        cut_frac: bins.cut_frac(meta.and_then(|meta| meta.cut_by_cap)),
        fast_frac: meta
            .and_then(|meta| meta.fast_from)
            .map(|from| bins.frac(from)),
        subject,
        hover_x,
        caption: caption(app, data.map(Arc::as_ref)),
        live: !rewound,
    };
    track::paint(ui, lay.track, &look);
    if let Some(x) = hover_x.filter(|_| ready) {
        let pointer = response.hovered();
        show_card(
            ui,
            app,
            (bins, meta),
            (x, inner, lay.track.bottom(), pointer),
            id,
        );
    }
    if ready {
        act(ui, app, (&response, id), bins, (inner, subject));
    }
}

/// The hover card at x: it reads the bins the bar already holds.
fn show_card(
    ui: &mut egui::Ui,
    app: &SweepLoomApp,
    (bins, meta): (&Bins, Option<&cache::Meta>),
    (x, inner, bottom, pointer): (f32, Rect, f32, bool),
    id: egui::Id,
) {
    let facts = Facts {
        now: SystemTime::now(),
        total_memory: super::live(app)
            .snapshot
            .map_or(0, |snapshot| snapshot.memory.total_bytes),
        fast_from: meta.and_then(|meta| meta.fast_from),
        cut_by_cap: meta.and_then(|meta| meta.cut_by_cap),
        cap_label: app.prefs.rewind.cap.label(),
        tray: hover::TrayFacts {
            keep: app.prefs.rewind.records_in_tray(),
            watch_live: app.prefs.watch_live,
            watch_background: app.prefs.watch_background,
        },
    };
    let frac = (x - inner.left()) / inner.width().max(1.0);
    let col = ((x - inner.left()).max(0.0) as usize).min(bins.cols.len().saturating_sub(1));
    let card = hover::card(bins, (bins.ms_at(frac), col), &facts);
    let anchor = if pointer {
        egui::PopupAnchor::Pointer
    } else {
        egui::PopupAnchor::Position(Pos2::new(x, bottom))
    };
    egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), id.with("tip"), anchor)
        .show(|ui| hover::show(ui, &card));
}

/// Debug shots: pretend the pointer rests at this fraction of the track.
fn forced_hover(ctx: &egui::Context) -> Option<f32> {
    ctx.data(|data| data.get_temp::<f32>(egui::Id::new("rewind-force-hover")))
}

/// Debug shots: show the hover card as if the pointer rested at `frac` of the
/// track (`None` stops).
#[cfg(debug_assertions)]
fn force_hover(ctx: &egui::Context, frac: Option<f32>) {
    let id = egui::Id::new("rewind-force-hover");
    ctx.data_mut(|data| match frac {
        Some(frac) => data.insert_temp(id, frac),
        None => data.remove::<f32>(id),
    });
}
