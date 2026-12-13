//! Where the bar's parts sit, and the readout text.

use std::time::{Duration, SystemTime};

use eframe::egui::{self, Pos2, Rect};

use super::buttons::{BUTTON, CHIP_W, CONTROL_H, live_width};
use crate::app::SweepLoomApp;
use crate::rewind::{clock, shown_at, wide_page};
use crate::theme::{self, Tone};

/// Left of the track: three buttons, two gaps and 8 px.
const LEFT_W: f32 = 3.0 * BUTTON + 2.0 * 2.0 + 8.0;
/// Least width of the readout on a wide page and on a narrow one.
const READOUT_WIDE: f32 = 136.0;
const READOUT_NARROW: f32 = 64.0;

/// Where every part of the bar sits.
pub(super) struct Layout {
    pub left: [Rect; 3],
    pub track: Rect,
    pub readout: Option<Rect>,
    pub live: Option<Rect>,
    pub chip: Rect,
}

/// Place the parts inside `rect` (one bar tall). `widths` are those of the
/// "Back to live" button and of the readout, both only used while rewound.
pub(super) fn layout(rect: Rect, rewound: bool, (live_w, readout_w): (f32, f32)) -> Layout {
    let top = rect.top() + (rect.height() - CONTROL_H) / 2.0;
    let place = |left: f32, width: f32| {
        Rect::from_min_size(Pos2::new(left, top), egui::vec2(width, CONTROL_H))
    };
    let left = [0.0, BUTTON + 2.0, 2.0 * (BUTTON + 2.0)].map(|dx| place(rect.left() + dx, BUTTON));
    let chip = place(rect.right() - CHIP_W, CHIP_W);
    let button = place(chip.left() - 6.0 - live_w, live_w);
    let clock = place(button.left() - 6.0 - readout_w, readout_w);
    let from = (rect.left() + LEFT_W).round();
    let to = from + (clock.left() - 8.0 - from).floor().max(1.0);
    let track = Rect::from_min_max(
        Pos2::new(from, rect.top() + 2.0),
        Pos2::new(to, rect.bottom() - 2.0),
    );
    Layout {
        left,
        track,
        readout: rewound.then_some(clock),
        live: rewound.then_some(button),
        chip,
    }
}

/// `14:03:12 · −2:14` on a wide page, `−2:14` on a narrow one.
pub(super) fn readout_text(at: SystemTime, wide: bool) -> String {
    let behind = SystemTime::now()
        .duration_since(at)
        .unwrap_or(Duration::ZERO);
    if wide {
        format!("{} \u{b7} {}", clock::hms(at), clock::minus(behind))
    } else {
        clock::minus(behind)
    }
}

fn readout_galley(ui: &egui::Ui, text: String) -> std::sync::Arc<egui::Galley> {
    let color = theme::tone(ui, Tone::Caution);
    ui.painter()
        .layout_no_wrap(text, egui::FontId::monospace(12.0), color)
}

/// The layout for the bar in `ui`, and the readout text while rewound.
pub(super) fn for_bar(ui: &egui::Ui, app: &SweepLoomApp) -> (Layout, Option<String>) {
    let wide = wide_page(ui.ctx());
    let text = if app.rewind.waiting.is_some() {
        Some("Seeking…".to_owned())
    } else {
        shown_at(app).map(|at| readout_text(at, wide))
    };
    let readout_w = if wide { READOUT_WIDE } else { READOUT_NARROW };
    let lay = layout(
        ui.max_rect(),
        app.rewind.is_rewound(),
        (live_width(ui), readout_w),
    );
    (lay, text)
}

/// Paint the readout right-aligned in `rect`.
pub(super) fn paint_readout(ui: &egui::Ui, rect: Rect, text: String) {
    let galley = readout_galley(ui, text);
    let at = Pos2::new(
        (rect.right() - galley.size().x).max(rect.left()),
        rect.center().y - galley.size().y / 2.0,
    );
    ui.painter()
        .with_clip_rect(rect)
        .galley(at, galley, theme::tone(ui, Tone::Caution));
}
