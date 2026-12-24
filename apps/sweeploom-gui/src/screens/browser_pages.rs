//! Visible browser windows and pages.
//!
//! Only main browser processes own windows and tab strips. Neither kind of
//! title is attributed to a renderer or another helper process.

use std::collections::{HashMap, HashSet};

use eframe::egui::{self, RichText};
use egui_extras::Column;
use sweeploom_core::{BrowserPart, ProcessKey, ProcessSnapshot, browser_identity};
use sweeploom_tabs::{OpenTab, Request, Titles};

use super::browser_state::PageKey;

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

#[derive(Debug, PartialEq, Eq)]
pub(super) struct WindowPages {
    pid: u32,
    window: usize,
    pub(super) window_title: String,
    pub(super) pages: Vec<OpenTab>,
}

pub(super) fn visible_pages(titles: &Titles) -> Vec<WindowPages> {
    let mut groups: Vec<WindowPages> = Vec::new();
    for page in &titles.tabs {
        let index = if let Some(index) = groups
            .iter()
            .position(|group| group.pid == page.pid && group.window == page.window)
        {
            index
        } else {
            let window_title = titles
                .windows
                .get(page.window)
                .filter(|window| window.pid == page.pid && !window.private)
                .map(|window| window.title.clone())
                .unwrap_or_else(|| format!("Browser window {}", page.window + 1));
            groups.push(WindowPages {
                pid: page.pid,
                window: page.window,
                window_title,
                pages: Vec::new(),
            });
            groups.len() - 1
        };
        groups[index].pages.push(page.clone());
    }
    groups.sort_by_key(|group| (group.pid, group.window));
    groups
}

#[derive(Clone, Debug)]
pub(super) enum PageRow {
    Window {
        pid: u32,
        window: usize,
        title: String,
        count: usize,
    },
    Page {
        key: PageKey,
        title: String,
        active: bool,
    },
}

pub(super) fn page_rows(groups: &[WindowPages], collapsed: &HashSet<(u32, usize)>) -> Vec<PageRow> {
    let mut out = Vec::new();
    for group in groups {
        out.push(PageRow::Window {
            pid: group.pid,
            window: group.window,
            title: group.window_title.clone(),
            count: group.pages.len(),
        });
        if collapsed.contains(&(group.pid, group.window)) {
            continue;
        }
        for (ordinal, page) in group.pages.iter().enumerate() {
            out.push(PageRow::Page {
                key: PageKey {
                    pid: group.pid,
                    window: group.window,
                    ordinal,
                },
                title: page.title.clone(),
                active: page.active,
            });
        }
    }
    out
}

enum PageAction {
    Toggle(u32, usize),
    Open(PageKey, egui::Id),
}

