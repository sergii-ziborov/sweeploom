//! "Worth a look": the heaviest sessions and the things worth cleaning, as the
//! last block of the Overview. It takes the rest of the page height and scrolls
//! inside itself.

use std::cell::RefCell;

use eframe::egui::{self, RichText};
use egui_extras::Column;
use sweeploom_browser::BrowserPressure;
use sweeploom_core::{Recommendation, SessionId};

use super::super::session_lookup::ProcessIndex;
use super::super::{session_label, session_pressure};
use crate::app::SweepLoomApp;
use crate::format::format_bytes;
use crate::nav::{Dest, Nav};
use crate::theme;
use crate::widgets::{self, TABLE_ROW_TALL, fit};

const SWITCH: &str = "overview-list";

/// Where a row leads.
#[derive(Clone)]
pub(super) enum Go {
    Session(SessionId),
    Dest(Dest),
    /// Disk modal › Reclaim with this candidate selected.
    Reclaim(std::path::PathBuf),
}

struct Item {
    title: String,
    sub: String,
    size: String,
    /// Share of RAM in use for the meter; `None` draws no meter.
    share: Option<f32>,
    go: Go,
}

/// The card or cards that take the rest of the page.
pub(super) fn worth_a_look(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let hogs = session_pressure::heaviest(app);
    let note = session_pressure::heaviest_caption(app, &hogs);
    let heavy = heaviest(app, hogs, crate::widgets::logical_cores(ui.ctx()));
    let other = opportunities(app);
    let wide = ui.available_width() >= 900.0;
    let go = RefCell::new(None);
    fit::trailing(ui, 0.0, |ui, body| {
        let height = body + fit::TABLE_HEAD;
        if wide {
            fit::pair_fixed(
                ui,
                "overview-list",
                height,
                |ui| *go.borrow_mut() = card(ui, "Heaviest sessions", &note, &heavy, "list-heavy"),
                |ui| {
                    let picked = card(ui, "Opportunities", "", &other, "list-other");
                    if picked.is_some() {
                        *go.borrow_mut() = picked;
                    }
                },
            );
        } else {
            let id = ui.id().with(SWITCH);
            let size = egui::vec2(ui.available_width(), height);
            fit::card_fixed(ui, id, size, |ui| {
                *go.borrow_mut() = switched(ui, &heavy, &other)
            });
        }
    });
    if let Some(go) = go.into_inner() {
        follow(app, go);
    }
}

/// Open what a row leads to: the Inspector for a session, the Disk modal for a Cleanup row, a
/// screen for the rows that name one. `app.nav` changes only for the last.
pub(super) fn follow(app: &mut SweepLoomApp, go: Go) {
    match go {
        Go::Session(id) => {
            app.selected_session = Some(id);
            app.inspect.open(
                crate::inspect::Subject::Session(id),
                crate::inspect::InspectTab::Overview,
                None,
            );
        }
        Go::Dest(dest) => app.go(dest),
        Go::Reclaim(path) => app.vitals.open(
            crate::vitals::Vital::Disk,
            Some(crate::vitals::Tab::Reclaim),
            crate::vitals::Focus::Path(path),
            None,
            Nav::Overview,
        ),
    }
}

fn switched(ui: &mut egui::Ui, heavy: &[Item], other: &[Item]) -> Option<Go> {
    ui.spacing_mut().item_spacing.y = 0.0;
    let key = egui::Id::new(SWITCH);
    let mut shown = ui.data(|data| data.get_temp::<usize>(key)).unwrap_or(0);
    widgets::row(ui, 28.0, |ui| {
        ui.label(RichText::new("Worth a look").size(15.5).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            widgets::segmented(ui, &mut shown, &[(0, "Heaviest"), (1, "Opportunities")]);
        });
    });
    ui.data_mut(|data| data.insert_temp(key, shown));
    ui.add_space(theme::SM);
    if shown == 0 {
        table(ui, heavy, "list-heavy")
    } else {
        table(ui, other, "list-other")
    }
}

fn card(ui: &mut egui::Ui, title: &str, note: &str, items: &[Item], id: &str) -> Option<Go> {
    ui.spacing_mut().item_spacing.y = 0.0;
    widgets::row(ui, 28.0, |ui| {
        ui.label(RichText::new(title).size(15.5).strong());
        if !note.is_empty() {
            widgets::info_mark(ui, note);
        }
    });
    ui.add_space(theme::SM);
    table(ui, items, id)
}

