//! Space map tab: treemap of a volume colored Easy, Review and Keep. Owner: D3.
//!
//! The data is the Explorer scan (`app.inventory`). When its root is the volume root the map
//! uses it; otherwise the page offers to scan the volume with the same job Cleanup uses.
//! Deleting is not done here: "Open Cleanup" keeps one deletion path with its own live checks.

use eframe::egui::{self, Align, Key, Layout, Modifiers, RichText};

use crate::app::SweepLoomApp;
use crate::disks::dialog_open;
use crate::disks::view_state::acts::{self, Act};
use crate::disks::view_state::{self, VolRef, hints, same_root};
use crate::theme;
use crate::widgets::{self, fit};

#[path = "space_body.rs"]
mod body;
#[path = "space_list.rs"]
mod list;
#[path = "space_summary.rs"]
mod summary;
#[path = "space_tree.rs"]
pub(in crate::disks) mod tree;
#[path = "treemap.rs"]
pub(in crate::disks) mod treemap;

/// The classified scan of the picked volume and what it was built from.
pub(in crate::disks) struct TreeCache {
    key: (sweeploom_disks::VolumeId, Option<u64>, u64, u64),
    /// Counts up every rebuild, so tile layouts know when to start over.
    pub stamp: u64,
    pub tree: tree::SpaceTree,
}

pub(super) fn ui(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    let now = ui.ctx().input(|input| input.time);
    hints::ensure(app, now);
    ensure_tree(app);
    let mut acts = Vec::new();
    draw(app, ui, &mut acts);
    keys(app, ui.ctx(), &mut acts);
    acts::apply(app, ui.ctx(), acts);
}

/// Build the classified scan when the scan, the hints or the volume changed; drop it when the
/// scan is of another folder.
fn ensure_tree(app: &mut SweepLoomApp) {
    let found = app.disks.data.snapshot().and_then(|snapshot| {
        let found = view_state::pick(snapshot, app.disks.volume.as_ref())?;
        Some((found.volume.id.clone(), view_state::root_of(found.volume)?))
    });
    let report = found
        .as_ref()
        .and_then(|(_, root)| app.inventory.as_ref().filter(|r| same_root(&r.root, root)));
    let (Some((id, root)), Some(report)) = (found.as_ref(), report) else {
        app.disks.ui.tree = None;
        app.disks.ui.easy_bytes = None;
        return;
    };
    let stamp = app.disks.ui.hints.as_ref().map_or(0, |cache| cache.stamp);
    let key = (id.clone(), app.inventory_at, report.entries, stamp);
    if app
        .disks
        .ui
        .tree
        .as_ref()
        .is_some_and(|cache| cache.key == key)
    {
        return;
    }
    let hints = app.disks.ui.hints.as_ref().map(|cache| cache.hints.clone());
    let ctx = hints::context(app, root);
    let tree = tree::build(report, &hints.unwrap_or_default(), &ctx);
    let next = app
        .disks
        .ui
        .tree
        .as_ref()
        .map_or(1, |cache| cache.stamp + 1);
    app.disks.ui.easy_bytes = Some(tree.totals.easy);
    app.disks.ui.tree = Some(TreeCache {
        key,
        stamp: next,
        tree,
    });
}

fn draw(app: &SweepLoomApp, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
    let tier = fit::page_tier(ui.ctx());
    let Some(snapshot) = app.disks.data.snapshot() else {
        widgets::caption(ui, "Reading disks\u{2026}");
        return;
    };
    let Some(found) = view_state::pick(snapshot, app.disks.volume.as_ref()) else {
        widgets::caption(ui, "No volumes to map.");
        return;
    };
    let cache = app.disks.ui.tree.as_ref();
    toolbar(ui, app, &found, cache, acts);
    ui.add_space(theme::SM);
    let Some(cache) = cache else {
        body::empty(ui, app, &found, acts);
        return;
    };
    summary::card(ui, app, cache, &found, tier, acts);
    ui.add_space(theme::SM);
    body::show(ui, app, cache, tier, acts);
}

