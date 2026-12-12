//! Layout tab: the physical cluster map. Owner: D3.
//!
//! One cell is a slice of the volume's clusters, cluster 0 at the top left. The base layer is
//! how full each slice is (needs the admin bitmap); the files the map job placed are laid over
//! it in their class colors, and files in many fragments are outlined (hard disks only).

use eframe::egui::{self, Align, Id, Layout, RichText, vec2};
use sweeploom_disks::{Media, Platform};

use crate::app::SweepLoomApp;
use crate::disks::view_state::acts::{self, Act};
use crate::disks::view_state::{self, VolRef};
use crate::theme;
use crate::widgets;
use crate::widgets::fit::{self, Tier};

#[path = "layout_map.rs"]
mod card;
#[path = "layout_cells.rs"]
pub(in crate::disks) mod cells;
#[path = "layout_detail.rs"]
mod detail;

pub(in crate::disks) use cells::Overlays;

pub(super) fn ui(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    auto_map(app, ui.ctx());
    let mut overlays = app.disks.ui.overlays;
    let mut acts = Vec::new();
    draw(app, ui, &mut overlays, &mut acts);
    app.disks.ui.overlays = overlays;
    acts::apply(app, ui.ctx(), acts);
}

/// The first time the tab opens on a scanned volume, place its files.
fn auto_map(app: &mut SweepLoomApp, ctx: &egui::Context) {
    let Some(snapshot) = app.disks.data.snapshot() else {
        return;
    };
    let Some(found) = view_state::pick(snapshot, app.disks.volume.as_ref()) else {
        return;
    };
    if app.disks.ui.mapped.as_ref() == Some(&found.volume.id) || app.disks.data.job().is_some() {
        return;
    }
    let scanned = view_state::root_of(found.volume).is_some_and(|root| {
        app.inventory
            .as_ref()
            .is_some_and(|report| view_state::same_root(&report.root, &root))
    });
    if scanned {
        acts::apply(app, ctx, vec![Act::MapFiles]);
    }
}

fn is_hdd(found: &VolRef<'_>) -> bool {
    found.disk.media == Media::Hdd || found.disk.seek_penalty == Some(true)
}

fn draw(app: &SweepLoomApp, ui: &mut egui::Ui, on: &mut Overlays, acts: &mut Vec<Act>) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let tier = fit::page_tier(ui.ctx());
    let Some(snapshot) = app.disks.data.snapshot() else {
        widgets::caption(ui, "Reading disks\u{2026}");
        return;
    };
    let Some(found) = view_state::pick(snapshot, app.disks.volume.as_ref()) else {
        widgets::caption(ui, "No volumes to map.");
        return;
    };
    let hdd = is_hdd(&found);
    let note = caption_for(ui.ctx(), app, &found, hdd);
    toolbar(ui, app, &found, tier, hdd, (&note, on), acts);
    if tier != Tier::Tight {
        widgets::row(ui, 20.0, |ui| {
            let label = egui::Label::new(RichText::new(&note).size(12.5).color(theme::muted(ui)));
            ui.add(label.truncate()).on_hover_text(&note);
        });
    }
    ui.add_space(theme::SM);
    let map = app.disks.data.map(&found.volume.id);
    let reserve = detail::HEIGHT + theme::SM;
    let shown = fit::trailing(ui, reserve, |ui, _| {
        card::map_card(ui, app, &found, map, (on, tier), acts)
    });
    ui.add_space(theme::SM);
    let Some((map, drawn)) = map.zip(shown) else {
        let size = vec2(ui.available_width(), detail::HEIGHT);
        view_state::fixed_card(ui, size, |ui| {
            widgets::caption(ui, "Place files to see what sits where.");
        });
        return;
    };
    let strip = detail::Strip {
        map,
        cache: &drawn.cache,
        cells: drawn.cells,
        active: drawn.hover.or(app.disks.ui.cell),
        hdd,
    };
    let file = detail::show(ui, &strip, acts);
    ui.ctx()
        .data_mut(|data| data.insert_temp(Id::new("disks-layout-pulse"), file));
}

