//! The Quick fill picker: an always-on-top immediate viewport.
//! It lists names and usernames only. A password never reaches this file.

use eframe::egui::{self, Key, Modifiers, RichText, TextEdit, ViewportBuilder, ViewportClass};
use zeroize::Zeroizing;

use crate::quick_fill::{Mode, Picker, picker_viewport};
use crate::quick_fill_match::{Ranked, visible};
use crate::widgets;

/// What the user asked for in the picker.
pub(crate) enum Action {
    /// Nothing yet.
    None,
    /// Close without filling.
    Cancel,
    /// Type the login into the captured window.
    Fill {
        name: String,
        remember: Option<String>,
    },
    /// Put the password on the clipboard.
    Copy {
        name: String,
        remember: Option<String>,
    },
    /// Open the vault with this passphrase.
    Unlock(Zeroizing<String>),
}

struct Keys {
    up: bool,
    down: bool,
    enter: bool,
    first: bool,
}

/// Draw the picker. Not drawing it closes the window.
pub(crate) fn show(ctx: &egui::Context, picker: &mut Picker, can_fill: bool) -> Action {
    let builder = ViewportBuilder::default()
        .with_title("SweepLoom Quick Fill")
        .with_inner_size([480.0, 420.0])
        .with_resizable(false)
        .with_always_on_top()
        .with_minimize_button(false)
        .with_maximize_button(false);
    ctx.show_viewport_immediate(picker_viewport(), builder, |ctx, class| {
        let first = !picker.focused;
        if picker.claim_focus(ctx, first) {
            return Action::Cancel;
        }
        let (keys, esc) = read_keys(ctx, first);
        if esc || ctx.input(|input| input.viewport().close_requested()) {
            return Action::Cancel;
        }
        let mut action = Action::None;
        if class == ViewportClass::Embedded {
            egui::Window::new("SweepLoom Quick Fill")
                .show(ctx, |ui| action = body(ui, picker, can_fill, &keys));
        } else {
            egui::CentralPanel::default()
                .show(ctx, |ui| action = body(ui, picker, can_fill, &keys));
        }
        action
    })
}

/// Take the keys before a text field can swallow them.
fn read_keys(ctx: &egui::Context, first: bool) -> (Keys, bool) {
    ctx.input_mut(|input| {
        let keys = Keys {
            up: input.consume_key(Modifiers::NONE, Key::ArrowUp),
            down: input.consume_key(Modifiers::NONE, Key::ArrowDown),
            enter: input.consume_key(Modifiers::NONE, Key::Enter),
            first,
        };
        (keys, input.consume_key(Modifiers::NONE, Key::Escape))
    })
}

fn body(ui: &mut egui::Ui, picker: &mut Picker, can_fill: bool, keys: &Keys) -> Action {
    header(ui, picker);
    if let Some(error) = &picker.error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }
    if picker.working {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Working…");
        });
    }
    match picker.mode {
        Mode::Unlock => unlock_body(ui, picker, keys),
        Mode::List => list_body(ui, picker, can_fill, keys),
    }
}

fn header(ui: &mut egui::Ui, picker: &Picker) {
    let (Some(window), Some(target)) = (&picker.window, &picker.target) else {
        widgets::caption(
            ui,
            "SweepLoom was in front, so there is no window to fill. Copy a password instead.",
        );
        return;
    };
    let exe = if window.exe.is_empty() {
        "unknown program"
    } else {
        &window.exe
    };
    ui.add(
        egui::Label::new(RichText::new(format!("Fill into: {exe} - {}", window.title)).strong())
            .truncate(),
    );
    if let Some(host) = target.host() {
        widgets::caption(ui, format!("Site: {host}"));
    }
    if picker.elevated {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!(
                "{exe} runs as administrator. Windows blocks typing into it: run SweepLoom as administrator, or use Copy password."
            ),
        );
    }
}

fn unlock_body(ui: &mut egui::Ui, picker: &mut Picker, keys: &Keys) -> Action {
    ui.add_space(8.0);
    ui.label("The vault is locked. Enter the passphrase to open it.");
    let edit = ui.add(
        TextEdit::singleline(&mut picker.passphrase)
            .password(true)
            .desired_width(f32::INFINITY)
            .hint_text("Passphrase"),
    );
    if keys.first {
        edit.request_focus();
    }
    let ready = !picker.working && !picker.passphrase.is_empty();
    let mut action = Action::None;
    ui.horizontal(|ui| {
        if (widgets::button(ui, "Unlock", ready).clicked() || (keys.enter && ready)) && ready {
            action = Action::Unlock(Zeroizing::new(std::mem::take(&mut picker.passphrase)));
        }
        if widgets::button(ui, "Cancel", true).clicked() {
            action = Action::Cancel;
        }
    });
    action
}

