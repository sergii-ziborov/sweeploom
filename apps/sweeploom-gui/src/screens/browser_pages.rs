//! Real open browser pages, read apart from the OS process table.
//!
//! Windows supplies tab titles through UI Automation. A fresh companion can add
//! an address and tab state only when its public title is an unambiguous match.

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{self, RichText};
use sweeploom_browser::{StoredCompanion, TabSnapshot};
use sweeploom_core::{BrowserPart, ProcessSnapshot, browser_identity};
use sweeploom_tabs::{OpenTab, Request, Titles};

use crate::app::SweepLoomApp;
use crate::{theme, widgets};

pub(super) fn title_request(processes: &[ProcessSnapshot]) -> Request {
    let mut request = Request::default();
    for process in processes {
        if browser_identity(process).is_some_and(|identity| identity.part == BrowserPart::Main) {
            request.window_pids.push(process.pid);
            request.tab_pids.push(process.pid);
        }
    }
    request.window_pids.sort_unstable();
    request.tab_pids.sort_unstable();
    request
}

pub(super) fn public_companion_tabs(snapshot: &StoredCompanion, now_ms: u64) -> Vec<&TabSnapshot> {
    if !snapshot.is_fresh(now_ms) {
        return Vec::new();
    }
    snapshot
        .tabs
        .tabs
        .iter()
        .filter(|tab| !tab.incognito && !tab.title.is_empty())
        .collect()
}

pub(super) fn companion_tab<'a>(
    title: &str,
    snapshot: Option<&'a StoredCompanion>,
    now_ms: u64,
) -> Option<&'a TabSnapshot> {
    let mut matches = snapshot
        .into_iter()
        .flat_map(|snapshot| public_companion_tabs(snapshot, now_ms))
        .filter(|tab| tab.title == title);
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

pub(super) fn draw(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let support = sweeploom_tabs::support();
    if support.windows {
        let request = app
            .snapshot
            .as_ref()
            .map_or_else(Request::default, |snapshot| {
                title_request(&snapshot.processes)
            });
        app.browser.titles.want(ui.ctx(), request);
        ui.ctx().request_repaint_after(crate::open_titles::REFRESH);
    }
    refresh_companion(app);
    let now_ms = unix_ms();
    let titles = app.browser.titles.latest().cloned().unwrap_or_default();
    let loading = app.browser.titles.loading();
    let companion = app.browser.companion.as_ref();
    let companion_error = app.browser.companion_error.as_deref();

    widgets::caption(
        ui,
        "Real tab titles from visible browser windows. Addresses and states come from a fresh companion snapshot; private pages stay hidden.",
    );
    ui.add_space(theme::SM);
    widgets::fit::trailing(ui, 0.0, |ui, _| {
        egui::ScrollArea::vertical()
            .id_salt("browser-open-pages")
            .auto_shrink([false, false])
            .max_height(ui.available_height())
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = theme::SM;
                body(
                    ui,
                    &titles,
                    companion,
                    companion_error,
                    now_ms,
                    loading,
                    support.tabs,
                );
            });
    });
}

fn refresh_companion(app: &mut SweepLoomApp) {
    let fresh = app
        .browser
        .companion_at
        .is_some_and(|at| at.elapsed() < crate::open_titles::REFRESH);
    if fresh {
        return;
    }
    match sweeploom_browser::load_snapshot(&app.locations.app_data) {
        Ok(snapshot) => {
            app.browser.companion = snapshot;
            app.browser.companion_error = None;
        }
        Err(error) => {
            app.browser.companion = None;
            app.browser.companion_error = Some(error.to_string());
        }
    }
    app.browser.companion_at = Some(std::time::Instant::now());
}

