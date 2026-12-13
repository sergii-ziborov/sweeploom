//! Source scan of the decision sites (2.4 of the rewind spec): the files that
//! decide what is in use, build plans, freeze stop targets or start jobs must
//! never read the shown fields directly. A line that touches `snapshot`,
//! `sessions` or `net.flows` has to go through `rewind::`.

use std::path::Path;

/// D1-D7, relative to `src/`. Packages R3a and R3b append the files of D10-D13
/// and nothing else.
const FILES: &[&str] = &[
    "cleanup_ui.rs",
    "cleanup_jobs.rs",
    "disk_actions.rs",
    "screens/review_ops.rs",
    "screens/session_actions.rs",
    "screens/settings_panes.rs",
    "watch/ui_report.rs",
    "chrome.rs",
    // R3a: D10, D11 (the Inspector's jobs and its rewound state).
    "inspect/disk.rs",
    "inspect/rewind_view.rs",
    "netview/ports/inputs.rs",
];

fn mentions(line: &str, field: &str) -> bool {
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    line.match_indices(field)
        .any(|(at, _)| !line[at + field.len()..].chars().next().is_some_and(ident))
}

/// True for a code line that names a shown field without going through `rewind::`.
fn reads_shown_state(line: &str) -> bool {
    let code = line.trim_start();
    if code.starts_with("//") || line.contains("rewind::") {
        return false;
    }
    [".snapshot", ".sessions", "net.flows"]
        .iter()
        .any(|field| mentions(line, field))
}

#[test]
fn decision_sites_read_live_state_through_rewind() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut bad = Vec::new();
    for file in FILES {
        let text = std::fs::read_to_string(root.join(file)).expect("source file");
        for (at, line) in text.lines().enumerate() {
            if reads_shown_state(line) {
                bad.push(format!("{file}:{}: {}", at + 1, line.trim()));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "shown state read at a decision site:\n{}",
        bad.join("\n")
    );
}

#[test]
fn the_scanner_flags_direct_reads_and_passes_the_safe_forms() {
    assert!(reads_shown_state(
        "    let n = app.snapshot.as_ref().map(|s| s.processes.len());"
    ));
    assert!(reads_shown_state("        .snapshot"));
    assert!(reads_shown_state("    self.sessions.iter()"));
    assert!(reads_shown_state("let flows = &app.net.flows;"));
    assert!(!reads_shown_state(
        "    let live = crate::rewind::live(app).snapshot;"
    ));
    assert!(!reads_shown_state("    // reads app.snapshot on purpose"));
    assert!(!reads_shown_state("    let x = state.snapshot_taken;"));
}
