use super::*;
use crate::format::format_bytes;
use crate::theme;
use crate::widgets::{self, Segment};
use eframe::egui;
#[path = "cleanup_strip.rs"]
mod strip;
#[path = "cleanup_table.rs"]
mod table;
#[path = "cleanup_toolbar.rs"]
mod toolbar;

/// True on the smallest page tier, where blocks above the table shrink.
fn tight(ui: &egui::Ui) -> bool {
    widgets::fit::page_tier(ui.ctx()) == widgets::fit::Tier::Tight
}

pub(crate) fn ui(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    app.poll_native();
    crate::screens::ui_storage(app, ui);
}

/// The table of the tool that is on: Docker, Xcode or AI models. The Explorer draws it below
/// the scan's disk rows.
pub(super) fn native(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    // "In use" is always judged against live processes (D1).
    let processes = crate::rewind::live_processes(app);
    widgets::caption(
        ui,
        format!(
            "{} objects from the tool itself. The rows above are folders from the scan; this table has its own selection.",
            app.native_cleanup.pane.label()
        ),
    );
    ui.add_space(theme::XS);
    summary(app, ui);
    let refresh = toolbar::draw(app, ui, processes.as_deref());
    if refresh {
        app.refresh_native();
    }
    notes(app, ui);
    let access = (app.native_cleanup.active().listing.as_ref())
        .map_or_else(Vec::new, |listing| listing.access.clone());
    if !access.is_empty() {
        let body = format!(
            "{} also keeps data in folders SweepLoom cannot read yet. Grant them to list and clean it.",
            app.native_cleanup.pane.label()
        );
        crate::folder_access_ui::prompt(
            app,
            ui,
            "More locations need folder access",
            &body,
            &access,
        );
    }
    table::draw(app, ui, processes.as_deref());
}

/// The action message and the listing note. Tight: one elided line, full text on hover.
fn notes(app: &SweepLoomApp, ui: &mut egui::Ui) {
    let message =
        (app.action_message.as_deref()).filter(|text| !crate::format::is_scan_chatter(text));
    let note = (app.native_cleanup.active().listing.as_ref())
        .map(|listing| listing.note.trim())
        .filter(|note| !note.is_empty());
    if tight(ui) {
        let line = [message, note]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
        if !line.is_empty() {
            let text = egui::RichText::new(&line)
                .size(12.5)
                .color(theme::muted(ui));
            ui.add(egui::Label::new(text).truncate())
                .on_hover_text(&line);
            ui.add_space(theme::XS);
        }
        return;
    }
    widgets::action_note(ui, message);
    if let Some(note) = note {
        widgets::caption(ui, note);
        ui.add_space(theme::SM);
    }
}

/// The tool's size breakdown as one compact strip: the Explorer has its own header above.
fn summary(app: &mut SweepLoomApp, ui: &mut egui::Ui) {
    strip::draw(app, ui);
}

/// What the tool read is called while it runs: `Reading docker…`.
pub(super) fn reading(pane: Pane) -> &'static str {
    match pane {
        Pane::Docker => "docker",
        Pane::Ios => "simulators",
        Pane::Models => "Ollama and the model folders",
        _ => "the listing",
    }
}

const KIND_ORDER: [&str; 12] = [
    "Runtime",
    "Device",
    "Sim files",
    "Unavailable",
    "Image",
    "Container",
    "Volume",
    "Build cache",
    "Model",
    "Cache",
    "User data",
    "Toolchain",
];

fn segments(ui: &egui::Ui, items: &[Item]) -> Vec<Segment> {
    let mut kinds: Vec<(&'static str, u64, usize)> = Vec::new();
    for item in items {
        let bytes = item.bytes.unwrap_or(0);
        match kinds
            .iter_mut()
            .find(|(kind, ..)| *kind == item.kind_label())
        {
            Some(entry) => {
                entry.1 = entry.1.saturating_add(bytes);
                entry.2 += 1;
            }
            None => kinds.push((item.kind_label(), bytes, 1)),
        }
    }
    if kinds.len() > 1 {
        kinds.sort_by_key(|(kind, ..)| KIND_ORDER.iter().position(|k| k == kind).unwrap_or(99));
        return kinds
            .iter()
            .enumerate()
            .map(|(index, (kind, bytes, count))| Segment {
                label: counted(kind, *count),
                value: *bytes as f64,
                detail: format_bytes(*bytes),
                color: kind_color(ui, kind, index),
            })
            .collect();
    }
    largest(ui, items)
}

/// `2 images`, `1 container`: the number first, so the size after it is not read as a count.
fn counted(kind: &str, count: usize) -> String {
    let lower = kind.to_lowercase();
    match lower.as_str() {
        "sim files" | "user data" | "unavailable" => format!("{count} {lower}"),
        _ if count == 1 => format!("{count} {lower}"),
        _ => format!("{count} {lower}s"),
    }
}

fn largest(ui: &egui::Ui, items: &[Item]) -> Vec<Segment> {
    let mut sized: Vec<&Item> = items.iter().filter(|i| i.bytes.unwrap_or(0) > 0).collect();
    sized.sort_by_key(|item| std::cmp::Reverse(item.bytes));
    let mut out: Vec<Segment> = sized
        .iter()
        .take(5)
        .enumerate()
        .map(|(index, item)| Segment {
            label: crate::format::row_caption(&item.name),
            value: item.bytes.unwrap_or(0) as f64,
            detail: format_bytes(item.bytes.unwrap_or(0)),
            color: theme::series(ui, index),
        })
        .collect();
    let rest: u64 = sized.iter().skip(5).filter_map(|i| i.bytes).sum();
    if rest > 0 {
        out.push(Segment {
            label: format!("{} more", sized.len() - 5),
            value: rest as f64,
            detail: format_bytes(rest),
            color: theme::series_rest(ui),
        });
    }
    out
}

/// Stable color for a kind label, shared by the bar and the table.
pub(super) fn kind_color(ui: &egui::Ui, kind: &str, fallback: usize) -> egui::Color32 {
    if kind == "Inspect" {
        return theme::series_rest(ui);
    }
    // Each pane shows one family of four kinds, so slots repeat per family.
    let slot = KIND_ORDER
        .iter()
        .position(|k| *k == kind)
        .unwrap_or(fallback);
    theme::series(ui, slot % 4)
}
