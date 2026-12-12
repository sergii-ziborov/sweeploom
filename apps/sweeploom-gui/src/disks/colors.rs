//! Colors of the Disks pages, derived from the theme so dark, light and cyber stay consistent.
//! Owner: D3. Every new color of the screen lives here (section 3.2 of the spec).

use eframe::egui::{Color32, Ui};
use sweeploom_disks::{BarPart, KeepWhy, PartKind, SpaceClass};

use crate::theme::{self, Tone};

/// Fill of a space class: Easy green, Review amber, Keep slate, blue or violet, Free inset.
/// Not measured is slate too; callers add the hatch.
pub(crate) fn class_fill(ui: &Ui, class: &SpaceClass) -> Color32 {
    match class {
        SpaceClass::Easy => theme::tone(ui, Tone::Ok),
        SpaceClass::Review => theme::tone(ui, Tone::Caution),
        SpaceClass::Keep(KeepWhy::System) | SpaceClass::Unmeasured => theme::series_rest(ui),
        SpaceClass::Keep(KeepWhy::Apps) => {
            theme::lerp(theme::tone(ui, Tone::Info), theme::series_rest(ui), 0.35)
        }
        SpaceClass::Keep(KeepWhy::UserData) => theme::series(ui, 6),
        SpaceClass::Free => theme::inset(ui),
    }
}

/// Words for a class, as the legend and the pills say them.
pub(crate) const fn class_label(class: &SpaceClass) -> &'static str {
    match class {
        SpaceClass::Easy => "Easy to delete",
        SpaceClass::Review => "Review first",
        SpaceClass::Keep(KeepWhy::System) => "Keep \u{b7} System",
        SpaceClass::Keep(KeepWhy::Apps) => "Keep \u{b7} Apps",
        SpaceClass::Keep(KeepWhy::UserData) => "Keep \u{b7} Your files",
        SpaceClass::Free => "Free",
        SpaceClass::Unmeasured => "Not measured",
    }
}

/// One sentence for the legend tooltip.
pub(crate) const fn class_help(class: &SpaceClass) -> &'static str {
    match class {
        SpaceClass::Easy => {
            "Caches, build output, temp, Recycle Bin. Comes back on its own or is not needed."
        }
        SpaceClass::Review => {
            "Downloads, old archives, large media, unknown folders. Yours to judge."
        }
        SpaceClass::Keep(KeepWhy::System) => "Windows, pagefile, hibernation, metadata.",
        SpaceClass::Keep(KeepWhy::Apps) => "Installed programs and their settings.",
        SpaceClass::Keep(KeepWhy::UserData) => "Documents, pictures, source code, mail.",
        SpaceClass::Free => "Free space.",
        SpaceClass::Unmeasured => {
            "Used bytes the scan could not see: system files and folders that need admin."
        }
    }
}

/// Text color on a pill of `class`.
pub(crate) fn class_ink(ui: &Ui, class: &SpaceClass) -> Color32 {
    match class {
        SpaceClass::Easy => theme::tone(ui, Tone::Ok),
        SpaceClass::Review => theme::tone(ui, Tone::Caution),
        SpaceClass::Keep(KeepWhy::Apps) => theme::tone(ui, Tone::Info),
        SpaceClass::Keep(KeepWhy::UserData) => {
            theme::lerp(theme::series(ui, 6), ui.visuals().text_color(), 0.3)
        }
        _ => theme::muted(ui),
    }
}

/// A class as a pill: words, never color alone.
pub(crate) fn class_pill(ui: &mut Ui, class: &SpaceClass) -> eframe::egui::Response {
    let fill = theme::lerp(theme::card_fill(ui), class_fill(ui, class), 0.16);
    crate::widgets::chip(ui, class_label(class), fill, class_ink(ui, class))
}

/// Fill of a treemap tile: the class over the card at `depth` 1 (0.62) or 2 (0.48), lifted
/// toward the text color on hover.
pub(crate) fn tile_fill(ui: &Ui, class: &SpaceClass, depth: u8, hover: bool) -> Color32 {
    let mix = if depth <= 1 { 0.62 } else { 0.48 };
    let fill = theme::lerp(theme::card_fill(ui), class_fill(ui, class), mix);
    if hover {
        theme::lerp(fill, ui.visuals().text_color(), 0.12)
    } else {
        fill
    }
}

/// Readable ink for text drawn on `fill`.
pub(crate) fn ink_on(fill: Color32) -> Color32 {
    let luma =
        0.2126 * f32::from(fill.r()) + 0.7152 * f32::from(fill.g()) + 0.0722 * f32::from(fill.b());
    if luma > 150.0 {
        Color32::from_rgb(17, 18, 22)
    } else {
        Color32::WHITE
    }
}

/// Fill of a bar segment. Never green or amber, so a bar never reads as a cleanup verdict.
/// `ordinal` counts data volumes on the disk so far.
pub(crate) fn part_fill(ui: &Ui, part: &BarPart, ordinal: usize) -> Color32 {
    part_fill_for(ui, part, ordinal, false)
}

/// [`part_fill`] with the disk's removable flag: a removable data volume is green-teal.
pub(crate) fn part_fill_for(ui: &Ui, part: &BarPart, ordinal: usize, removable: bool) -> Color32 {
    match part.kind {
        _ if part.boot => theme::accent(),
        PartKind::Basic if removable => theme::series(ui, 5),
        PartKind::Basic => theme::series(ui, [0, 4, 2][ordinal.min(2)]),
        PartKind::Efi | PartKind::Msr | PartKind::Recovery => theme::series_rest(ui),
        PartKind::Foreign(_) => theme::band(ui, 3),
        _ => theme::lerp(theme::series_rest(ui), theme::card_fill(ui), 0.4),
    }
}

/// Fill of the free part of a volume segment: the fill faded toward the card.
pub(crate) fn free_part(ui: &Ui, fill: Color32) -> Color32 {
    theme::lerp(fill, theme::card_fill(ui), 0.72)
}

/// Color of a health state.
pub(crate) fn health_tone(status: sweeploom_disks::HealthStatus) -> Tone {
    use sweeploom_disks::HealthStatus as H;
    match status {
        H::Healthy => Tone::Ok,
        H::Warning => Tone::Caution,
        H::Failing => Tone::Warn,
        H::Unknown => Tone::Muted,
    }
}
