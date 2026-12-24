//! Source check: a page-level scroll area fails the build. `ScrollArea::` may
//! appear only in the files below, each of which is a trailing block, a
//! confirmation modal, a separate viewport, a height-capped block inside one
//! of those (`watch/ui_origin.rs`: command lines) or the page fallback.

use std::path::{Path, PathBuf};

/// Files allowed to name a scroll area, relative to `src`.
const ALLOWED: &[&str] = &[
    "widgets_fit.rs",
    "widgets_fixed.rs",
    "inspect/body.rs",
    "inspect/disk_rows.rs",
    "netview/flows_view.rs",
    "netview/node_modal.rs",
    "netview/ports/stop_dialog.rs",
    "screens/advisories_detail.rs",
    "screens/advisories_report.rs",
    "screens/advisories_rows.rs",
    "screens/explorer_summary.rs",
    "screens/session_members.rs",
    "screens/session_tabs.rs",
    "screens/browser_pages.rs",
    // Detail windows own their scrolling; the inventory page itself never scrolls.
    "screens/startup_detail.rs",
    "screens/service_detail.rs",
    "watch/ui_detail.rs",
    "watch/ui_list.rs",
    "watch/ui_origin.rs",
    "watch/ui_rules_table.rs",
    "disks/drives.rs",
    "disks/health_view.rs",
    "disks/space_list.rs",
    "cleanup_jobs.rs",
    "disk_dialog.rs",
    "drives/scroll.rs",
    "quick_fill_ui.rs",
    "screens/vault_scroll.rs",
    "layout_tests_scroll.rs",
];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn only_the_listed_files_name_a_scroll_area() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    let needle = ["Scroll", "Area::"].concat();
    let mut stray = Vec::new();
    for file in files {
        let rel = file
            .strip_prefix(&src)
            .map(|path| path.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        if text.contains(&needle) && !ALLOWED.contains(&rel.as_str()) {
            stray.push(rel);
        }
    }
    assert!(stray.is_empty(), "page-level scroll areas: {stray:?}");
}
