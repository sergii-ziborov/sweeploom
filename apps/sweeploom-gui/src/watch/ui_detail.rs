//! The alert detail: what was seen, why it matters and what to do about it.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use eframe::egui::{self, RichText, Vec2, vec2};
use sweeploom_core::ProcessKey;

use super::types::{Alert, AlertState, Family};
use super::ui_origin;
use super::ui_parts::{age, heading, id_chip, panel, sev_label, state_label};
use super::ui_report::{blind_line, card_of, card_rows, report};
use super::ui_state::Act;
use super::w2_ui;
use crate::theme::{self, Tone};
use crate::widgets;

/// What the detail needs from the app.
pub(super) struct Env<'a> {
    /// Home folder, for `~/` paths.
    pub home: &'a Path,
    /// Wall clock.
    pub now: SystemTime,
    /// A process of this alert that is still running.
    pub live: Option<ProcessKey>,
    /// Narrow pages show a "back to the list" link.
    pub back: bool,
    /// The running agent session the alert's origin belongs to.
    pub session: Option<sweeploom_core::SessionId>,
    /// Ends a copied report made at a past moment.
    pub suffix: Option<String>,
}

/// The file "Reveal file" opens: the alert's target, else its program.
pub(super) fn reveal_target(alert: &Alert) -> Option<PathBuf> {
    alert.path.clone().or_else(|| {
        alert
            .actor
            .exe
            .clone()
            .or_else(|| card_of(alert).and_then(|card| card.exe.clone()))
    })
}

fn pills(ui: &mut egui::Ui, alert: &Alert) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        widgets::pill(ui, sev_label(alert.severity), alert.severity.tone());
        widgets::pill(ui, alert.rule.family.label(), Tone::Muted);
        id_chip(ui, alert.rule.id);
        let tone = if alert.state == AlertState::New {
            Tone::Info
        } else {
            Tone::Muted
        };
        widgets::pill(ui, state_label(alert), tone);
        if alert.refired {
            widgets::pill(ui, "Fired again after you dismissed it", Tone::Caution);
        }
    });
}

fn facts(ui: &mut egui::Ui, alert: &Alert, env: &Env, act: &mut Option<Act>) {
    let Some(card) = card_of(alert) else {
        widgets::caption(ui, "The process was not captured.");
        return;
    };
    // Command lines get their own blocks below.
    let rows = card_rows(card, env.home, env.now)
        .into_iter()
        .filter(|(label, _)| !matches!(*label, "Command" | "Its command"));
    egui::Frame::new()
        .fill(theme::inset(ui))
        .corner_radius(theme::RADIUS)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.0;
            for (label, value) in rows {
                ui.horizontal_top(|ui| {
                    let width = 78.0;
                    ui.allocate_ui(vec2(width, 16.0), |ui| {
                        ui.set_min_width(width);
                        ui.label(RichText::new(label).size(12.0).color(theme::muted(ui)));
                    });
                    ui.add(egui::Label::new(RichText::new(value).size(12.5)).wrap());
                });
            }
        });
    ui_origin::commands(ui, card, act);
}

fn evidence(ui: &mut egui::Ui, alert: &Alert, env: &Env) {
    for line in alert.evidence.iter().take(20) {
        ui.horizontal_top(|ui| {
            ui.allocate_ui(vec2(44.0, 16.0), |ui| {
                ui.set_min_width(44.0);
                let when = age(env.now, line.at);
                let text = if when == "now" {
                    when
                } else {
                    format!("{when} ago")
                };
                ui.label(RichText::new(text).size(12.0).color(theme::muted(ui)));
            });
            ui.add(egui::Label::new(RichText::new(&line.text).size(12.5)).wrap());
        });
    }
}

fn body(ui: &mut egui::Ui, alert: &Alert, env: &Env, act: &mut Option<Act>) {
    if env.back && widgets::pointer(ui.link("\u{2039} All alerts")).clicked() {
        *act = Some(Act::Back);
    }
    ui.add(egui::Label::new(RichText::new(&alert.title).size(16.0).strong()).wrap());
    ui.add_space(6.0);
    pills(ui, alert);
    ui_origin::origin(ui, alert, env, act);
    ui_origin::poll_note(ui, alert);
    if !(alert.card.is_none() && w2_ui::has_card(alert)) {
        heading(ui, "Process at the time");
        facts(ui, alert, env, act);
    }
    heading(ui, "Why this matters");
    ui.add(egui::Label::new(RichText::new(alert.rule.why).size(13.0)).wrap());
    heading(ui, "Evidence, newest first");
    evidence(ui, alert, env);
    w2_ui::extra_card(ui, alert, env);
    heading(ui, "What SweepLoom could not see");
    ui.add(egui::Label::new(RichText::new(blind_line(alert)).size(12.5)).wrap());
    heading(ui, "Often harmless when");
    ui.add(egui::Label::new(RichText::new(alert.rule.false_pos).size(12.5)).wrap());
    ui.add_space(theme::SM);
}

fn mute_menu(ui: &mut egui::Ui, alert: &Alert, act: &mut Option<Act>) {
    let name = alert.actor.name.clone();
    // Startup entries, hosts and proxy changes have no app: only this change can be muted.
    let unknown = name == "unknown";
    let targeted = super::book::TARGETED.contains(&alert.rule.id);
    ui.menu_button("Mute\u{2026}", |ui| {
        let this = if unknown {
            format!("Mute this change ({})", alert.target)
        } else if targeted {
            format!("This pattern ({}) for {name}", alert.target)
        } else {
            format!("This rule for {name}")
        };
        if ui.button(this).clicked() {
            *act = Some(Act::Mute(alert.id, false));
            ui.close();
        }
        if !unknown && ui.button(format!("{name} for all rules")).clicked() {
            *act = Some(Act::Mute(alert.id, true));
            ui.close();
        }
    });
}