pub(super) fn draw(app: &mut crate::app::SweepLoomApp, ui: &mut egui::Ui) {
    let latest = app.browser.titles.latest().cloned();
    let groups = latest.as_ref().map_or_else(Vec::new, visible_pages);
    let collapsed = app.browser.collapsed_pages.clone();
    let rows = page_rows(&groups, &collapsed);
    let selected = app.browser.selected_page;
    let process_keys: HashMap<u32, ProcessKey> = app
        .snapshot
        .as_ref()
        .map(|snapshot| {
            snapshot
                .processes
                .iter()
                .map(|process| (process.pid, process.key))
                .collect()
        })
        .unwrap_or_default();

    let caption = match &latest {
        None => "Reading visible browser windows and pages…".to_owned(),
        Some(_) if groups.is_empty() => {
            "No readable page titles in the latest sample. Processes remain available on the next tab."
                .to_owned()
        }
        Some(titles) if titles.timed_out => {
            "The latest read timed out; showing the last available page titles.".to_owned()
        }
        Some(titles) if titles.unreadable > 0 => format!(
            "{} browser window(s) did not expose readable page titles. Select a page to inspect its browser process.",
            titles.unreadable
        ),
        Some(_) => {
            "Select a page to inspect its owning browser process. Window titles are not treated as URLs."
                .to_owned()
        }
    };
    crate::widgets::caption(ui, caption);

    let mut action = None;
    crate::widgets::fit::trailing(ui, 0.0, |ui, height| {
        crate::widgets::table(ui, "browser-pages-grid")
            .striped(true)
            .sense(egui::Sense::click())
            .min_scrolled_height(height)
            .max_scroll_height(height)
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::remainder().at_least(280.0).clip(true))
            .header(30.0, |mut header| {
                header.col(|ui| {
                    ui.strong("Window / page");
                });
            })
            .body(|body| {
                body.rows(36.0, rows.len(), |mut row| {
                    let Some(item) = rows.get(row.index()) else {
                        return;
                    };
                    fill_row(
                        &mut row,
                        item,
                        &collapsed,
                        selected,
                        &process_keys,
                        &mut action,
                    );
                });
            });
    });

    match action {
        Some(PageAction::Toggle(pid, window)) => {
            if !app.browser.collapsed_pages.remove(&(pid, window)) {
                app.browser.collapsed_pages.insert((pid, window));
            }
        }
        Some(PageAction::Open(page, focus)) => {
            app.browser.selected_page = Some(page);
            if let Some(key) = process_keys.get(&page.pid).copied() {
                app.inspect.open(
                    crate::inspect::Subject::Process(key),
                    crate::inspect::InspectTab::Overview,
                    Some(focus),
                );
            }
        }
        None => {}
    }
}

fn fill_row(
    row: &mut egui_extras::TableRow<'_, '_>,
    item: &PageRow,
    collapsed: &HashSet<(u32, usize)>,
    selected: Option<PageKey>,
    process_keys: &HashMap<u32, ProcessKey>,
    action: &mut Option<PageAction>,
) {
    if let PageRow::Page { key, .. } = item {
        row.set_selected(selected == Some(*key));
    }
    row.col(|ui| match item {
        PageRow::Window {
            pid,
            window,
            title,
            count,
        } => {
            ui.horizontal(|ui| {
                let open = !collapsed.contains(&(*pid, *window));
                ui.label(
                    RichText::new(if open { "▾" } else { "▸" })
                        .strong()
                        .color(crate::theme::accent_soft()),
                );
                ui.add(egui::Label::new(RichText::new(title).strong()).truncate())
                    .on_hover_text(title);
                ui.label(
                    RichText::new(format!("PID {pid} · {count} page(s)"))
                        .small()
                        .color(crate::theme::muted(ui)),
                );
            });
        }
        PageRow::Page { title, active, .. } => {
            ui.horizontal(|ui| {
                ui.add_space(20.0);
                ui.label(
                    RichText::new(if *active { "●" } else { "○" })
                        .color(crate::theme::accent_soft()),
                )
                .on_hover_text(if *active {
                    "Active page"
                } else {
                    "Visible page"
                });
                let text = if *active {
                    RichText::new(title).strong()
                } else {
                    RichText::new(title)
                };
                ui.add(egui::Label::new(text).truncate())
                    .on_hover_text(title);
            });
        }
    });
    let response = super::browser_interactions::finish_row(row.response());
    match item {
        PageRow::Window {
            pid, window, title, ..
        } => {
            let response =
                response.on_hover_text(format!("{title}\nExpand or collapse this window"));
            if response.clicked() {
                *action = Some(PageAction::Toggle(*pid, *window));
            }
        }
        PageRow::Page { key, title, .. } => {
            let hint = if process_keys.contains_key(&key.pid) {
                format!("{title}\nOpen the owning browser process")
            } else {
                format!("{title}\nThe owning process is absent from the latest sample")
            };
            let response = response.on_hover_text(hint);
            if response.clicked() {
                *action = Some(PageAction::Open(*key, response.id));
            }
        }
    }
}
