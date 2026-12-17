//! The words for a stretch hidden in the tray.

use super::hover::{TrayFacts, tray_gap_text};

fn facts(keep: bool, watch_live: bool, watch_background: bool) -> TrayFacts {
    TrayFacts {
        keep,
        watch_live,
        watch_background,
    }
}

#[test]
fn only_the_background_setting_off_says_watch_in_background_off() {
    let text = tray_gap_text(facts(false, true, false));
    assert!(text.contains("Watch in background off"), "{text}");
    assert!(!text.contains("Watch off"), "{text}");
    assert!(text.contains("not set to Keep"), "{text}");
}

#[test]
fn watch_off_names_watch_and_background_on_names_only_the_tray_setting() {
    let off = tray_gap_text(facts(false, false, true));
    assert!(off.contains("with Watch off"), "{off}");
    let on = tray_gap_text(facts(false, true, true));
    assert!(!on.contains("Watch"), "{on}");
    assert!(on.contains("not set to Keep"), "{on}");
}

#[test]
fn with_keep_watch_is_not_blamed() {
    for (live, background) in [(false, false), (true, false), (true, true)] {
        let text = tray_gap_text(facts(true, live, background));
        assert!(!text.contains("Watch"), "{text}");
        assert!(text.contains("no sample arrived"), "{text}");
    }
}