/// How many rows the action buttons wrap onto in width, by a width estimate.
fn button_rows(alert: &Alert, width: f32) -> f32 {
    let mut labels = vec![
        "Inspect app",
        "Reveal file",
        "Copy report",
        "Dismiss",
        "Mute...",
    ];
    if alert.rule.family == Family::Network {
        labels.push("Show connections");
    }
    let total: f32 = labels.iter().map(|l| l.len() as f32 * 7.6 + 28.0).sum();
    (total / width.max(120.0)).ceil().max(1.0)
}

fn actions(ui: &mut egui::Ui, alert: &Alert, env: &Env, act: &mut Option<Act>) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        let inspect = widgets::button(ui, "Inspect app", env.live.is_some())
            .on_disabled_hover_text("The process has ended; its details stay on this page.");
        if let (true, Some(key)) = (inspect.clicked(), env.live) {
            *act = Some(Act::Inspect(key));
        }
        if alert.rule.family == Family::Network
            && widgets::button(ui, "Show connections", true).clicked()
        {
            *act = Some(Act::Connections(
                alert.actor.name.clone(),
                alert.rule.id == "net.listen_any",
            ));
        }
        let target = reveal_target(alert);
        if widgets::button(ui, "Reveal file", target.is_some()).clicked()
            && let Some(path) = target
        {
            *act = Some(Act::Reveal(path));
        }
        if widgets::button(ui, "Copy report", true).clicked() {
            let mut text = report(alert, env.home, env.now);
            if let Some(suffix) = &env.suffix {
                text.push_str(&format!("\n{suffix}"));
            }
            *act = Some(Act::Copy(text));
        }
        if alert.state.is_dismissed() {
            if widgets::button(ui, "Restore", true).clicked() {
                *act = Some(Act::Restore(alert.id));
            }
        } else if widgets::button(ui, "Dismiss", true).clicked() {
            *act = Some(Act::Dismiss(alert.id));
        }
        mute_menu(ui, alert, act);
    });
}

/// Room between the end of the scrolling body and the line above the buttons.
const FOOT_GAP: f32 = 8.0;

/// Draw the detail card of `alert` into `size`: the body scrolls, the buttons
/// stay at the bottom. The buttons take what they need and the body gets the
/// rest, so the two never overlap. The footer's height is measured and kept for
/// the next frame (the first frame uses an estimate).
pub(super) fn show(ui: &mut egui::Ui, alert: &Alert, env: &Env, size: Vec2) -> Option<Act> {
    let mut act = None;
    panel(ui, size, |ui, inner| {
        let key = ui.id().with(("watch-footer", inner.x as i32));
        let guess = button_rows(alert, inner.x) * 34.0 + FOOT_GAP + 12.0;
        let footer = ui.data(|data| data.get_temp::<f32>(key)).unwrap_or(guess);
        let scroll = (inner.y - footer).max(60.0);
        let body_view = egui::ScrollArea::vertical()
            .id_salt("watch-detail")
            .max_height(scroll)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                body(ui, alert, env, &mut act);
            });
        ui.add_space(FOOT_GAP);
        ui.separator();
        #[cfg(test)]
        let buttons_top = ui.cursor().top();
        actions(ui, alert, env, &mut act);
        let used = ui.min_rect().bottom() - body_view.inner_rect.bottom();
        #[cfg(test)]
        ui.data_mut(|data| {
            let rects = (
                body_view.inner_rect.bottom(),
                buttons_top,
                ui.min_rect().bottom(),
            );
            data.insert_temp(
                egui::Id::new("watch-detail-rects"),
                (rects, ui.max_rect().bottom()),
            );
        });
        if (used - footer).abs() > 0.5 {
            ui.data_mut(|data| data.insert_temp(key, used));
            ui.ctx().request_repaint();
        }
    });
    act
}
/// The card of an alert that fired after the moment the timeline shows: when it
/// fired, and a way there. True when the way was taken.
pub(super) fn late(ui: &mut egui::Ui, alert: &Alert, env: &Env, size: Vec2) -> (Option<Act>, bool) {
    let (mut act, mut jump) = (None, false);
    panel(ui, size, |ui, _| {
        if env.back && widgets::pointer(ui.link("\u{2039} All alerts")).clicked() {
            act = Some(Act::Back);
        }
        ui.add(egui::Label::new(RichText::new(&alert.title).size(16.0).strong()).wrap());
        ui.add_space(theme::SM);
        let when = crate::rewind::hms(alert.first_seen);
        let tone = theme::tone(ui, Tone::Caution);
        let text = format!("Fired at {when}, after the moment shown.");
        ui.add(egui::Label::new(RichText::new(text).size(13.0).color(tone)).wrap());
        ui.add_space(theme::SM);
        jump = widgets::link_chip(ui, "Jump \u{203a}").clicked();
    });
    (act, jump)
}

/// A quiet card for the empty right pane.
pub(super) fn hint(ui: &mut egui::Ui, size: Vec2) {
    panel(ui, size, |ui, inner| {
        ui.add_space((inner.y * 0.4 - 24.0).max(theme::XL));
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("Pick an alert").size(15.0).strong());
            ui.add_space(theme::XS);
            widgets::caption(
                ui,
                "You will see what was observed, why it matters, what Watch could not see, \
                 and what you can do.",
            );
        });
    });
}
