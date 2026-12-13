//! Paints the track: spark area, network line, churn strip, markers, spans,
//! the scrubber and the future overlay.

use eframe::egui::{self, Pos2, Rect, Stroke};

use super::binning::{Bins, Pin, churn_alpha};
use super::paint;
use crate::theme;

/// Height of the marker lane at the top of the track.
pub(super) const LANE: f32 = 5.0;
/// Height of the churn strip at the bottom.
const STRIP: f32 = 3.0;

/// What the track shows besides the bins.
pub(super) struct Look<'a> {
    pub bins: &'a Bins,
    /// The scrubber; `None` while live.
    pub pin: Option<Pin>,
    /// Where the memory cap cut the history, as a fraction of the window.
    pub cut_frac: Option<f32>,
    /// Where 1-s detail begins, as a fraction of the window.
    pub fast_frac: Option<f32>,
    /// The selected subject's lifetime, as fractions of the window.
    pub subject: Option<(f32, f32)>,
    /// The pointer's x inside the track.
    pub hover_x: Option<f32>,
    /// Text inside the track's left end.
    pub caption: String,
    /// The pill and bar say Live: draw the head dot.
    pub live: bool,
}

fn x_at(rect: Rect, frac: f32) -> f32 {
    rect.left() + frac.clamp(0.0, 1.0) * rect.width()
}

