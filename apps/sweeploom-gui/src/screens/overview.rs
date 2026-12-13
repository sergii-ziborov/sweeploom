//! Overview: KPI tiles, CPU cores, memory and disk, and what is worth a look.
//!
//! The page never scrolls. Every block has a fixed height per tier
//! (`widgets::fit`), and the last block, the list, takes what is left.

use eframe::egui;

use crate::app::SweepLoomApp;
use crate::theme;
use crate::widgets::fit::{self, Tier};

#[path = "overview_board.rs"]
mod board;
#[path = "overview_cores.rs"]
mod cores;
#[path = "overview_fit.rs"]
mod fit_cards;
#[path = "overview_list.rs"]
mod list;
#[path = "overview_tiles.rs"]
mod tiles;

/// Height of the metric tiles per tier.
fn tile_height(tier: Tier) -> f32 {
    match tier {
        Tier::Roomy => 120.0,
        Tier::Compact => 96.0,
        Tier::Tight => 76.0,
    }
}

pub fn ui_overview(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let tier = fit::page_tier(ui.ctx());
    let gap = if tier == Tier::Roomy {
        theme::MD
    } else {
        theme::SM
    };
    // Blocks are separated by explicit gaps, not by the theme's 8 px spacing.
    ui.spacing_mut().item_spacing.y = 0.0;
    crate::folder_access_ui::onboarding(app, ui);
    // The cores card follows the moment shown: from the recorded series while rewound.
    let history = crate::rewind::core_history(app, ui.ctx());
    let cards = tiles::overview_cards(app, &history);
    if let Some(dest) = fit::metric_row(ui, &cards, tile_height(tier)) {
        app.go(dest);
    }
    ui.add_space(gap);
    cores::card(ui, &history, tier);
    ui.add_space(gap);
    fit_cards::memory_disk(app, ui, tier);
    ui.add_space(gap);
    list::worth_a_look(app, ui);
}

pub(super) fn processes_of(app: &SweepLoomApp) -> &[sweeploom_core::ProcessSnapshot] {
    app.snapshot
        .as_ref()
        .map(|item| item.processes.as_slice())
        .unwrap_or(&[])
}

#[cfg(test)]
#[path = "rewind_views_tests.rs"]
mod rewind_views_tests;
