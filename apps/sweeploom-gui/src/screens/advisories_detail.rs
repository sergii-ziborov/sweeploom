//! Bounded advisory details; rendering never performs a query.

use eframe::egui::{self, Frame, RichText, Vec2};
use sweeploom_osv::{Hit, Kind};

use crate::{theme, widgets};

#[path = "advisories_markdown.rs"]
mod markdown;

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

pub(super) fn detail_content_size(size: Vec2) -> Vec2 {
    (size - egui::vec2(2.0 * theme::LG, 2.0 * theme::LG)).max(egui::vec2(32.0, 32.0))
}

fn clean_description(hit: &Hit) -> String {
    let summary = hit.summary.trim();
    let mut blocks: Vec<&str> = Vec::new();
    for block in hit.description.split("\n\n").map(str::trim) {
        if block.is_empty()
            || blocks.last().is_some_and(|previous| *previous == block)
            || blocks.is_empty() && is_repeated_summary(block, summary)
        {
            continue;
        }
        blocks.push(block);
    }
    blocks.join("\n\n")
}

fn is_repeated_summary(block: &str, summary: &str) -> bool {
    if summary.is_empty() {
        return false;
    }
    if block == summary {
        return true;
    }
    let mut lines = block.lines();
    let heading = lines.next().unwrap_or_default().trim();
    let heading = heading.trim_start_matches('#').trim();
    heading.eq_ignore_ascii_case("summary")
        && lines.collect::<Vec<_>>().join("\n").trim() == summary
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
    text.push_str(&format!("\n{}\n", clean_description(hit)));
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
    let size = detail_content_size(detail_size(ctx.content_rect().size()));
    let mut close = ctx.input(|input| input.key_pressed(egui::Key::Escape));
    egui::Modal::new(egui::Id::new("osv-advisory-detail"))
        .frame(Frame::NONE)
        .backdrop_color(crate::inspect::backdrop(ctx, 1.0))
        .show(ctx, |ui| {
            crate::inspect::surface(ui)
                .inner_margin(egui::Margin::same(theme::LG as i8))
                .show(ui, |ui| {
                    ui.set_width(size.x);
                    ui.set_height(size.y);
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.heading(&hit.id);
                            widgets::caption(
                                ui,
                                format!("{} · {} @ {}", hit.ecosystem, hit.package, hit.version),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Close").clicked() {
                                close = true;
                            }
                            ui.hyperlink_to(
                                "Open in OSV",
                                format!("https://osv.dev/vulnerability/{}", hit.id),
                            );
                        });
                    });
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .id_salt("osv-advisory-detail-scroll")
                        .min_scrolled_height((size.y - 92.0).max(24.0))
                        .max_height((size.y - 92.0).max(24.0))
                        .scroll_bar_visibility(
                            egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                        )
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
        ui.add(egui::Label::new(RichText::new(&hit.summary).strong().size(17.0)).wrap());
        ui.add_space(theme::MD);
    }
    let severity = super::explorer::severity(hit);
    let severity_tone = match severity {
        sweeploom_osv::Severity::Critical | sweeploom_osv::Severity::High => theme::Tone::Warn,
        sweeploom_osv::Severity::Medium => theme::Tone::Caution,
        sweeploom_osv::Severity::Low => theme::Tone::Info,
        sweeploom_osv::Severity::Unknown => theme::Tone::Muted,
    };
    ui.horizontal_wrapped(|ui| {
        widgets::pill(ui, super::explorer::severity_label(severity), severity_tone);
        let (kind, kind_tone) = match hit.kind {
            Kind::Vulnerability => ("Vulnerability", theme::Tone::Warn),
            Kind::Unmaintained => ("Unmaintained notice", theme::Tone::Caution),
        };
        widgets::pill(ui, kind, kind_tone);
        widgets::pill(
            ui,
            &fix_label(hit),
            if hit.fixed.is_empty() {
                theme::Tone::Muted
            } else {
                theme::Tone::Ok
            },
        );
        if let Some(vector) = &hit.cvss {
            let score = sweeploom_osv::base_score(vector).map_or_else(
                || "CVSS unavailable".to_owned(),
                |value| format!("CVSS {value:.1}"),
            );
            widgets::pill(ui, &score, severity_tone).on_hover_text(vector);
        }
    });
    ui.add_space(theme::MD);
    widgets::card(ui, |ui| {
        egui::Grid::new("osv-advisory-package-fields")
            .num_columns(2)
            .spacing([theme::LG, theme::SM])
            .show(ui, |ui| {
                ui.strong("Package");
                ui.label(&hit.package);
                ui.end_row();
                ui.strong("Version");
                ui.label(&hit.version);
                ui.end_row();
                ui.strong("Ecosystem");
                ui.label(&hit.ecosystem);
                ui.end_row();
                ui.strong("Source");
                ui.label(&hit.source);
                ui.end_row();
            });
    });
    if !hit.detailed {
        ui.add_space(theme::MD);
        ui.colored_label(
            theme::tone(ui, theme::Tone::Caution),
            "Advisory details could not be retrieved.",
        );
    } else {
        let description = clean_description(hit);
        if !description.is_empty() {
            ui.add_space(theme::MD);
            ui.separator();
            ui.add_space(theme::SM);
            markdown::show(ui, &description);
        }
    }
    metadata(ui, hit);
    if !hit.used_in.is_empty() {
        ui.add_space(theme::MD);
        ui.strong("Used in projects");
        ui.add_space(theme::XS);
        for folder in &hit.used_in {
            widgets::caption(ui, folder.display().to_string());
        }
    }
    if !hit.references.is_empty() {
        ui.add_space(theme::MD);
        ui.strong("References");
        ui.add_space(theme::XS);
        for reference in &hit.references {
            ui.hyperlink_to(reference, reference);
        }
    }
}

fn metadata(ui: &mut egui::Ui, hit: &Hit) {
    if hit.aliases.is_empty() && hit.published.is_empty() && hit.modified.is_empty() {
        return;
    }
    ui.add_space(theme::MD);
    ui.separator();
    ui.add_space(theme::SM);
    if !hit.aliases.is_empty() {
        widgets::caption(ui, format!("Aliases: {}", hit.aliases.join(", ")));
    }
    if !hit.published.is_empty() {
        widgets::caption(ui, format!("Published: {}", hit.published));
    }
    if !hit.modified.is_empty() {
        widgets::caption(ui, format!("Modified: {}", hit.modified));
    }
}

#[cfg(test)]
#[path = "advisories_detail_tests.rs"]
mod tests;