fn list_body(ui: &mut egui::Ui, picker: &mut Picker, can_fill: bool, keys: &Keys) -> Action {
    let search = ui.add(
        TextEdit::singleline(&mut picker.search)
            .hint_text("Search logins")
            .desired_width(f32::INFINITY),
    );
    if keys.first {
        search.request_focus();
    }
    if search.changed() {
        picker.selected = 0;
    }
    let shown = visible(&picker.items, &picker.search);
    let moved = step(picker, keys, shown.len());
    let height = (ui.available_height() - 112.0).max(80.0);
    let (clicked, double) = list(ui, picker, &shown, moved, height);
    if let Some(row) = clicked {
        picker.selected = row;
    }
    footer(ui, picker, &shown, can_fill, keys.enter || double)
}

/// Apply Up and Down. True when the selection moved.
fn step(picker: &mut Picker, keys: &Keys, count: usize) -> bool {
    let before = picker.selected;
    picker.selected = picker.selected.min(count.saturating_sub(1));
    if keys.down && picker.selected + 1 < count {
        picker.selected += 1;
    }
    if keys.up {
        picker.selected = picker.selected.saturating_sub(1);
    }
    picker.selected != before
}

fn list(
    ui: &mut egui::Ui,
    picker: &Picker,
    shown: &[usize],
    moved: bool,
    height: f32,
) -> (Option<usize>, bool) {
    let mut clicked = None;
    let mut double = false;
    egui::ScrollArea::vertical()
        .max_height(height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if shown.is_empty() {
                ui.label(if picker.items.is_empty() {
                    "No logins yet. Add one on the Vault screen."
                } else {
                    "No login matches the search."
                });
            }
            for (row, &index) in shown.iter().enumerate() {
                let selected = row == picker.selected;
                let response = ui.selectable_label(selected, row_text(&picker.items[index]));
                if response.clicked() {
                    clicked = Some(row);
                }
                double |= response.double_clicked();
                if selected && moved {
                    response.scroll_to_me(None);
                }
            }
        });
    (clicked, double)
}

fn row_text(item: &Ranked) -> RichText {
    let login = &item.login;
    let text = format!(
        "{}  {}  {}  {}",
        if item.score > 0 { "●" } else { "  " },
        login.name,
        login.username,
        login.targets.join(" ")
    );
    if item.score > 0 {
        RichText::new(text).strong()
    } else {
        RichText::new(text)
    }
}

fn footer(
    ui: &mut egui::Ui,
    picker: &mut Picker,
    shown: &[usize],
    can_fill: bool,
    enter: bool,
) -> Action {
    let chosen = shown.get(picker.selected).map(|&index| {
        (
            picker.items[index].login.name.clone(),
            picker.items[index].score,
        )
    });
    let remember = remember_rule(ui, picker, chosen.as_ref());
    let idle = chosen.is_some() && !picker.working;
    let fill_ok = idle && can_fill && picker.window.is_some();
    let mut action = Action::None;
    ui.horizontal(|ui| {
        let fill = widgets::button(ui, "Fill", fill_ok).clicked();
        let copy = widgets::button(ui, "Copy password", idle).clicked();
        let name = chosen.as_ref().map(|(name, _)| name.clone());
        if let Some(name) = name {
            if fill || (enter && fill_ok) {
                action = Action::Fill { name, remember };
            } else if copy {
                action = Action::Copy { name, remember };
            }
        }
        if widgets::button(ui, "Cancel", true).clicked() {
            action = Action::Cancel;
        }
    });
    action
}

/// The "Remember for" box. Ticked by default for a login that did not match.
fn remember_rule(
    ui: &mut egui::Ui,
    picker: &mut Picker,
    chosen: Option<&(String, u32)>,
) -> Option<String> {
    let (rule, (name, score)) = (picker.rule.clone()?, chosen?);
    let mut on = match &picker.remember {
        Some((saved, value)) if saved == name => *value,
        _ => *score == 0,
    };
    if widgets::check_label(ui, &mut on, &format!("Remember for {rule}")).changed() {
        picker.remember = Some((name.clone(), on));
    }
    on.then_some(rule)
}
