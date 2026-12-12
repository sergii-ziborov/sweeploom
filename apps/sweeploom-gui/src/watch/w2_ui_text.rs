//! Rules-tab words of the Watch 2 rules: severities, blind spots and what the buttons do.

use super::RuleText;

/// Words for a Watch 2 rule; `None` for every other rule.
pub(super) fn text(id: &str) -> Option<RuleText> {
    let text = match id {
        "app.spike" => RuleText {
            severity: "Low; Medium or High when a shape (ransomware-like writes, upload, document reads) or a removable or new program adds to it",
            cannot_see: "Bursts shorter than a sample, network bytes without admin rights (Windows) or at all (macOS, Linux), and renames",
            actions: "Snooze this app for an hour, relearn its normal, or mute the rule for it",
        },
        "app.trend" => RuleText {
            severity: "Low; Medium for a removable or new program",
            cannot_see: "Climbs slower than five minutes, and the same blind spots as app.spike",
            actions: "Snooze or mute; the warning clears itself when the climb stops",
        },
        "app.usb_exec" => RuleText {
            severity: "Medium; High for a script from the drive, a bad signature or right after plugging in; Low for a signed portable app",
            cannot_see: "Programs that copied themselves off the drive first, and the drive's serial on macOS",
            actions: "Inspect the process, reveal the file, or mute this program",
        },
        "file.usb_bulk" => RuleText {
            severity: "Medium; High when the reader also uploads",
            cannot_see: "File names (only counts), and reads by programs that close files between samples",
            actions: "Inspect the process, or mute the rule for it",
        },
        "net.wifi_deauth" => RuleText {
            severity: "Medium for repeated drops or disconnect frames; High for rejected forged frames, a flood or a weaker twin network; Low for a network without frame protection",
            cannot_see: "Windows: who ended the connection and the 802.11 reason. macOS: reasons unless the system log is readable. Frames for other computers unless a Linux monitor interface exists",
            actions: "Open Wi-Fi settings, copy the report, dismiss, or mute the rule for this network",
        },
        _ => return None,
    };
    Some(text)
}

/// "What Watch can see": the two Watch 2 rows. No caller yet (the panel is not a W2 file).
#[allow(dead_code)]
pub(super) const CAN_SEE: [(&str, &str); 2] = [
    (
        "Activity",
        "Per-app CPU, disk bytes, new connections and child processes at each sample; not bursts shorter than a sample, network bytes without admin (Windows) or at all (macOS, Linux), or renames.",
    ),
    (
        "Wi-Fi",
        "Windows: connect, drop and roam. Linux: the disconnect frames sent to this computer. macOS: link changes and readable log reasons. Not frames for other computers unless a Linux monitor interface exists.",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_watch_2_rule_has_words_and_others_do_not() {
        for id in [
            "app.spike",
            "app.trend",
            "app.usb_exec",
            "file.usb_bulk",
            "net.wifi_deauth",
        ] {
            let t = text(id).expect(id);
            assert!(!t.severity.is_empty() && !t.cannot_see.is_empty() && !t.actions.is_empty());
            let all = format!("{} {} {}", t.severity, t.cannot_see, t.actions).to_lowercase();
            assert!(!all.contains("confirmed") && !all.contains("attack detected"));
        }
        assert!(text("net.new_listener").is_none());
        assert_eq!(CAN_SEE.len(), 2);
    }
}
