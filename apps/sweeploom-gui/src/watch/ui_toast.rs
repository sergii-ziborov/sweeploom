//! In-window toasts: a new High alert, and Undo after a dismissal. They float
//! bottom-right and take no layout space (spec W.8).

use std::time::Instant;

use eframe::egui::{self, Align2, Id, Order, RichText, vec2};

use super::types::{AlertId, AlertState, Severity};
use super::ui_act;
use super::ui_parts::dot;
use super::w2_ui;
use super::{WatchView, open_alert};
use crate::app::SweepLoomApp;
use crate::nav::Nav;
use crate::theme::{self, Tone};
use crate::widgets;

/// Longest title kept in a toast, in characters (the label also elides to fit).
const TITLE_MAX: usize = 120;
/// Toast width. A High toast stays until dismissed, so it must not cover much.
const TOAST_W: f32 = 400.0;
/// Width left for the title: the dot, the Open chip, the close button, spacing.
const TITLE_W: f32 = TOAST_W - 14.0 - 56.0 - 18.0 - 40.0;

/// What a toast asked for this frame.
#[derive(Default)]
struct Out {
    open: Option<AlertId>,
    hide: bool,
    undo: bool,
    close_undo: bool,
}

fn shorten(text: &str) -> String {
    if text.chars().count() <= TITLE_MAX {
        return text.to_owned();
    }
    let head: String = text.chars().take(TITLE_MAX - 1).collect();
    format!("{head}\u{2026}")
}

/// Queue new High alerts, drop toasts that no longer apply, say which to show.
fn collect(app: &mut SweepLoomApp) -> Vec<AlertId> {
    let on_alerts = app.nav == Nav::Watch && app.watch.view() == WatchView::Alerts;
    let fresh = app.watch.take_fresh();
    if on_alerts {
        app.watch.ui.toasts.clear();
        return Vec::new();
    }
    for id in fresh {
        let high = app.watch.alert(id).is_some_and(|a| {
            (a.severity == Severity::High && a.state == AlertState::New) || w2_ui::toasts(a)
        });
        if high && !app.watch.ui.toasts.contains(&id) {
            app.watch.ui.toasts.push(id);
        }
    }
    let keep: Vec<AlertId> = app
        .watch
        .ui
        .toasts
        .iter()
        .copied()
        .filter(|id| {
            app.watch
                .alert(*id)
                .is_some_and(|a| a.state == AlertState::New)
        })
        .collect();
    app.watch.ui.toasts.clone_from(&keep);
    keep
}

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(theme::card_fill(ui))
        .stroke(theme::card_stroke(ui))
        .shadow(theme::card_shadow(ui))
        .corner_radius(theme::RADIUS_LG)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(TOAST_W);
            ui.spacing_mut().item_spacing.x = 10.0;
            add(ui);
        });
}

fn close_button(ui: &mut egui::Ui) -> bool {
    let text = RichText::new("\u{d7}").size(16.0).color(theme::muted(ui));
    widgets::pointer(ui.add(egui::Button::new(text).frame(false)))
        .on_hover_text("Dismiss this message")
        .clicked()
}

fn high_toast(ui: &mut egui::Ui, app: &SweepLoomApp, ids: &[AlertId], out: &mut Out) {
    let Some(alert) = ids.first().and_then(|id| app.watch.alert(*id)) else {
        return;
    };
    card(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(14.0, 14.0), egui::Sense::hover());
            dot(
                ui.painter(),
                rect.center(),
                theme::tone(ui, Tone::Warn),
                false,
            );
            let more = match ids.len() {
                1 => String::new(),
                n => format!("  +{} more", n - 1),
            };
            ui.label(
                RichText::new(format!("Watch: High alert{more}"))
                    .size(12.5)
                    .color(theme::muted(ui)),
            );
        });
        ui.horizontal(|ui| {
            let title = RichText::new(shorten(&alert.title)).size(13.5).strong();
            ui.add_sized(
                vec2(TITLE_W + 14.0 + 10.0, 20.0),
                egui::Label::new(title).truncate(),
            )
            .on_hover_text(&alert.title);
            if widgets::link_chip(ui, "Open \u{203a}").clicked() {
                out.open = Some(alert.id);
            }
            out.hide |= close_button(ui);
        });
    });
}