/// Paint the whole track into `rect`.
pub(super) fn paint(ui: &egui::Ui, rect: Rect, look: &Look) {
    let painter = ui.painter();
    painter.rect(
        rect,
        4.0,
        theme::inset(ui),
        theme::card_stroke(ui),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink2(egui::vec2(1.0, 1.0));
    let clipped = painter.with_clip_rect(inner);
    spans(ui, &clipped, inner, look);
    series(ui, &clipped, inner, look);
    churn(ui, &clipped, inner, look.bins);
    markers(ui, &clipped, inner, look.bins);
    if let Some(frac) = look.fast_frac.filter(|frac| (0.0..1.0).contains(frac)) {
        let stroke = Stroke::new(1.0_f32, theme::muted(ui).gamma_multiply(0.5));
        paint::dashed_vertical(
            &clipped,
            x_at(inner, frac),
            (inner.top(), inner.bottom()),
            stroke,
        );
    }
    if let Some((from, to)) = look.subject {
        let line = Rect::from_min_max(
            Pos2::new(x_at(inner, from), inner.bottom() - 2.0),
            Pos2::new(x_at(inner, to).max(x_at(inner, from) + 1.0), inner.bottom()),
        );
        clipped.rect_filled(line, 0.0, theme::accent().gamma_multiply(180.0 / 255.0));
    }
    track_labels(ui, &clipped, inner, look);
    scrubber(ui, &clipped, inner, look);
    if let Some(x) = look.hover_x {
        let x = x.clamp(inner.left(), inner.right());
        painter.line_segment(
            [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
            Stroke::new(1.0_f32, theme::border_strong(ui)),
        );
    }
    if look.live {
        painter.circle_filled(
            Pos2::new(rect.right() - 4.0, rect.center().y),
            2.5,
            theme::tone(ui, theme::Tone::Ok),
        );
    }
}

fn track_labels(ui: &egui::Ui, painter: &egui::Painter, rect: Rect, look: &Look) {
    let label = egui::FontId::proportional(11.5);
    let ink = ui.visuals().strong_text_color();
    let y = rect.top() + 5.0;
    painter.text(
        Pos2::new(rect.left() + 8.0, y),
        egui::Align2::LEFT_TOP,
        &look.caption,
        label.clone(),
        ink,
    );
    if look.bins.points.len() >= 2 && rect.width() >= 230.0 {
        let time = |ms| std::time::UNIX_EPOCH + std::time::Duration::from_millis(ms);
        let clock = super::super::clock::hms;
        let times = format!(
            "{}–{}",
            clock(time(look.bins.t0)),
            clock(time(look.bins.t1))
        );
        painter.text(
            Pos2::new(rect.right() - 12.0, y),
            egui::Align2::RIGHT_TOP,
            times,
            label,
            ink,
        );
    }
}

fn spans(ui: &egui::Ui, painter: &egui::Painter, rect: Rect, look: &Look) {
    let bins = look.bins;
    for (from, to) in &bins.hidden {
        let band = Rect::from_min_max(
            Pos2::new(x_at(rect, bins.frac(*from)), rect.top()),
            Pos2::new(x_at(rect, bins.frac(*to)), rect.bottom()),
        );
        painter.rect_filled(band, 0.0, paint::tray_band(ui));
        painter.rect_filled(
            Rect::from_min_size(band.left_top(), egui::vec2(band.width(), 2.0)),
            0.0,
            theme::muted(ui).gamma_multiply(0.5),
        );
    }
    let cut = look.cut_frac.map(|frac| (0.0, frac));
    let gaps = bins
        .gaps
        .iter()
        .map(|(from, to)| (bins.frac(*from), bins.frac(*to)));
    for (from, to) in gaps.chain(cut) {
        let hatch = Rect::from_min_max(
            Pos2::new(x_at(rect, from), rect.top()),
            Pos2::new(x_at(rect, to), rect.bottom()),
        );
        if hatch.width() >= 1.0 {
            paint::hatch(ui, painter, hatch);
        }
    }
}

/// The CPU area with its line, and the network line.
fn series(ui: &egui::Ui, painter: &egui::Painter, rect: Rect, look: &Look) {
    let bins = look.bins;
    let top = rect.top() + 15.0;
    let bottom = rect.bottom() - STRIP;
    let height = (bottom - top).max(1.0);
    let (area, line, net) = (
        paint::cpu_fill(ui),
        paint::cpu_line(ui),
        paint::net_line(ui),
    );
    let mut cpu_run: Vec<Pos2> = Vec::new();
    let mut net_run: Vec<Pos2> = Vec::new();
    let flush = |run: &mut Vec<Pos2>, color| {
        if run.len() > 1 {
            painter.add(egui::Shape::line(
                std::mem::take(run),
                Stroke::new(1.0_f32, color),
            ));
        }
        run.clear();
    };
    for (index, bin) in bins.cols.iter().enumerate() {
        if !bin.data {
            flush(&mut cpu_run, line);
            flush(&mut net_run, net);
            continue;
        }
        let x = rect.left() + index as f32 + 0.5;
        let cpu_y = bottom - height * f32::from(bin.cpu) / 100.0;
        painter.line_segment(
            [Pos2::new(x, bottom), Pos2::new(x, cpu_y)],
            Stroke::new(1.0_f32, area),
        );
        cpu_run.push(Pos2::new(x, cpu_y));
        if bins.net_max > 0.0 {
            net_run.push(Pos2::new(x, bottom - height * bin.net / bins.net_max));
        }
    }
    flush(&mut cpu_run, line);
    flush(&mut net_run, net);
}

fn churn(ui: &egui::Ui, painter: &egui::Painter, rect: Rect, bins: &Bins) {
    let ink = theme::muted(ui);
    for (index, bin) in bins
        .cols
        .iter()
        .enumerate()
        .filter(|(_, bin)| bin.churn > 0)
    {
        let x = rect.left() + index as f32;
        let strip =
            Rect::from_min_size(Pos2::new(x, rect.bottom() - STRIP), egui::vec2(1.0, STRIP));
        painter.rect_filled(strip, 0.0, ink.gamma_multiply(churn_alpha(bin.churn)));
    }
}

fn markers(ui: &egui::Ui, painter: &egui::Painter, rect: Rect, bins: &Bins) {
    for (index, bin) in bins.cols.iter().enumerate() {
        if let Some(marker) = bin.top {
            let at = Pos2::new(
                rect.left() + index as f32 + 0.5,
                rect.top() + LANE / 2.0 + 1.0,
            );
            paint::marker(painter, at, marker, paint::marker_color(ui, marker));
        }
    }
}

/// The selection line and handle. While rewound the
/// part to the right goes dim.
fn scrubber(ui: &egui::Ui, painter: &egui::Painter, rect: Rect, look: &Look) {
    let Some(pin) = look.pin else {
        return;
    };
    let x = x_at(rect, pin.frac);
    let right = Rect::from_min_max(Pos2::new(x, rect.top()), rect.right_bottom());
    painter.rect_filled(right, 0.0, paint::future(ui));
    let accent = theme::accent();
    painter.rect_filled(
        Rect::from_min_max(
            Pos2::new(x - 1.0, rect.top()),
            Pos2::new(x + 1.0, rect.bottom()),
        ),
        0.0,
        accent,
    );
    let handle = Pos2::new(
        x.clamp(rect.left() + 6.0, rect.right() - 6.0),
        rect.center().y,
    );
    if pin.hollow {
        painter.circle(handle, 6.0, theme::inset(ui), Stroke::new(1.5_f32, accent));
    } else {
        painter.circle(handle, 6.0, accent, Stroke::new(1.5_f32, theme::chrome()));
    }
}