fn body(
    ui: &mut egui::Ui,
    titles: &Titles,
    companion: Option<&StoredCompanion>,
    companion_error: Option<&str>,
    now_ms: u64,
    loading: bool,
    tabs_supported: bool,
) {
    if titles.timed_out {
        widgets::caption(
            ui,
            "The browser did not answer in time. The last readable tabs are shown.",
        );
    }
    if !titles.tabs.is_empty() {
        desktop_tabs(ui, titles, companion, now_ms);
        ui.add_space(theme::XS);
        widgets::caption(
            ui,
            "Renderer processes are listed separately under Processes: Windows does not expose a reliable tab-to-renderer link.",
        );
        return;
    }
    let from_companion =
        companion.map_or_else(Vec::new, |snapshot| public_companion_tabs(snapshot, now_ms));
    if !from_companion.is_empty() {
        companion_tabs(ui, companion, from_companion);
        return;
    }
    if loading {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Reading open tabs…");
        });
        return;
    }
    if let Some(error) = companion_error {
        ui.label(
            RichText::new(format!("Could not read the companion snapshot: {error}"))
                .color(theme::muted(ui)),
        );
    }
    if titles.unreadable > 0 {
        widgets::caption(
            ui,
            "A visible browser window did not expose its tab strip. It may be busy or use an unsupported accessibility tree.",
        );
    } else if tabs_supported {
        widgets::caption(
            ui,
            "No readable tab strip was found. Browser windows may be minimized, private, or not open yet.",
        );
    } else {
        widgets::caption(ui, sweeploom_tabs::support().reason);
    }
    if companion.is_some() {
        widgets::caption(
            ui,
            "The companion snapshot is stale or has no public tabs. Reload the companion in the browser to refresh addresses and states.",
        );
    } else {
        widgets::caption(
            ui,
            "The optional SweepLoom companion adds page addresses, pinned, audible and sleeping states.",
        );
    }
}

fn desktop_tabs(
    ui: &mut egui::Ui,
    titles: &Titles,
    companion: Option<&StoredCompanion>,
    now_ms: u64,
) {
    let mut windows: Vec<usize> = Vec::new();
    for tab in &titles.tabs {
        if !windows.contains(&tab.window) {
            windows.push(tab.window);
        }
    }
    for (number, window) in windows.into_iter().enumerate() {
        let tabs: Vec<&OpenTab> = titles
            .tabs
            .iter()
            .filter(|tab| tab.window == window)
            .collect();
        window_heading(ui, format!("Window {} · {} tabs", number + 1, tabs.len()));
        for tab in tabs {
            let details = companion_tab(&tab.title, companion, now_ms);
            page_row(
                ui,
                &tab.title,
                details.map(|tab| tab.url.as_str()),
                tab.active,
                details,
            );
        }
    }
}

fn companion_tabs(ui: &mut egui::Ui, companion: Option<&StoredCompanion>, tabs: Vec<&TabSnapshot>) {
    widgets::caption(
        ui,
        "Showing the fresh companion snapshot because no desktop tab strip is readable.",
    );
    let mut windows: BTreeMap<i64, Vec<&TabSnapshot>> = BTreeMap::new();
    for tab in tabs {
        windows.entry(tab.window_id).or_default().push(tab);
    }
    for (window_id, tabs) in windows {
        window_heading(
            ui,
            format!("Browser window {window_id} · {} tabs", tabs.len()),
        );
        for tab in tabs {
            let active =
                companion.is_some_and(|snapshot| snapshot.tabs.active_tab_id == Some(tab.tab_id));
            page_row(ui, &tab.title, Some(&tab.url), active, Some(tab));
        }
    }
}

fn window_heading(ui: &mut egui::Ui, text: String) {
    ui.add_space(theme::XS);
    ui.label(RichText::new(text).strong());
}

fn page_row(
    ui: &mut egui::Ui,
    title: &str,
    url: Option<&str>,
    active: bool,
    details: Option<&TabSnapshot>,
) {
    egui::Frame::new()
        .fill(theme::card_fill(ui))
        .stroke(theme::card_stroke(ui))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_SM))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_top(|ui| {
                let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                let color = if active {
                    theme::accent()
                } else {
                    theme::muted(ui).gamma_multiply(0.45)
                };
                ui.painter().circle_filled(dot.center(), 4.0, color);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = theme::XS;
                    let text = if active {
                        RichText::new(title).strong()
                    } else {
                        RichText::new(title)
                    };
                    ui.add(egui::Label::new(text).truncate().selectable(false))
                        .on_hover_text(title);
                    if let Some(url) = url.filter(|url| !url.is_empty()) {
                        ui.add(
                            egui::Label::new(RichText::new(url).size(12.0).color(theme::muted(ui)))
                                .truncate()
                                .selectable(false),
                        )
                        .on_hover_text(url);
                    }
                    if let Some(details) = details {
                        let states = state_labels(details);
                        if !states.is_empty() {
                            ui.label(
                                RichText::new(states.join(" · "))
                                    .size(11.5)
                                    .color(theme::accent_soft()),
                            );
                        }
                    }
                });
            });
        });
}

fn state_labels(tab: &TabSnapshot) -> Vec<&'static str> {
    let mut states = Vec::new();
    if tab.pinned {
        states.push("Pinned");
    }
    if tab.audible {
        states.push("Audible");
    }
    if tab.discarded {
        states.push("Sleeping");
    }
    states
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}
