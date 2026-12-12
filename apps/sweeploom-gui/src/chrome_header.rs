//! One header row: mark, title, tab strip (or screen title), help mark and status pill.

use eframe::egui::{self, Color32, RichText};

use super::{paint, status, tabs, window};
use crate::app::SweepLoomApp;
use crate::theme;
use crate::top_tabs::{Header, TabKey};
use crate::widgets;

/// Left edge of the tab strip: sidebar 212 plus the page padding 24.
const STRIP_LEFT: f32 = 236.0;

/// Draw the row. Returns the tab picked, and whether the status pill was clicked.
pub(super) fn row(
    ui: &mut egui::Ui,
    app: &SweepLoomApp,
    header: &Header,
) -> (Option<TabKey>, bool) {
    let dark = ui.visuals().dark_mode;
    let mut picked = None;
    let mut pill_clicked = false;
    crate::mark::show(ui, 24.0);
    ui.add_space(4.0);
    ui.heading(
        RichText::new("SweepLoom")
            .size(17.0)
            .strong()
            .color(paint::title_color(dark)),
    );
    ui.add_space(4.0);
    if !crate::edition::STORE {
        widgets::chip(
            ui,
            "preview",
            Color32::from_rgb(36, 32, 24),
            theme::accent_soft(),
        );
    }
    let left = (ui.next_widget_position().x + 12.0).max(STRIP_LEFT);
    ui.add_space(left - ui.next_widget_position().x);
    let width = ui.ctx().input(|input| input.viewport_rect().width());
    let controls = if window::CUSTOM_FRAME {
        window::BUTTONS_WIDTH
    } else {
        0.0
    };
    let rewound = app.rewind.is_rewound();
    let pill = status::pill_max(ui, rewound);
    let available = width - 16.0 - pill - 12.0 - 20.0 - 8.0 - controls - left;
    if header.tabs.is_empty() {
        tabs::title(ui, header);
    } else {
        picked = tabs::strip(ui, header, available);
    }
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if window::CUSTOM_FRAME {
            ui.scope(window::buttons);
            ui.add_space(12.0);
        }
        pill_clicked = status::header_status(ui, app);
        ui.add_space(8.0);
        tabs::help_mark(ui, &header.help);
    });
    (picked, pill_clicked)
}
