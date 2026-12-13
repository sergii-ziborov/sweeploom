//! Plain-text pieces of the Watch screens: the coverage line, the process
//! card rows and the copyable report. Nothing here draws.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use super::redact;
use super::types::{Alert, ProcessCard};
use super::{Watch, ui_parts};
use crate::app::SweepLoomApp;

fn millis(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH)
        .map_or(0, |gap| gap.as_millis() as u64)
}

/// "Known app: chrome", "Not on the known-app list" or "Could not be checked".
pub(super) fn identity_text(identity: &str) -> String {
    match identity {
        "plain" => "Not on the known-app list".to_owned(),
        "unverified" => "Could not be checked (the program file is unreadable)".to_owned(),
        other => other.strip_prefix("verified: ").map_or_else(
            || other.to_owned(),
            |name| format!("Known app: {name}, in its usual place"),
        ),
    }
}

/// Labelled facts about the process as it was, newest capture first.
pub(super) fn card_rows(
    card: &ProcessCard,
    home: &Path,
    now: SystemTime,
) -> Vec<(&'static str, String)> {
    let tilde = |path: &Path| crate::format::tilde(path, home);
    let mut rows = vec![("Process", format!("{} (pid {})", card.name, card.pid))];
    rows.push((
        "Program",
        card.exe
            .as_deref()
            .map_or_else(|| "not readable".to_owned(), tilde),
    ));
    rows.push((
        "Command",
        if card.command.is_empty() {
            "not readable".to_owned()
        } else {
            card.command.clone()
        },
    ));
    if let Some((name, exe, command)) = &card.parent {
        let mut text = name.clone();
        if let Some(exe) = exe {
            text = format!("{name}  {}", tilde(exe));
        }
        rows.push(("Started by", text));
        if !command.is_empty() {
            rows.push(("Its command", command.clone()));
        }
    }
    if let Some(name) = &card.grandparent {
        rows.push(("Before that", name.clone()));
    }
    if let Some(started) = card.started {
        rows.push(("Started", crate::format::ago(millis(now), millis(started))));
    }
    rows.push(("Identity", identity_text(card.identity)));
    rows
}

/// What an alert's detail shows for the process: the latest capture, else the first.
pub(super) fn card_of(alert: &Alert) -> Option<&ProcessCard> {
    alert.last_card.as_ref().or(alert.card.as_ref())
}

/// One line for the blind spots of an alert.
pub(super) fn blind_line(alert: &Alert) -> String {
    if alert.blind.is_empty() {
        return "Nothing was hidden for this alert. Watch still only sees what is running at \
                each check, so very short activity can be missed."
            .to_owned();
    }
    let mut parts: Vec<String> = alert.blind.iter().map(|text| (*text).to_owned()).collect();
    if let Some(first) = parts.first_mut() {
        let mut chars = first.chars();
        if let Some(head) = chars.next() {
            *first = head.to_uppercase().chain(chars).collect();
        }
    }
    format!("{}.", parts.join("; "))
}

/// The copyable report, redacted.
pub(super) fn report(alert: &Alert, home: &Path, now: SystemTime) -> String {
    let mut out = vec![
        "SweepLoom Watch alert".to_owned(),
        redact::text(&alert.title),
        format!(
            "{} severity, {}, {}",
            ui_parts::sev_label(alert.severity),
            alert.rule.family.label(),
            alert.rule.id
        ),
        format!(
            "{}. Seen {} time(s), last {} ago.",
            ui_parts::state_label(alert),
            alert.count,
            ui_parts::age(now, alert.last_seen)
        ),
    ];
    if let Some(origin) = &alert.origin {
        out.push(String::new());
        out.push(format!("Who started it: {}", origin.chip(home)));
        out.push(format!("  {}", origin.verdict()));
        for link in origin.chain.iter().rev() {
            let gone = if link.alive { "" } else { ", exited" };
            let label = link.trust.label();
            out.push(format!("  {} (pid {}): {label}{gone}", link.name, link.pid));
        }
    }
    if let Some(card) = card_of(alert) {
        out.push(String::new());
        out.push("Process at the time".to_owned());
        for (label, value) in card_rows(card, home, now) {
            out.push(format!("  {label}: {}", redact::text(&value)));
        }
        if let Some(decoded) = &card.decoded {
            out.push("  Decoded -EncodedCommand (text only, never run):".to_owned());
            out.extend(decoded.lines().map(|line| format!("    {line}")));
        }
    }
    out.push(String::new());
    out.push(format!("Why this matters: {}", alert.rule.why));
    out.push("Evidence (newest first)".to_owned());
    for line in &alert.evidence {
        out.push(format!(
            "  {} ago: {}",
            ui_parts::age(now, line.at),
            redact::text(&line.text)
        ));
    }
    out.push(format!(
        "What SweepLoom could not see: {}",
        blind_line(alert)
    ));
    out.push(format!("Often harmless when: {}", alert.rule.false_pos));
    out.join("\n")
}

/// "File checks: on", "stopped" or "not available".
pub(super) fn files_status(watch: &Watch) -> &'static str {
    if watch.is_inert() {
        "File checks: not available in this edition"
    } else if sweeploom_procio::background_stopped() {
        "File checks: stopped (a process did not answer; restart to retry)"
    } else {
        "File checks: on"
    }
}

/// "1 app", "3 apps".
fn apps(n: usize) -> String {
    format!("{n} app{}", if n == 1 { "" } else { "s" })
}

/// One line under the toolbar saying what Watch is looking at.
pub(super) fn coverage(app: &SweepLoomApp) -> String {
    if app.watch.is_inert() {
        return "Watch cannot see other apps in this edition.".to_owned();
    }
    if !app.prefs.watch_live {
        return "Watch is off. Turn it on under Rules.".to_owned();
    }
    let secs = Watch::interval(&app.prefs).as_secs();
    let procs = if app.watch.fake {
        (crate::rewind::live(app).snapshot).map_or(0, |s| s.processes.len())
    } else {
        app.watch.process_count()
    };
    let (open, _) = app.net.counts();
    let ((listed, skipped), stopped) = app.watch.coverage();
    let files = if stopped {
        "file checks stopped".to_owned()
    } else if listed + skipped == 0 {
        "file checks have not run yet".to_owned()
    } else if skipped == 0 {
        format!("last file check covered {}", apps(listed))
    } else {
        format!(
            "last file check covered {}, {skipped} could not be read",
            apps(listed)
        )
    };
    format!(
        "Looks every {secs} s \u{b7} {procs} processes \u{b7} {open} open connections \u{b7} {files}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_reads_in_plain_words() {
        assert_eq!(
            identity_text("verified: chrome"),
            "Known app: chrome, in its usual place"
        );
        assert!(identity_text("plain").starts_with("Not on"));
        assert!(identity_text("unverified").contains("unreadable"));
    }

    #[test]
    fn the_coverage_line_says_what_is_watched() {
        let mut app = crate::app::for_tests();
        assert!(coverage(&app).contains("this edition"));
        app.watch = Watch::live_for_tests();
        let line = coverage(&app);
        assert!(line.starts_with("Looks every 5 s"), "{line}");
        assert!(line.contains("file checks have not run yet"), "{line}");
        app.prefs.watch_live = false;
        assert!(coverage(&app).contains("off"));
    }
}
