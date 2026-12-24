//! Visible browser window and tab titles used by the process screen.
//!
//! Only main browser processes own windows and tab strips. Neither kind of
//! title is attributed to a renderer or another helper process.

use eframe::egui::{self, RichText};
use sweeploom_core::{BrowserPart, ProcessSnapshot, browser_identity};
use sweeploom_tabs::{OpenTab, Request, Titles};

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
    groups
}

pub(super) fn draw_pages(ui: &mut egui::Ui, titles: Option<&Titles>) {
    let Some(titles) = titles else {
        return;
    };
    let groups = visible_pages(titles);
    let count: usize = groups.iter().map(|group| group.pages.len()).sum();
    egui::CollapsingHeader::new(format!("Visible pages · {count}"))
        .id_salt("browser-visible-pages")
        .default_open(true)
        .show(ui, |ui| {
            if groups.is_empty() {
                ui.small("No readable page titles in the latest sample.");
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("browser-visible-page-list")
                    .max_height(176.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for group in &groups {
                            ui.add(
                                egui::Label::new(RichText::new(&group.window_title).strong())
                                    .truncate(),
                            )
                            .on_hover_text(&group.window_title);
                            ui.indent(("browser-page-window", group.pid, group.window), |ui| {
                                for page in &group.pages {
                                    ui.horizontal(|ui| {
                                        let marker = if page.active { "●" } else { "○" };
                                        ui.label(
                                            RichText::new(marker)
                                                .color(crate::theme::accent_soft()),
                                        )
                                        .on_hover_text(
                                            if page.active {
                                                "Active page"
                                            } else {
                                                "Visible page"
                                            },
                                        );
                                        ui.add(egui::Label::new(&page.title).truncate())
                                            .on_hover_text(&page.title);
                                    });
                                }
                            });
                        }
                    });
            }
            if titles.timed_out {
                ui.small("The latest read timed out; showing the last available page titles.");
            } else if titles.unreadable > 0 {
                ui.small(format!(
                    "{} browser window(s) did not expose readable page titles.",
                    titles.unreadable
                ));
            }
        });
    ui.add_space(6.0);
}
