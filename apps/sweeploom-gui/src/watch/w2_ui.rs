//! The Watch 2 pieces of the Watch screen (frozen, W2-0). Package W2 fills in the bodies; the hooks
//! in the alert detail, the Rules tab and the toast call exactly these.

use eframe::egui;

use super::Watch;
use super::activity::shown;
use super::types::{Alert, AlertState, Severity};
use super::ui_detail::Env;
use crate::theme::Tone;
use sweeploom_watchos::wifi::{Backend, Status};

#[path = "w2_ui_card.rs"]
mod card;
#[path = "w2_ui_chart.rs"]
mod chart;
#[path = "w2_ui_settings.rs"]
mod settings;
#[path = "w2_ui_text.rs"]
mod words;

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
    alert.rule.id == "net.wifi_deauth"
}

/// Cards after the evidence: the activity chart or the network facts.
pub(super) fn extra_card(ui: &mut egui::Ui, alert: &Alert, env: &Env) {
    match alert.rule.id {
        "app.spike" | "app.trend" => chart::card(ui, alert),
        "net.wifi_deauth" => card::card(ui, alert, env.now),
        _ => {}
    }
}

/// Settings of the selected rule, under its catalog text.
pub(super) fn rule_settings(ui: &mut egui::Ui, id: &str, watch: &mut Watch) {
    settings::draw(ui, id, watch);
}

/// Words for a Watch 2 rule; `None` for every other rule.
pub(super) fn text(id: &str) -> Option<RuleText> {
    words::text(id)
}

/// A status for the Rules table when the rule cannot do its job here ("No Wi-Fi adapter").
/// No caller yet: the `ui_rules_text::status` hook is missing from the contract.
#[allow(dead_code)]
pub(super) fn status(watch: &Watch, id: &str) -> Option<(&'static str, Tone)> {
    let _ = watch;
    if id != "net.wifi_deauth" {
        return None;
    }
    match shown(|s| s.wifi.clone())? {
        Status::NoAdapter => Some(("No Wi-Fi adapter", Tone::Muted)),
        Status::NamesHidden(_) => Some(("Names hidden", Tone::Caution)),
        Status::ReasonsUnavailable(_) if cfg!(target_os = "macos") => {
            Some(("Needs admin for reasons", Tone::Caution))
        }
        Status::Unsupported => Some(("Not on this system", Tone::Muted)),
        Status::Failed(_) => Some(("Listener failed", Tone::Warn)),
        _ => None,
    }
}

/// The lines under the Rules table: the Wi-Fi backend ("Wi-Fi: listening (Windows: no reason
/// codes)") and the activity note ("Skipped a burst across 12 apps at 14:03"). No caller yet.
#[allow(dead_code)]
pub(super) fn status_line(watch: &Watch) -> Option<String> {
    let activity = watch.activity.status_line();
    let wifi = wifi_line();
    match (wifi, activity) {
        (Some(w), Some(a)) => Some(format!("{w}. {a}")),
        (w, a) => w.or(a),
    }
}

fn wifi_line() -> Option<String> {
    let text = match shown(|s| s.wifi.clone())? {
        Status::Listening(Backend::WindowsWlan) => {
            "listening (Windows: no reason codes)".to_owned()
        }
        Status::Listening(Backend::LinuxNl80211) => {
            "listening (Linux nl80211, frames visible)".to_owned()
        }
        Status::Listening(Backend::LinuxNl80211Monitor) => {
            "listening (Linux nl80211 and a monitor interface)".to_owned()
        }
        Status::Listening(Backend::MacCoreWlan) => {
            "listening (macOS CoreWLAN, no reasons)".to_owned()
        }
        Status::Listening(Backend::MacCoreWlanLog) => {
            "listening (macOS CoreWLAN and the system log)".to_owned()
        }
        Status::NoAdapter => "no adapter".to_owned(),
        Status::NamesHidden(why) | Status::ReasonsUnavailable(why) => format!("listening; {why}"),
        Status::MonitorNeedsCapNetRaw => {
            "listening; the monitor interface needs CAP_NET_RAW".to_owned()
        }
        Status::Dropped(n) => format!("listening; {n} events were lost"),
        Status::Failed(e) => format!("failed ({e})"),
        Status::Unsupported => "not available on this system".to_owned(),
    };
    Some(format!("Wi-Fi: {text}"))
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
