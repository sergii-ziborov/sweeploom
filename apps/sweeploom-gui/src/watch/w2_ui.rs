//! The Watch 2 pieces of the Watch screen (frozen, W2-0). Package W2 fills in the bodies; the hooks
//! in the alert detail, the Rules tab and the toast call exactly these.
//!
//! **Stub.** No card, no settings and no extra text yet; the toast rule is final.
#![allow(dead_code)]

use eframe::egui;

use super::Watch;
use super::types::{Alert, AlertState, Severity};
use super::ui_detail::Env;
use crate::theme::Tone;

/// The words the Rules tab shows for a Watch 2 rule.
pub(super) struct RuleText {
    /// Severities the rule can raise.
    pub severity: &'static str,
    /// What the rule cannot see.
    pub cannot_see: &'static str,
    /// What the buttons of its alerts do.
    pub actions: &'static str,
}

/// The alert has its own card instead of "Process at the time" (Wi-Fi alerts).
pub(super) fn has_card(alert: &Alert) -> bool {
    let _ = alert;
    false
}

/// Cards after the evidence: the activity chart or the network facts.
pub(super) fn extra_card(ui: &mut egui::Ui, alert: &Alert, env: &Env) {
    let _ = (ui, alert, env);
}

/// Settings of the selected rule, under its catalog text.
pub(super) fn rule_settings(ui: &mut egui::Ui, id: &str, watch: &mut Watch) {
    let _ = (ui, id, watch);
}

/// Words for a Watch 2 rule; `None` for every other rule.
pub(super) fn text(id: &str) -> Option<RuleText> {
    let _ = id;
    None
}

/// A status for the Rules table when the rule cannot do its job here ("No Wi-Fi adapter").
pub(super) fn status(watch: &Watch, id: &str) -> Option<(&'static str, Tone)> {
    let _ = (watch, id);
    None
}

/// A new Medium Wi-Fi alert raises the toast too: the user asked for a warning, not just monitoring.
pub(super) fn toasts(alert: &Alert) -> bool {
    alert.rule.id == "net.wifi_deauth"
        && alert.severity == Severity::Medium
        && alert.state == AlertState::New
}

#[cfg(test)]
#[path = "w2_ui_tests.rs"]
mod tests;
