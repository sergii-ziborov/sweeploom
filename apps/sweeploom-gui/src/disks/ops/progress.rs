//! The dialog after confirm: the permission wait, the phases with progress and a live log,
//! and the result. The log is the one part that scrolls, inside itself.

use eframe::egui::{self, CornerRadius, RichText, Sense, vec2};
use sweeploom_disks::Phase;

use super::state::{Run, Stage};
use crate::theme::{self, Tone};

/// Declined permission.
pub(crate) const DECLINED: &str = "Nothing changed. Windows permission was not given.";
/// The sentence added to a failure after the Run phase.
pub(crate) const REREAD: &str = "The layout may have changed; it was read again.";

/// The phases shown for a run, in order.
pub(crate) fn phases(locks: bool) -> Vec<(Phase, &'static str)> {
    let mut list = vec![
        (Phase::Permission, "Permission"),
        (Phase::Recheck, "Re-check"),
    ];
    if locks {
        list.push((Phase::Lock, "Lock"));
    }
    list.push((Phase::Run, "Run"));
    list.push((Phase::Verify, "Verify"));
    list
}

fn position(list: &[(Phase, &str)], phase: Option<Phase>) -> Option<usize> {
    phase.and_then(|p| list.iter().position(|(q, _)| *q == p))
}

/// The steps row: done, current and pending dots with their names.
fn steps(ui: &mut egui::Ui, run: &Run, locks: bool, finished: bool) {
    let list = phases(locks);
    let now = position(&list, run.phase).unwrap_or(0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (index, (_, name)) in list.iter().enumerate() {
            let (color, strong) = if finished || index < now {
                (theme::tone(ui, Tone::Ok), false)
            } else if index == now {
                (theme::accent(), true)
            } else {
                (theme::muted(ui), false)
            };
            let (rect, _) = ui.allocate_exact_size(vec2(10.0, 18.0), Sense::hover());
            ui.painter().circle_filled(rect.center(), 4.0, color);
            let text = RichText::new(*name).size(12.5).color(color);
            ui.label(if strong { text.strong() } else { text });
            ui.add_space(theme::SM);
        }
    });
}

fn bar(ui: &mut egui::Ui, fraction: Option<f32>) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(3), theme::inset(ui));
    let filled = match fraction {
        Some(f) => f.clamp(0.0, 1.0),
        None => {
            // No percent from Windows: a slow sweep shows it is alive.
            let t = ui.input(|i| i.time) as f32;
            ui.ctx().request_repaint();
            0.15 + 0.1 * (t * 2.0).sin().abs()
        }
    };
    let mut done = rect;
    done.set_width(rect.width() * filled);
    painter.rect_filled(done, CornerRadius::same(3), theme::accent());
}

/// Height of one log row.
const LOG_ROW: f32 = 18.0;

/// The log lines, newest at the bottom, in a table that scrolls inside a fixed well.
/// Long lines are cut; the whole text is on hover and in the log file.
pub(crate) fn log(ui: &mut egui::Ui, run: &Run, height: f32) {
    egui::Frame::new()
        .fill(theme::inset(ui))
        .corner_radius(CornerRadius::same(theme::RADIUS))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            let height = (height - 12.0).max(LOG_ROW);
            ui.set_min_height(height);
            let muted = theme::muted(ui);
            crate::widgets::table(ui, "disks-op-log")
                .column(egui_extras::Column::exact(64.0))
                .column(egui_extras::Column::remainder().clip(true))
                .max_scroll_height(height)
                .min_scrolled_height(0.0)
                .auto_shrink([false, true])
                .stick_to_bottom(true)
                .body(|body| {
                    body.rows(LOG_ROW, run.log.len(), |mut row| {
                        let (time, text) = &run.log[row.index()];
                        row.col(|ui| {
                            ui.label(RichText::new(time).size(11.5).monospace().color(muted));
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(RichText::new(text).size(12.0)).truncate());
                        });
                    });
                });
        });
}

/// The text of a finished or waiting stage, with its tone.
pub(crate) fn result_text(stage: &Stage) -> Option<(String, Tone)> {
    match stage {
        Stage::Waiting => Some((
            "Waiting for Windows permission. Answer the prompt to continue.".to_owned(),
            Tone::Info,
        )),
        Stage::Done(text) => Some((text.clone(), Tone::Ok)),
        Stage::Failed { text, after_run } => {
            let text = if *after_run && !text.contains(REREAD) {
                format!("{text} {REREAD}")
            } else {
                text.clone()
            };
            Some((text, Tone::Warn))
        }
        Stage::Declined => Some((DECLINED.to_owned(), Tone::Neutral)),
        Stage::Blocked(block) => Some((block.text.clone(), Tone::Warn)),
        Stage::Form | Stage::Running => None,
    }
}

/// The body after confirm. `log_height` is what the window leaves for the log.
pub(crate) fn body(
    ui: &mut egui::Ui,
    stage: &Stage,
    run: Option<&Run>,
    locks: bool,
    log_height: f32,
) {
    if let Some((text, tone)) = result_text(stage) {
        let color = theme::tone(ui, tone);
        ui.add(egui::Label::new(RichText::new(text).size(13.5).color(color)).wrap());
        ui.add_space(theme::MD);
    }
    let Some(run) = run else {
        return;
    };
    steps(ui, run, locks, matches!(stage, Stage::Done(_)));
    ui.add_space(theme::SM);
    if stage.running() {
        let (pct, text) = run.progress.clone().unwrap_or((None, String::new()));
        bar(ui, pct.map(|p| p / 100.0));
        ui.add_space(4.0);
        let elapsed = run.elapsed() as u64;
        let line = format!(
            "{}{}:{:02} elapsed{}",
            if text.is_empty() {
                String::new()
            } else {
                format!("{text} \u{b7} ")
            },
            elapsed / 60,
            elapsed % 60,
            if run.cancel_sent {
                " \u{b7} stopping"
            } else {
                ""
            },
        );
        ui.label(RichText::new(line).size(12.0).color(theme::muted(ui)));
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(250));
    } else if let Some(took) = run.took {
        let line = format!("Took {took:.1} s");
        ui.label(RichText::new(line).size(12.0).color(theme::muted(ui)));
    }
    ui.add_space(theme::SM);
    log(ui, run, log_height);
}
