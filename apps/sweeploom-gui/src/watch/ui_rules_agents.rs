//! The "Agent activity" setting of the Rules tab: how the Alerts list shows
//! what trusted agent sessions (Claude Code, Codex, Cursor, VS Code) do.

use eframe::egui::{self, RichText};

use crate::prefs::AgentMode;
use crate::theme;
use crate::widgets;

const HINT: &str = "An alert is agent activity when every program between it and an agent \
                    session (Claude Code, Codex, Cursor, VS Code) is a signed app in its usual \
                    folder or a Windows program. It is then Info, not a warning. Alerts about \
                    secrets, downloads that run, and anything High keep their level.";

fn caption(mode: AgentMode) -> &'static str {
    match mode {
        AgentMode::Show => "Each alert listed under Info",
        AgentMode::Group => "One row per session under Agent activity",
        AgentMode::Quiet => "Kept in the history, not listed",
    }
}

/// One row: label, Show / Group / Quiet, and what the choice does. True when
/// the choice changed.
pub(super) fn row(ui: &mut egui::Ui, mode: &mut AgentMode) -> bool {
    let before = *mode;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::SM;
        ui.label(RichText::new("Agent activity").size(13.0))
            .on_hover_text(HINT);
        let options = [
            (AgentMode::Show, "Show"),
            (AgentMode::Group, "Group"),
            (AgentMode::Quiet, "Quiet"),
        ];
        widgets::segmented(ui, mode, &options);
        let text = RichText::new(caption(*mode))
            .size(12.5)
            .color(theme::muted(ui));
        ui.add(egui::Label::new(text).truncate())
            .on_hover_text(HINT);
    });
    *mode != before
}