fn table(ui: &mut egui::Ui, items: &[Item], id: &str) -> Option<Go> {
    if items.is_empty() {
        widgets::caption(ui, empty_text());
        return None;
    }
    // The rows run into the card's bottom padding, so a cut row reads as scroll.
    let height = (ui.available_height() + 10.0).max(0.0);
    ui.set_clip_rect(ui.clip_rect().expand2(egui::vec2(0.0, 10.0)));
    let meter = items.iter().any(|item| item.share.is_some());
    let mut picked = None;
    let mut table = widgets::table(ui, id)
        .min_scrolled_height(height)
        .max_scroll_height(height)
        .striped(false)
        .sense(egui::Sense::click())
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(Column::remainder().at_least(80.0).clip(true));
    if meter {
        table = table.column(Column::exact(110.0));
    }
    table.column(Column::exact(84.0)).body(|body| {
        body.rows(TABLE_ROW_TALL, items.len(), |mut row| {
            let Some(item) = items.get(row.index()) else {
                return;
            };
            row.col(|ui| {
                widgets::two_line(ui, RichText::new(&item.title).strong(), &item.sub);
            });
            if meter {
                row.col(|ui| {
                    if let Some(share) = item.share {
                        widgets::meter(ui, share, theme::series(ui, 0), 96.0, 6.0);
                    }
                });
            }
            row.col(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // Keeps the figure clear of the floating scrollbar.
                    ui.add_space(8.0);
                    ui.label(RichText::new(&item.size).strong());
                });
            });
            if row.response().clicked() {
                picked = Some(item.go.clone());
            }
        });
    });
    picked
}

fn empty_text() -> &'static str {
    if crate::edition::STORE {
        "Nothing to reclaim yet. Open Cleanup for Cargo target, node_modules and Xcode data in your granted folders."
    } else {
        "No idle sessions. Open Cleanup for Cargo target / node_modules, or Browser for process trees."
    }
}

fn heaviest(
    app: &SweepLoomApp,
    hogs: Vec<session_pressure::Hog>,
    logical_cores: usize,
) -> Vec<Item> {
    hogs.into_iter()
        .map(|hog| {
            let resources = app
                .sessions
                .iter()
                .find(|session| session.id == hog.id)
                .map(|session| {
                    let disk =
                        crate::screens::session_resources::disk_rate(session, app.sample_period)
                            .map_or_else(
                                || "Disk —".to_owned(),
                                |(read, write)| {
                                    format!(
                                        "Disk ↓ {}/s ↑ {}/s",
                                        format_bytes(read.max(0.0) as u64),
                                        format_bytes(write.max(0.0) as u64)
                                    )
                                },
                            );
                    format!(
                        "CPU {} · {disk}",
                        crate::format::cpu_percent_label(session.cpu_percent, logical_cores)
                    )
                })
                .unwrap_or_else(|| "CPU — · Disk —".to_owned());
            Item {
                sub: format!("{:.0}% RAM · {resources}", hog.share * 100.0),
                title: hog.title,
                size: format_bytes(hog.rss),
                share: Some(hog.share),
                go: Go::Session(hog.id),
            }
        })
        .collect()
}

fn opportunities(app: &SweepLoomApp) -> Vec<Item> {
    let processes = super::processes_of(app);
    let index = ProcessIndex::new(processes);
    let mut items: Vec<Item> = app
        .sessions
        .iter()
        .filter(|session| session.recommendation.recommendation != Recommendation::Keep)
        .take(6)
        .map(|session| Item {
            title: session_label::title(session, &index),
            sub: session.recommendation.recommendation.label().to_owned(),
            size: format_bytes(session.rss_bytes),
            share: None,
            go: Go::Session(session.id),
        })
        .collect();
    let pressure = BrowserPressure::from_live(&app.sessions, processes);
    if pressure.rss_bytes() > 0 && items.len() < 8 {
        items.push(Item {
            title: "Browser".to_owned(),
            sub: "open Browser — inspect process trees and helper roles".to_owned(),
            size: format_bytes(pressure.rss_bytes()),
            share: None,
            go: Go::Dest(Dest::Screen(Nav::Browser)),
        });
    }
    items.extend(app.review.iter().take(4).map(|row| Item {
        title: crate::format::row_caption(&row.title),
        sub: "open Cleanup".to_owned(),
        size: format_bytes(row.candidate.logical_bytes),
        share: None,
        go: Go::Reclaim(row.candidate.path.clone()),
    }));
    items
}
