//! The words for a stretch hidden in the tray.

use super::hover::{TrayFacts, tray_gap_text};

#[test]
fn with_keep_watch_is_not_blamed() {
    let text = tray_gap_text(TrayFacts { keep: true });
    assert!(!text.contains("Watch"), "{text}");
    assert!(text.contains("no sample arrived"), "{text}");
}

#[test]
fn without_keep_now_the_text_names_only_the_tray_setting() {
    let text = tray_gap_text(TrayFacts { keep: false });
    assert!(!text.contains("Watch"), "{text}");
    assert!(text.contains("not set to Keep now"), "{text}");
}
