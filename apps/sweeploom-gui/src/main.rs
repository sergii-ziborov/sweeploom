//! SweepLoom desktop UI.

mod app;
mod app_go;
mod app_hwnd;
mod app_inputs;
mod app_metrics;
mod app_tray;
mod app_tray_parts;
mod app_window_fit;
mod autostart;
mod brand;
mod chrome;
mod crash_log;
mod disk_actions;
mod disk_history;
mod disks;
mod drives;
mod edition;
#[cfg(test)]
mod explorer_review_tests;
mod file_icon;
mod folder_access;
mod folder_access_ui;
mod format;
mod icon_path;
mod icons;
#[cfg(feature = "mas")]
mod iconset;
mod inspect;
mod inventory;
mod keyd;
mod live;
mod mark;
mod metrics_gate;
mod native_cleanup;
mod nav;
mod netview;
mod node_versions;
mod open_titles;
mod os_words;
mod path_exists;
mod platform;
mod prefs;
mod prefs_rewind;
mod prefs_vault;
mod project_sizes;
mod quick_fill;
mod quick_fill_flow;
mod quick_fill_hotkey;
mod quick_fill_job;
mod quick_fill_match;
mod quick_fill_ui;
mod review_extra;
mod rewind;
mod scan_history;
mod scan_job;
#[cfg(test)]
mod scan_trigger_tests;
mod screens;
mod sort;
mod theme;
mod top_tabs;
mod tray;
mod tray_panel;
mod vitals;
mod volumes_live;
mod watch;
mod widgets;

use eframe::egui;

fn main() -> eframe::Result<()> {
    // The elevated disk helper is this same executable: it must run before anything else.
    if let Some(code) = sweeploom_disks::helper::run_from_args(std::env::args_os()) {
        std::process::exit(code);
    }
    sweeploom_vault::set_default_seal(quick_fill_job::seal());
    #[cfg(feature = "mas")]
    if let Some(dir) = iconset_dir() {
        if let Err(error) = iconset::write(&dir) {
            eprintln!("iconset: {error}");
            std::process::exit(1);
        }
        return Ok(());
    }
    crash_log::install();
    // The control pipe for MCP vault approvals: this process is the only place they are decided.
    keyd::start();
    let start_hidden = std::env::args().any(|item| item == "--tray");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([880.0, 600.0])
            .with_resizable(true)
            .with_title("SweepLoom")
            // Keep native window controls and hit testing where the system draws the frame.
            .with_decorations(!chrome::window::CUSTOM_FRAME)
            .with_icon(window_icon())
            .with_visible(!start_hidden),
        window_builder: Some(Box::new(restore_viewport)),
        persist_window: true,
        ..Default::default()
    };
    eframe::run_native(
        "SweepLoom",
        options,
        Box::new(move |cc| Ok(Box::new(app::SweepLoomApp::new(cc, start_hidden)))),
    )
}

fn restore_viewport(mut builder: egui::ViewportBuilder) -> egui::ViewportBuilder {
    if let Some(size) = builder.inner_size {
        builder.inner_size = Some(egui::vec2(size.x.max(880.0), size.y.max(600.0)));
    }
    builder
}

fn window_icon() -> egui::IconData {
    let (rgba, width, height) = mark::rgba(32);
    egui::IconData {
        rgba,
        width,
        height,
    }
}

/// Packaging hook: `--write-iconset DIR` renders the app icon and exits.
#[cfg(feature = "mas")]
fn iconset_dir() -> Option<std::path::PathBuf> {
    let mut args = std::env::args_os().skip(1);
    (args.next()? == "--write-iconset").then(|| args.next().map(Into::into))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restored_viewport_enforces_the_minimum_window_size() {
        let builder = egui::ViewportBuilder::default().with_inner_size([80.0, 80.0]);

        let restored = restore_viewport(builder);

        assert_eq!(restored.inner_size, Some(egui::vec2(880.0, 600.0)));
    }

    #[test]
    fn restored_viewport_preserves_a_larger_window_size() {
        let builder = egui::ViewportBuilder::default().with_inner_size([1440.0, 900.0]);

        let restored = restore_viewport(builder);

        assert_eq!(restored.inner_size, Some(egui::vec2(1440.0, 900.0)));
    }
}
