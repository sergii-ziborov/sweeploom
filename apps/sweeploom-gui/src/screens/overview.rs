//! Overview: KPI tiles, CPU cores, memory and disk, and what is worth a look.
//!
//! The page never scrolls. Every block has a fixed height per tier
//! (`widgets::fit`), and the last block, the list, takes what is left.

use eframe::egui;

use crate::app::SweepLoomApp;
use crate::nav::{Dest, Nav};
use crate::theme;
use crate::vitals::{Focus, Tab, Vital};
use crate::widgets::fit::{self, Tier};

#[path = "overview_board.rs"]
mod board;
#[cfg(test)]
#[path = "overview_click_tests.rs"]
mod click_tests;
#[path = "overview_cores.rs"]
mod cores;
#[path = "overview_disk.rs"]
mod disk_card;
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
        Tier::Compact => 106.0,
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
    let history = crate::rewind::core_history(app, ui.ctx());
    let (cards, picks): (Vec<_>, Vec<_>) = tiles::overview_cards(app, &history).into_iter().unzip();
    // metric_row (frozen M0) has no caller since tiles open modals; keep it referenced.
    let _ = fit::metric_row;
    if let Some(index) = fit::metric_row_pick(ui, &cards, tile_height(tier)) {
        apply(app, picks[index].clone());
    }
    ui.add_space(gap);
    if let Some(pick) = cores::card(ui, &history, tier) {
        apply(app, pick);
    }
    ui.add_space(gap);
    fit_cards::memory_disk(app, ui, tier);
    ui.add_space(gap);
    list::worth_a_look(app, ui);
}

/// What a click on the Overview opens. `app.nav` never changes for a `Vital`.
#[derive(Clone, Debug)]
pub(super) enum Pick {
    /// A metric modal, its tab and what it highlights.
    Vital(Vital, Option<Tab>, Focus),
    /// A screen the element names (Browser, Cleanup, Settings).
    Dest(Dest),
}

/// Open what `pick` names.
pub(super) fn apply(app: &mut SweepLoomApp, pick: Pick) {
    match pick {
        Pick::Vital(vital, tab, focus) => app.vitals.open(vital, tab, focus, None, Nav::Overview),
        Pick::Dest(dest) => app.go(dest),
    }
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