/// The one line under the toolbar; the same words are the tooltip.
fn caption_for(ctx: &egui::Context, app: &SweepLoomApp, found: &VolRef<'_>, hdd: bool) -> String {
    let v = found.volume;
    let mut text = format!(
        "{} \u{b7} {} \u{b7} {} clusters",
        view_state::short_name(v),
        v.fs_name,
        crate::format::format_bytes(u64::from(v.cluster))
    );
    let bytes = ctx.data(|data| data.get_temp::<u64>(Id::new("disks-layout-cell-bytes")));
    if let Some(bytes) = bytes.filter(|_| app.disks.data.map(&v.id).is_some()) {
        let size = crate::format::format_bytes(bytes);
        text.push_str(&format!(" \u{b7} 1 cell = {size}"));
    }
    if hdd {
        text.push_str(" \u{b7} HDD: fragmentation slows reads here");
    } else {
        let trim = if found.disk.trim == Some(false) {
            "TRIM off"
        } else {
            "TRIM on"
        };
        text.push_str(&format!(
            " \u{b7} SSD: fragmentation does not slow an SSD down; Windows trims it instead ({trim}). \
             Cells show the file system's cluster order, not the flash chips."
        ));
    }
    text
}

fn toolbar(
    ui: &mut egui::Ui,
    app: &SweepLoomApp,
    found: &VolRef<'_>,
    tier: Tier,
    hdd: bool,
    (note, on): (&str, &mut Overlays),
    acts: &mut Vec<Act>,
) {
    let Some(snapshot) = app.disks.data.snapshot() else {
        return;
    };
    let all = view_state::volumes(snapshot);
    let names: Vec<String> = all
        .iter()
        .map(|v| view_state::short_name(v.volume))
        .collect();
    let mut at = all
        .iter()
        .position(|v| v.volume.id == found.volume.id)
        .unwrap_or(0);
    let wide = ui.available_width() >= 760.0;
    widgets::row(ui, 32.0, |ui| {
        let options: Vec<(usize, &str)> = names.iter().map(String::as_str).enumerate().collect();
        if widgets::segmented(ui, &mut at, &options) {
            acts.push(Act::PickVolume(all[at].volume.id.clone()));
        }
        if tier == Tier::Tight {
            widgets::info_mark(ui, note);
        }
        if wide {
            ui.label(RichText::new("Show:").color(theme::muted(ui)));
        }
        toggles(ui, on, hdd);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if wide && !snapshot.elevated && snapshot.host.platform == Platform::Windows {
                analyze_button(ui, found, acts);
            }
            map_button(ui, app, acts);
        });
    });
}

fn toggles(ui: &mut egui::Ui, on: &mut Overlays, hdd: bool) {
    let chip = |ui: &mut egui::Ui, label: &str, flag: &mut bool| {
        let button = egui::Button::new(RichText::new(label).size(12.5)).selected(*flag);
        if widgets::pointer(ui.add(button)).clicked() {
            *flag = !*flag;
        }
    };
    chip(ui, "Used", &mut on.used);
    chip(ui, "Easy", &mut on.easy);
    chip(ui, "Review", &mut on.review);
    if hdd {
        chip(ui, "Fragmented", &mut on.frag);
    }
}

fn analyze_button(ui: &mut egui::Ui, found: &VolRef<'_>, acts: &mut Vec<Act>) {
    if widgets::button(ui, "Analyze as admin", true).clicked() {
        acts.push(Act::Analyze(found.disk.id.clone()));
    }
}

/// Map files, or Stop while the job runs, with its progress.
fn map_button(ui: &mut egui::Ui, app: &SweepLoomApp, acts: &mut Vec<Act>) {
    match app.disks.data.job() {
        Some(job) => {
            if job.cancellable && widgets::button(ui, "Stop", true).clicked() {
                acts.push(Act::StopMap);
            }
            widgets::caption(ui, format!("{} {}/{}", job.label, job.done, job.total));
        }
        None => {
            if widgets::button(ui, "Map files", true).clicked() {
                acts.push(Act::MapFiles);
            }
        }
    }
}
