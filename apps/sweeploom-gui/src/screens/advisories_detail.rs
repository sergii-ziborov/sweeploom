//! Bounded advisory details; rendering never performs a query.

use eframe::egui::{self, Frame, RichText, Vec2};
use sweeploom_osv::{Hit, Kind};

use crate::{theme, widgets};

pub(super) fn fix_label(hit: &Hit) -> String {
    if !hit.fixed.is_empty() {
        format!("Fixed in {}", hit.fixed.join(", "))
    } else if hit.detailed {
        "No fix listed".to_owned()
    } else {
        "Details unavailable".to_owned()
    }
}

pub(super) fn detail_size(window: Vec2) -> Vec2 {
    let available = window - egui::vec2(16.0, 16.0);
    egui::vec2(
        available.x.clamp(32.0, 760.0),
        available.y.clamp(32.0, 620.0),
    )
}

#[cfg(test)]
pub(super) fn detail_text(hit: &Hit) -> String {
    let kind = match hit.kind {
        Kind::Vulnerability => "Vulnerability",
        Kind::Unmaintained => "Unmaintained notice",
    };
    let score = hit
        .cvss
        .as_deref()
        .and_then(sweeploom_osv::base_score)
        .map_or_else(|| "unavailable".to_owned(), |score| format!("{score:.1}"));
    let mut text = format!(
        "{}\n{}\nKind: {kind}\nSeverity: {}\nCVSS: {} (score {score})\nPackage: {} · {} @ {}\nSource: {}\n{}\n",
        hit.id,
        hit.summary,
        if hit.severity.is_empty() {
            "Unknown"
        } else {
            &hit.severity
        },
        hit.cvss.as_deref().unwrap_or("unavailable"),
        hit.ecosystem,
        hit.package,
        hit.version,
        hit.source,
        fix_label(hit),
    );
    text.push_str(&format!("\n{}\n", hit.description));
    text.push_str(&format!("Aliases: {}\n", hit.aliases.join(", ")));
    text.push_str(&format!(
        "Published: {}\nModified: {}\n",
        hit.published, hit.modified
    ));
    text.push_str(&format!("OSV: https://osv.dev/vulnerability/{}\n", hit.id));
    for folder in &hit.used_in {
        text.push_str(&format!("Folder: {}\n", folder.display()));
    }
    for reference in &hit.references {
        text.push_str(&format!("Reference: {reference}\n"));
    }
    text
}

pub(super) fn show(ctx: &egui::Context, selected: &mut Option<Hit>) {
    let Some(hit) = selected.clone() else {
        return;
    };
    let size = detail_size(ctx.content_rect().size());
    let mut close = ctx.input(|input| input.key_pressed(egui::Key::Escape));
    egui::Modal::new(egui::Id::new("osv-advisory-detail"))
        .frame(Frame::NONE)
        .backdrop_color(crate::inspect::backdrop(ctx, 1.0))
        .show(ctx, |ui| {
            crate::inspect::surface(ui).show(ui, |ui| {
                ui.set_width(size.x);
                ui.set_height(size.y);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.heading(&hit.id);
                        widgets::caption(ui, format!("{} · {}", hit.ecosystem, hit.package));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            close = true;
                        }
                    });
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt("osv-advisory-detail-scroll")
                    .max_height((size.y - 92.0).max(24.0))
                    .auto_shrink([false, false])
                    .show(ui, |ui| body(ui, &hit));
            });
        });
    if close {
        *selected = None;
    }
}

fn body(ui: &mut egui::Ui, hit: &Hit) {
    if !hit.summary.is_empty() {
        ui.label(RichText::new(&hit.summary).strong());
    }
    let kind = match hit.kind {
        Kind::Vulnerability => "Vulnerability",
        Kind::Unmaintained => "Unmaintained notice",
    };
    let severity = if hit.severity.is_empty() {
        "Unknown"
    } else {
        &hit.severity
    };
    ui.label(format!("{kind} · {severity} · {}", fix_label(hit)));
    ui.label(format!(
        "{} @ {} · {}",
        hit.package, hit.version, hit.source
    ));
    if let Some(vector) = &hit.cvss {
        let score = sweeploom_osv::base_score(vector).map_or_else(
            || "score unavailable".to_owned(),
            |value| format!("score {value:.1}"),
        );
        ui.add(egui::Label::new(format!("{vector} · {score}")).wrap());
    }
    if !hit.detailed {
        ui.colored_label(
            theme::tone(ui, theme::Tone::Caution),
            "Advisory details could not be retrieved.",
        );
    } else if !hit.description.is_empty() {
        ui.add_space(theme::SM);
        ui.add(egui::Label::new(&hit.description).wrap());
    }
    metadata(ui, hit);
    if !hit.used_in.is_empty() {
        ui.add_space(theme::SM);
        ui.strong("Used in");
        for folder in &hit.used_in {
            ui.label(folder.display().to_string());
        }
    }
    ui.add_space(theme::SM);
    ui.hyperlink_to(
        "Open in OSV",
        format!("https://osv.dev/vulnerability/{}", hit.id),
    );
    for reference in &hit.references {
        ui.hyperlink_to(reference, reference);
    }
}

fn metadata(ui: &mut egui::Ui, hit: &Hit) {
    if !hit.aliases.is_empty() {
        ui.add_space(theme::SM);
        ui.label(format!("Aliases: {}", hit.aliases.join(", ")));
    }
    if !hit.published.is_empty() {
        ui.label(format!("Published: {}", hit.published));
    }
    if !hit.modified.is_empty() {
        ui.label(format!("Modified: {}", hit.modified));
    }
}

#[cfg(test)]
#[path = "advisories_detail_tests.rs"]
mod tests;