fn toolbar(
    ui: &mut egui::Ui,
    app: &SweepLoomApp,
    found: &VolRef<'_>,
    cache: Option<&TreeCache>,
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
    let wide = ui.available_width() >= body::WIDE;
    widgets::row(ui, 32.0, |ui| {
        let options: Vec<(usize, &str)> = names.iter().map(String::as_str).enumerate().collect();
        if widgets::segmented(ui, &mut at, &options) {
            acts.push(Act::PickVolume(all[at].volume.id.clone()));
        }
        if let Some(cache) = cache {
            crumbs(ui, app, found, cache, acts);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            scan_controls(ui, app, found, wide, acts);
            if !wide && cache.is_some() {
                let mut list = body::list_pane(ui.ctx());
                if widgets::segmented(ui, &mut list, &[(false, "Map"), (true, "Easy list")]) {
                    body::set_pane(ui.ctx(), list);
                }
            }
        });
    });
}

/// `C: › Users › me`: each part is a link back up.
fn crumbs(
    ui: &mut egui::Ui,
    app: &SweepLoomApp,
    found: &VolRef<'_>,
    cache: &TreeCache,
    acts: &mut Vec<Act>,
) {
    let Some(zoom) = app.disks.ui.zoom.as_deref() else {
        return;
    };
    let chain = tree::chain(&cache.tree.root, zoom);
    let last = chain.len() - 1;
    for (index, node) in chain.iter().enumerate() {
        ui.label(RichText::new("\u{203a}").color(theme::muted(ui)));
        let name = if index == 0 {
            view_state::short_name(found.volume)
        } else {
            node.name.clone()
        };
        let text = RichText::new(name).strong();
        if index == last {
            ui.label(text);
        } else if widgets::pointer(ui.add(egui::Label::new(text).sense(egui::Sense::click())))
            .clicked()
        {
            acts.push(Act::Zoom((index > 0).then(|| node.path.clone())));
        }
    }
}

/// When the scan ran, how big it was and the button that runs it again.
fn scan_controls(
    ui: &mut egui::Ui,
    app: &SweepLoomApp,
    found: &VolRef<'_>,
    wide: bool,
    acts: &mut Vec<Act>,
) {
    let Some(root) = view_state::root_of(found.volume) else {
        return;
    };
    let name = view_state::short_name(found.volume);
    let has = app
        .inventory
        .as_ref()
        .is_some_and(|r| same_root(&r.root, &root));
    let label = if has {
        format!("Rescan {name}")
    } else {
        format!("Scan {name}")
    };
    if widgets::button(ui, &label, !app.scanning).clicked() {
        acts.push(Act::Scan(root));
    }
    if !wide && !app.scanning {
        return;
    }
    let info = if app.scanning {
        format!(
            "Scanning\u{2026} {} files \u{b7} {}",
            app.scan_entries,
            crate::format::format_bytes(app.scan_bytes)
        )
    } else if let (true, Some(at), Some(report)) = (has, app.inventory_at, app.inventory.as_ref()) {
        let now = crate::scan_history::now_ms();
        format!(
            "scanned {} \u{b7} {} files",
            crate::format::ago(now, at),
            view_state::thousands(report.entries)
        )
    } else {
        return;
    };
    widgets::caption(ui, info);
}

/// Esc and Backspace zoom out one level.
fn keys(app: &SweepLoomApp, ctx: &egui::Context, acts: &mut Vec<Act>) {
    if dialog_open(app) || ctx.memory(|memory| memory.focused().is_some()) {
        return;
    }
    let (Some(zoom), Some(cache)) = (app.disks.ui.zoom.as_deref(), app.disks.ui.tree.as_ref())
    else {
        return;
    };
    let out = ctx.input_mut(|input| {
        input.consume_key(Modifiers::NONE, Key::Escape)
            || input.consume_key(Modifiers::NONE, Key::Backspace)
    });
    if out {
        let chain = tree::chain(&cache.tree.root, zoom);
        let up = chain.len().checked_sub(2).filter(|index| *index > 0);
        acts.push(Act::Zoom(up.map(|index| chain[index].path.clone())));
    }
}
