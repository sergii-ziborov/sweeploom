//! The Alerts toolbar. Wide pages get segmented controls; narrow pages get
//! two drop-downs and an overflow menu, so it always fits (spec W.8).

use eframe::egui::{self, Align, Layout, RichText, vec2};

use super::types::{Family, Severity};
use super::ui_parts::{dot, sev_label};
use super::ui_state::{SevFilter, UiState};
use crate::theme;
use crate::widgets;

/// Page width from which the segmented controls are used.
pub(super) const WIDE: f32 = 940.0;
/// Page width that holds the whole wide toolbar on one row.
const ONE_ROW: f32 = 1060.0;
/// Height of one toolbar row.
const ROW: f32 = 36.0;

/// What the toolbar shows and what it reports back.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Counts {
    /// Open alerts by severity.
    pub high: usize,
    /// See `high`.
    pub medium: usize,
    /// See `high`.
    pub low: usize,
    /// Open Info alerts: a trusted agent session's own activity.
    pub info: usize,
    /// New alerts of any severity.
    pub new: usize,
    /// Dismissed alerts.
    pub dismissed: usize,
}

impl Counts {
    fn of(&self, severity: Severity) -> usize {
        match severity {
            Severity::High => self.high,
            Severity::Medium => self.medium,
            Severity::Low => self.low,
            Severity::Info => self.info,
        }
    }
}

fn row(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let size = vec2(ui.available_width(), ROW);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = theme::SM;
        add(ui);
    });
}

fn count_chips(ui: &mut egui::Ui, counts: &Counts) {
    for severity in [Severity::High, Severity::Medium, Severity::Low] {
        let n = counts.of(severity);
        let color = theme::tone(ui, severity.tone());
        let color = if n == 0 { theme::muted(ui) } else { color };
        let (rect, response) = ui.allocate_exact_size(vec2(30.0, 20.0), egui::Sense::hover());
        dot(
            ui.painter(),
            egui::pos2(rect.left() + 5.0, rect.center().y),
            color,
            false,
        );
        ui.painter().text(
            egui::pos2(rect.left() + 14.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            n.to_string(),
            egui::FontId::proportional(13.0),
            color,
        );
        response.on_hover_text(format!("{n} {} alerts", sev_label(severity).to_lowercase()));
    }
}

fn sev_options(counts: &Counts) -> Vec<(SevFilter, String)> {
    let mut options = vec![(SevFilter::All, "All".to_owned())];
    for severity in [Severity::High, Severity::Medium, Severity::Low] {
        let label = match counts.of(severity) {
            0 => sev_label(severity).to_owned(),
            n => format!("{} {n}", sev_label(severity)),
        };
        options.push((SevFilter::Only(severity), label));
    }
    options
}

fn family_options() -> [(Option<Family>, &'static str); 4] {
    [
        (None, "All"),
        (Some(Family::Network), "Network"),
        (Some(Family::Apps), "Apps"),
        (Some(Family::Files), "Files"),
    ]
}

fn borrowed(options: &[(SevFilter, String)]) -> Vec<(SevFilter, &str)> {
    options
        .iter()
        .map(|(value, label)| (*value, label.as_str()))
        .collect()
}

fn dismissed_box(ui: &mut egui::Ui, state: &mut UiState, counts: &Counts) {
    let label = if counts.dismissed == 0 {
        "Dismissed".to_owned()
    } else {
        format!("Dismissed {}", counts.dismissed)
    };
    widgets::check_label(ui, &mut state.dismissed, &label);
}

fn wide(ui: &mut egui::Ui, state: &mut UiState, counts: &Counts) -> bool {
    let mut mark = false;
    let options = sev_options(counts);
    let first = |ui: &mut egui::Ui, state: &mut UiState| {
        count_chips(ui, counts);
        ui.add_space(theme::SM);
        widgets::segmented(ui, &mut state.sev, &borrowed(&options));
        widgets::segmented(ui, &mut state.family, &family_options());
    };
    let second = |ui: &mut egui::Ui, state: &mut UiState, mark: &mut bool| {
        dismissed_box(ui, state, counts);
        if widgets::button(ui, "Mark all seen", counts.new > 0).clicked() {
            *mark = true;
        }
        widgets::search_field(ui, &mut state.search, "Search alerts", 200.0);
    };
    if ui.available_width() >= ONE_ROW {
        row(ui, |ui| {
            first(ui, state);
            ui.add_space(theme::MD);
            second(ui, state, &mut mark);
        });
    } else {
        row(ui, |ui| first(ui, state));
        row(ui, |ui| second(ui, state, &mut mark));
    }
    mark
}

fn narrow(ui: &mut egui::Ui, state: &mut UiState, counts: &Counts) -> bool {
    let mut mark = false;
    let options = sev_options(counts);
    row(ui, |ui| {
        let shown = options
            .iter()
            .find(|(value, _)| *value == state.sev)
            .map_or("All", |(_, label)| label.as_str());
        // Two dropdowns that both read "All" cannot be told apart.
        let shown = if state.sev == SevFilter::All {
            "All severities"
        } else {
            shown
        };
        egui::ComboBox::from_id_salt("watch-sev")
            .width(118.0)
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for (value, label) in &options {
                    ui.selectable_value(&mut state.sev, *value, label);
                }
            });
        let shown = family_options()
            .iter()
            .find(|(value, _)| *value == state.family)
            .map_or("All", |(_, label)| *label);
        let shown = if state.family.is_none() {
            "All kinds"
        } else {
            shown
        };
        egui::ComboBox::from_id_salt("watch-family")
            .width(100.0)
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for (value, label) in family_options() {
                    ui.selectable_value(&mut state.family, value, label);
                }
            });
        dismissed_box(ui, state, counts);
        widgets::search_field(ui, &mut state.search, "Search", 130.0);
        ui.menu_button(RichText::new("\u{2026}").size(15.0), |ui| {
            if ui
                .add_enabled(counts.new > 0, egui::Button::new("Mark all seen"))
                .clicked()
            {
                mark = true;
                ui.close();
            }
        })
        .response
        .on_hover_text("More");
    });
    mark
}

/// Draw the toolbar for the page width. True when "Mark all seen" was used.
pub(super) fn draw(ui: &mut egui::Ui, state: &mut UiState, counts: &Counts) -> bool {
    ui.spacing_mut().item_spacing.y = 0.0;
    if ui.available_width() >= WIDE {
        wide(ui, state, counts)
    } else {
        narrow(ui, state, counts)
    }
}
