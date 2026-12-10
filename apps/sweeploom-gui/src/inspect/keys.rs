//! Modal keyboard rules: tab shortcuts and the Esc priority.

use eframe::egui::{self, Key, Modifiers};

use super::{Action, InspectTab, Open};

const TABS: [InspectTab; 3] = [InspectTab::Overview, InspectTab::Network, InspectTab::Disk];

/// `Cmd/Ctrl+Tab` and `Cmd/Ctrl+1..3` pick a tab.
pub(super) fn shortcuts(ctx: &egui::Context, open: &Open, actions: &mut Vec<Action>) {
    if open.net.node.is_some() {
        // The node modal is on top and owns the keyboard.
        return;
    }
    let cmd = Modifiers::COMMAND;
    let at = TABS.iter().position(|tab| *tab == open.tab).unwrap_or(0);
    let back = ctx.input_mut(|input| input.consume_key(cmd | Modifiers::SHIFT, Key::Tab));
    let forward = !back && ctx.input_mut(|input| input.consume_key(cmd, Key::Tab));
    let mut next = None;
    if back || forward {
        next = Some(TABS[(at + if forward { 1 } else { TABS.len() - 1 }) % TABS.len()]);
    }
    for (index, key) in [Key::Num1, Key::Num2, Key::Num3].into_iter().enumerate() {
        if ctx.input_mut(|input| input.consume_key(cmd, key)) {
            next = Some(TABS[index]);
        }
    }
    if let Some(tab) = next {
        // egui moves focus on every Tab press; give it back.
        ctx.memory_mut(|memory| {
            if let Some(id) = memory.focused() {
                memory.surrender_focus(id);
            }
        });
        actions.push(Action::Tab(tab));
    }
}

/// Esc: a popup closes first (egui), then a focused text field (clear it, then
/// let go), then the stop confirmation; only then does `should_close` take it.
pub(super) fn escape(ctx: &egui::Context, open: &Open, actions: &mut Vec<Action>) {
    if open.net.node.is_some() {
        return;
    }
    if egui::Popup::is_any_open(ctx) || !ctx.input(|input| input.key_pressed(Key::Escape)) {
        return;
    }
    let eat = || ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
    if let Some(id) = open.field_focus {
        eat();
        match field_text(open) {
            Some((text, clear)) if !text.is_empty() => {
                actions.push(clear);
                // egui already dropped focus for this Esc; keep the field active.
                ctx.memory_mut(|memory| memory.request_focus(id));
            }
            _ => ctx.memory_mut(|memory| memory.surrender_focus(id)),
        }
        return;
    }
    if open.confirm_stop {
        eat();
        actions.push(Action::ConfirmStop(false));
    }
}
/// The filter text of the current tab and the action that clears it.
fn field_text(open: &Open) -> Option<(&str, Action)> {
    match open.tab {
        InspectTab::Network => Some((&open.net.filter, Action::Filter(String::new()))),
        InspectTab::Disk => Some((&open.disk_ui.filter, Action::DiskFilter(String::new()))),
        InspectTab::Overview => None,
    }
}