fn undo_toast(ui: &mut egui::Ui, out: &mut Out) {
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Alert dismissed").size(13.5));
            if widgets::link_chip(ui, "Undo").clicked() {
                out.undo = true;
            }
            out.close_undo |= close_button(ui);
        });
    });
}

/// New-High banner and the Undo toast.
pub(crate) fn show(ctx: &egui::Context, app: &mut SweepLoomApp) {
    if crate::edition::STORE {
        return;
    }
    let ids = collect(app);
    let undo = app.watch.ui.undo_live(Instant::now());
    if let Some(until) = app.watch.ui.undo_until.filter(|_| undo) {
        ctx.request_repaint_after(until.saturating_duration_since(Instant::now()));
    } else {
        app.watch.ui.undo_until = None;
    }
    if ids.is_empty() && !undo {
        return;
    }
    let mut out = Out::default();
    egui::Area::new(Id::new("watch-toasts"))
        .order(Order::Foreground)
        .anchor(Align2::RIGHT_BOTTOM, vec2(-24.0, -20.0))
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            if undo {
                undo_toast(ui, &mut out);
            }
            if !ids.is_empty() {
                high_toast(ui, app, &ids, &mut out);
            }
        });
    if out.undo || out.close_undo {
        if out.undo {
            ui_act::undo(app);
        }
        app.watch.ui.undo_until = None;
    }
    if out.hide {
        app.watch.ui.toasts.retain(|id| !ids.contains(id));
    }
    if let Some(id) = out.open {
        open_alert(app, id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::watch::demo;

    fn app_with_fake() -> SweepLoomApp {
        let mut app = crate::app::for_tests();
        app.watch.inject_fake(demo::alerts(&[], &[]));
        app
    }

    fn frame(ctx: &egui::Context, app: &mut SweepLoomApp) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(1360.0, 860.0),
            )),
            ..egui::RawInput::default()
        };
        let _ = ctx.run(input, |ctx| show(ctx, app));
    }

    #[test]
    fn a_new_high_alert_queues_one_toast_and_opening_it_clears_it() {
        let mut app = app_with_fake();
        let ctx = egui::Context::default();
        app.watch.fake_fresh();
        app.nav = Nav::Overview;
        frame(&ctx, &mut app);
        assert_eq!(app.watch.ui.toasts.len(), 3);
        let id = app.watch.ui.toasts[0];
        open_alert(&mut app, id);
        assert_eq!(app.nav, Nav::Watch);
        app.nav = Nav::Overview;
        frame(&ctx, &mut app);
        assert_eq!(app.watch.ui.toasts.len(), 2, "the opened alert is Seen now");
    }

    #[test]
    fn nothing_toasts_while_the_alert_list_is_on_screen() {
        let mut app = app_with_fake();
        let ctx = egui::Context::default();
        app.watch.fake_fresh();
        app.nav = Nav::Watch;
        frame(&ctx, &mut app);
        assert!(app.watch.ui.toasts.is_empty());
    }

    #[test]
    fn the_undo_toast_expires() {
        let mut app = app_with_fake();
        let ctx = egui::Context::default();
        let id = app.watch.alerts()[0].id;
        ui_act::dismiss(&mut app, id);
        assert!(app.watch.ui.undo_until.is_some());
        frame(&ctx, &mut app);
        assert!(app.watch.ui.undo_until.is_some());
        app.watch.ui.undo_until = Some(Instant::now() - std::time::Duration::from_secs(1));
        frame(&ctx, &mut app);
        assert!(app.watch.ui.undo_until.is_none());
    }
}
