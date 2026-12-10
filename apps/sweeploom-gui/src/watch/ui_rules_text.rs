//! Words for the Rules tab: severity ranges, statuses and what a rule cannot see.

use super::catalog::Rule;
use super::types::Family;
use super::w2_ui;
use crate::theme::Tone;

/// The severities a rule can raise, as shown in the Rules table.
pub(super) fn severity_range(id: &str) -> &'static str {
    if let Some(text) = w2_ui::text(id) {
        return text.severity;
    }
    match id {
        "net.raw_ip" | "app.hidden_hog" => "Low",
        "net.listen_any" | "net.odd_port" | "net.proxy" | "app.exe_gone" | "file.hosts" => "Medium",
        "app.child_shell" | "file.browser_secrets" | "file.password_db" | "file.wallet" => "High",
        "net.lolbin" | "net.beacon" | "net.upload" => "Low to High",
        "net.tunnel" | "app.temp_exe" | "app.remote_access" | "file.autostart" => "Low to Medium",
        _ => "Medium to High",
    }
}

/// Where a rule's data comes from, plainly.
pub(super) fn cannot_see(rule: &Rule) -> &'static str {
    if rule.needs.admin {
        return "Without administrator rights there are no byte counts, so this rule does not \
                run. Even with them, it sees sizes only, never what was sent.";
    }
    if let Some(text) = w2_ui::text(rule.id) {
        return text.cannot_see;
    }
    match (rule.family, rule.id) {
        (_, "file.autostart" | "file.hosts" | "net.proxy") => {
            "Checked every 5 minutes. Watch does not know which program made the change."
        }
        (Family::Network, _) => {
            "Connections that open and close between two checks are usually not seen. Traffic \
             contents are never read. Programs running as administrator are judged by name \
             only, and Windows' own service names are left out."
        }
        (Family::Apps, _) => {
            "Programs that start and exit between two checks are usually missed. Programs running \
             as administrator show only their name."
        }
        (Family::Files, _) => {
            "Open files are checked about once every 8 minutes per app. File contents are never \
             read, only that the file was open."
        }
    }
}

/// What the buttons of an alert from this family do.
pub(super) fn actions(rule: &Rule) -> &'static str {
    if let Some(text) = w2_ui::text(rule.id) {
        return text.actions;
    }
    match (rule.family, rule.id) {
        (_, "file.hosts") => "Reveal the file.",
        (_, "net.proxy") => "Open Internet Options to look at the value.",
        (Family::Network, _) => "Show connections, Inspect the app, or mute it.",
        (Family::Apps, _) => "Inspect the app or reveal its file.",
        (Family::Files, _) => "Inspect the app (Disk tab) or reveal the file.",
    }
}

/// The status of a rule on this machine.
pub(super) fn status(rule: &Rule, on: bool, bytes: bool) -> (&'static str, Tone) {
    if crate::edition::STORE {
        ("Full edition", Tone::Muted)
    } else if rule.needs.windows && !cfg!(windows) {
        ("Not on this OS", Tone::Muted)
    } else if rule.needs.admin && !bytes {
        ("Needs admin rights", Tone::Caution)
    } else if on {
        ("On", Tone::Ok)
    } else {
        ("Off", Tone::Muted)
    }
}

/// A rule's checkbox can be used.
pub(super) fn togglable(rule: &Rule) -> bool {
    !crate::edition::STORE && !(rule.needs.windows && !cfg!(windows))
}

/// What Watch cannot do yet.
pub(super) const NOT_YET: &str = "Not watched yet: scheduled tasks, code signatures, the DNS \
     client cache. SweepLoom does not send notifications outside its own window.";

/// What Watch can and cannot see, for the Details window: source, seen, not seen.
pub(super) const SEEN: &[(&str, &str, &str)] = &[
    (
        "Processes",
        "Alive at a check, every few seconds",
        "Children that start and exit between checks",
    ),
    (
        "Connections",
        "Open at a check",
        "Connections shorter than the gap between checks",
    ),
    (
        "Open files",
        "Held open at the moment of a check; each app about every 8 min",
        "A read that opens, copies and closes in milliseconds",
    ),
    (
        "Bytes per connection",
        "Only with administrator rights",
        "Everything else",
    ),
    (
        "Elevated or other users' processes",
        "Name only; network rules still judge them by name",
        "Program file, command line, open files",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::watch::RULES;

    #[test]
    fn every_rule_has_words() {
        for rule in RULES {
            assert!(!severity_range(rule.id).is_empty());
            assert!(!cannot_see(rule).is_empty());
            assert!(!actions(rule).is_empty());
        }
        assert_eq!(severity_range("app.child_shell"), "High");
    }

    #[test]
    fn upload_needs_admin_rights_without_byte_counts() {
        let rule = crate::watch::by_id("net.upload").unwrap();
        assert_eq!(status(rule, true, false).0, "Needs admin rights");
        assert_eq!(status(rule, true, true).0, "On");
        assert_eq!(status(rule, false, true).0, "Off");
    }
}
