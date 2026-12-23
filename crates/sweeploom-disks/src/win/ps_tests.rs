//! Tests of the PowerShell line classification.

use super::*;

#[test]
fn lines_are_sorted_into_events_progress_and_log() {
    let event = classify("@@{\"kind\":\"result\",\"text\":\"NoErrorsFound\"}\r\n");
    assert_eq!(
        event,
        PsLine::Event(serde_json::json!({"kind": "result", "text": "NoErrorsFound"}))
    );
    assert_eq!(
        classify("VERBOSE: Defragmentation:  42% complete..."),
        PsLine::Progress(
            Some(42.0),
            "VERBOSE: Defragmentation:  42% complete...".into()
        )
    );
    assert_eq!(percent_of("Percent complete 12.5%"), Some(12.5));
    assert_eq!(percent_of("Used 42% of the disk"), None);
    assert_eq!(percent_of("700% complete"), None);
    assert_eq!(classify("@@not json"), PsLine::Log("@@not json".into()));
    assert_eq!(classify("  plain  "), PsLine::Log("plain".into()));
}

#[test]
fn errors_are_cut_to_400_characters() {
    assert_eq!(short(" x "), "x");
    let long = "e".repeat(500);
    assert_eq!(short(&long).chars().count(), 401);
}

#[test]
fn a_silent_windows_operation_reports_waiting_without_a_fake_percentage() {
    assert_eq!(waiting_status(Duration::from_secs(14)), None);
    assert_eq!(
        waiting_status(Duration::from_secs(15)),
        Some(PsLine::Progress(
            None,
            "Windows is still working; no new progress has been reported.".into()
        ))
    );
}
