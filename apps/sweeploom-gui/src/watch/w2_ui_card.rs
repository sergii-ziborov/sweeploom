//! "Network at the time": the card of a `net.wifi_deauth` alert (B.5 of the spec), drawn instead
//! of the Process card, and what the user can do about it.

use std::time::SystemTime;

use eframe::egui::{self, RichText};

use crate::theme;
use crate::watch::activity::shown;
use crate::watch::types::Alert;
use crate::watch::wifi::facts::{backend_word, cause_word};
use crate::watch::wifi::report::{pmf_text, security_text};
use crate::watch::wifi::{DisconnectFact, WifiFacts};

/// What the user can do, in order (B.5).
pub(super) const ADVICE: [&str; 4] = [
    "If this is a public or unfamiliar network, disconnect and use mobile data, or a VPN, until it stops.",
    "Do not type passwords into pages that appear after reconnecting. A fake access point often shows a 'sign in' page that asks for the Wi-Fi password.",
    "On your own router: turn on WPA3, or set Protected Management Frames (802.11w) to Required. Forged disconnect frames then stop working.",
    "Compare the access point address with the one in your router's admin page.",
];

fn row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(label).size(12.5).color(theme::muted(ui)));
        ui.add(egui::Label::new(RichText::new(value).size(12.5)).wrap());
    });
}

fn ago(at: SystemTime, now: SystemTime) -> String {
    let secs = now.duration_since(at).map_or(0, |d| d.as_secs());
    match secs {
        0..60 => format!("{secs} s ago"),
        60..3_600 => format!("{} min ago", secs / 60),
        _ => format!("{} h ago", secs / 3_600),
    }
}

/// One disconnect in words.
pub(super) fn drop_line(d: &DisconnectFact, now: SystemTime) -> String {
    let mut out = format!("{}: {}", ago(d.at, now), cause_word(d.cause));
    if let Some(r) = d.reason {
        out.push_str(&format!(
            ", reason {r}: {}",
            sweeploom_watchos::wifi::reason_text(r)
        ));
    }
    if let Some(q) = d.signal {
        out.push_str(&format!(", signal {q} %"));
    }
    if d.frames > 0 {
        out.push_str(&format!(", {} frames", d.frames));
    }
    out
}

/// The rows of the card as `(label, value)`.
pub(super) fn rows(f: &WifiFacts) -> Vec<(&'static str, String)> {
    let name = f
        .ssid
        .clone()
        .unwrap_or_else(|| "name hidden (location access is off)".to_owned());
    let source = f.backend.map_or("listener not running", backend_word);
    let mut out = vec![("Network", format!("{name} on {}, from {source}", f.iface))];
    if let Some(before) = &f.bssid_before {
        let local = if f.before_local {
            " (locally administered)"
        } else {
            ""
        };
        out.push(("Access point before", format!("{before}{local}")));
    }
    if let Some(after) = &f.bssid_after {
        out.push(("Access point after", after.clone()));
    }
    let sec = |s: Option<_>| s.map_or("not reported", security_text);
    let security = match f.security_after {
        Some(after) => format!(
            "{} \u{2192} {}",
            sec(f.security_before),
            security_text(after)
        ),
        None => sec(f.security_before).to_owned(),
    };
    out.push((
        "Security",
        format!("{security}; PMF {} ({})", pmf_text(f.pmf), f.pmf_from),
    ));
    if !f.hidden.is_empty() {
        out.push(("What the OS hides", f.hidden.join("; ")));
    }
    out
}

fn open_settings() {
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer.exe")
        .arg("ms-settings:network-wifi")
        .spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.wifi-settings-extension")
        .spawn();
}

/// The card, when the alert has network facts.
pub(super) fn card(ui: &mut egui::Ui, alert: &Alert, now: SystemTime) {
    let Some(facts) = shown(|s| s.facts.get(&alert.id).cloned()) else {
        return;
    };
    ui.add_space(theme::SM);
    ui.label(RichText::new("Network at the time").size(13.5).strong());
    for (label, value) in rows(&facts) {
        row(ui, label, &value);
    }
    if !facts.disconnects.is_empty() {
        ui.label(
            RichText::new("Disconnects, newest first")
                .size(12.5)
                .color(theme::muted(ui)),
        );
        for d in facts.disconnects.iter().rev() {
            ui.add(egui::Label::new(RichText::new(drop_line(d, now)).size(12.0)).wrap());
        }
    }
    ui.add_space(theme::SM);
    ui.label(RichText::new("What you can do").size(13.5).strong());
    for line in ADVICE {
        ui.add(egui::Label::new(RichText::new(format!("\u{2022} {line}")).size(12.5)).wrap());
    }
    if cfg!(any(windows, target_os = "macos")) && ui.button("Open Wi-Fi settings").clicked() {
        open_settings();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use sweeploom_watchos::wifi::{Backend, Pmf, Security};

    use super::*;
    use crate::watch::wifi::Cause;

    #[test]
    fn rows_and_drop_lines_read_well() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(10_000);
        let facts = WifiFacts {
            ssid: None,
            iface: "wlan0".to_owned(),
            backend: Some(Backend::LinuxNl80211),
            bssid_before: Some("02:00:00:00:00:01".to_owned()),
            before_local: true,
            bssid_after: Some("06:00:00:00:00:77".to_owned()),
            security_before: Some(Security::Wpa3Personal),
            security_after: Some(Security::Wpa2Personal),
            pmf: Pmf::Off,
            pmf_from: "our association request",
            disconnects: Vec::new(),
            hidden: vec![crate::watch::finding::BLIND_NAMES],
        };
        let rows = rows(&facts);
        assert!(rows[0].1.starts_with("name hidden"));
        assert_eq!(rows[1].1, "02:00:00:00:00:01 (locally administered)");
        assert_eq!(
            rows[3].1,
            "WPA3-Personal \u{2192} WPA2-Personal; PMF Off (our association request)"
        );
        assert_eq!(rows.len(), 5);
        let d = DisconnectFact {
            at: now - Duration::from_secs(120),
            cause: Cause::ApFrames,
            reason: Some(7),
            signal: Some(80),
            frames: 2,
        };
        let line = drop_line(&d, now);
        assert!(
            line.starts_with("2 min ago: access point sent a disconnect frame, reason 7: Class 3")
        );
        assert!(line.ends_with("signal 80 %, 2 frames"));
        assert_eq!(ADVICE.len(), 4);
    }
}
